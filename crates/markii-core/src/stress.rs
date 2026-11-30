//! Stress test: loads the CPU, the GPU, the memory and/or the disk, one after
//! another or all together, and records every sensor reading for each phase to
//! a CSV file (consumption, voltages, temperatures, clocks, fans...).
//!
//! It only runs while the user watches it: `stop()` ends it (closing Mark II
//! calls it), and it stops by itself when the CPU or the GPU gets too hot.
use crate::bench::{self, AlignedBuf};
use crate::Telemetry;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Stops the test at these temperatures (°C), before the hardware throttles hard.
pub const CPU_LIMIT: f64 = 98.0;
pub const GPU_LIMIT: f64 = 92.0;
pub const GPU_HOTSPOT_LIMIT: f64 = 108.0;
/// Idle readings before the first load and between loads (seconds).
pub const REST_SECS: u64 = 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Target {
    Cpu,
    Gpu,
    Memory,
    Disk,
}

impl Target {
    pub const ALL: [Target; 4] = [Target::Cpu, Target::Gpu, Target::Memory, Target::Disk];

    pub fn label(self) -> &'static str {
        match self {
            Target::Cpu => "CPU",
            Target::Gpu => "GPU",
            Target::Memory => "Memória",
            Target::Disk => "Disco",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Phase {
    pub name: String,
    pub targets: Vec<Target>,
    pub secs: u64,
}

/// Lowest / average / highest of one reading during a phase.
#[derive(Clone, Debug, Default)]
pub struct Stat {
    pub min: f64,
    pub max: f64,
    pub sum: f64,
    pub n: u32,
}

impl Stat {
    fn add(&mut self, v: f64) {
        if self.n == 0 {
            self.min = v;
            self.max = v;
        } else {
            self.min = self.min.min(v);
            self.max = self.max.max(v);
        }
        self.sum += v;
        self.n += 1;
    }
    pub fn avg(&self) -> f64 {
        if self.n == 0 { 0.0 } else { self.sum / self.n as f64 }
    }
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub running: bool,
    pub phases: Vec<Phase>,
    /// Phase running now.
    pub phase: usize,
    /// Seconds into the phase.
    pub phase_secs: f64,
    /// Why it ended early (too hot, stopped by the user, an error).
    pub ended: Option<String>,
    pub mem_errors: u64,
    pub mem_gb: f64,
    pub gpu_name: String,
    pub gpu_error: Option<String>,
    pub disk_error: Option<String>,
    /// MB/s of the disk load (written + read).
    pub disk_mbs: f64,
    /// The CSV with every reading, once written.
    pub file: Option<PathBuf>,
    /// Latest reading of every sensor: (name, value).
    pub live: Vec<(String, f64)>,
    /// Per phase: column → stats.
    pub stats: Vec<Vec<(String, Stat)>>,
}

struct Rec {
    t0: Instant,
    columns: Vec<String>,
    rows: Vec<(f64, usize, Vec<Option<f64>>)>,
}

pub struct Stress {
    st: Mutex<State>,
    rec: Mutex<Option<Rec>>,
    stop: AtomicBool,
    worker: Mutex<Option<JoinHandle<()>>>,
}

pub fn global() -> &'static Stress {
    static S: OnceLock<Stress> = OnceLock::new();
    S.get_or_init(|| Stress { st: Mutex::new(State::default()), rec: Mutex::new(None), stop: AtomicBool::new(false), worker: Mutex::new(None) })
}

/// The phases for a choice of targets: a rest first, then each load (with a rest
/// after it) or all loads together.
pub fn plan(targets: &[Target], together: bool, secs: u64) -> Vec<Phase> {
    let rest = |n: &str| Phase { name: n.into(), targets: vec![], secs: REST_SECS };
    let mut v = vec![rest("Repouso (antes)")];
    if together {
        v.push(Phase { name: targets.iter().map(|t| t.label()).collect::<Vec<_>>().join(" + "), targets: targets.to_vec(), secs });
        v.push(rest("Repouso (depois)"));
    } else {
        for t in targets {
            v.push(Phase { name: t.label().into(), targets: vec![*t], secs });
            v.push(rest(&format!("Repouso (depois: {})", t.label())));
        }
    }
    v
}

impl Stress {
    pub fn state(&self) -> State {
        self.st.lock().unwrap().clone()
    }

    pub fn running(&self) -> bool {
        self.st.lock().unwrap().running
    }

    pub fn start(&'static self, phases: Vec<Phase>) {
        let mut w = self.worker.lock().unwrap();
        if self.running() || phases.is_empty() {
            return;
        }
        if let Some(h) = w.take() {
            let _ = h.join();
        }
        self.stop.store(false, Ordering::SeqCst);
        *self.st.lock().unwrap() = State { running: true, phases: phases.clone(), stats: vec![Vec::new(); phases.len()], ..Default::default() };
        *self.rec.lock().unwrap() = Some(Rec { t0: Instant::now(), columns: Vec::new(), rows: Vec::new() });
        crate::log::info(format!("stress: começou ({})", phases.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(" → ")));
        *w = Some(std::thread::spawn(move || {
            for (i, ph) in phases.iter().enumerate() {
                if self.stopped() {
                    break;
                }
                {
                    let mut st = self.st.lock().unwrap();
                    st.phase = i;
                    st.phase_secs = 0.0;
                }
                let loads: Vec<Load> = ph.targets.iter().map(|t| self.load(*t)).collect();
                let t0 = Instant::now();
                while t0.elapsed().as_secs() < ph.secs && !self.stopped() {
                    std::thread::sleep(Duration::from_millis(200));
                    self.st.lock().unwrap().phase_secs = t0.elapsed().as_secs_f64();
                }
                for l in loads {
                    l.end();
                }
            }
            let file = self.write_files();
            let mut st = self.st.lock().unwrap();
            st.running = false;
            st.file = file;
            crate::log::info(format!("stress: terminou{}", st.ended.as_ref().map_or(String::new(), |e| format!(" ({e})"))));
        }));
    }

    /// Ends the test and waits for it (the disk file is deleted and the readings
    /// saved before it returns).
    pub fn stop(&self) {
        self.end("parado por você");
        if let Some(h) = self.worker.lock().unwrap().take() {
            let _ = h.join();
        }
    }

    fn end(&self, why: &str) {
        if !self.stop.swap(true, Ordering::SeqCst) {
            let mut st = self.st.lock().unwrap();
            if st.running && st.ended.is_none() {
                st.ended = Some(why.to_string());
            }
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// One sensor sample (called by the collector every interval).
    pub fn record(&self, t: &Telemetry) {
        let mut st = self.st.lock().unwrap();
        if !st.running {
            return;
        }
        let vals = readings(t);
        let phase = st.phase;
        if let Some(stats) = st.stats.get_mut(phase) {
            for (k, v) in &vals {
                match stats.iter_mut().find(|(n, _)| n == k) {
                    Some((_, s)) => s.add(*v),
                    None => {
                        let mut s = Stat::default();
                        s.add(*v);
                        stats.push((k.clone(), s));
                    }
                }
            }
        }
        st.live = vals.clone();
        let busy = st.phases.get(phase).is_some_and(|p| !p.targets.is_empty());
        drop(st);
        if let Some(r) = self.rec.lock().unwrap().as_mut() {
            let mut row = vec![None; r.columns.len()];
            for (k, v) in &vals {
                let i = match r.columns.iter().position(|c| c == k) {
                    Some(i) => i,
                    None => {
                        r.columns.push(k.clone());
                        row.push(None);
                        r.columns.len() - 1
                    }
                };
                row[i] = Some(*v);
            }
            r.rows.push((r.t0.elapsed().as_secs_f64(), phase, row));
        }
        // too hot: stop before the hardware has to protect itself
        if busy {
            let cpu = t.cpu.package_temp.into_iter().chain(t.cpu.core_max).fold(f64::NAN, f64::max);
            if cpu >= CPU_LIMIT {
                self.end(&format!("CPU chegou a {cpu:.0} °C (limite {CPU_LIMIT:.0} °C)"));
            }
            if let Some(g) = t.gpu.temp.map(|v| v as f64).filter(|g| *g >= GPU_LIMIT) {
                self.end(&format!("GPU chegou a {g:.0} °C (limite {GPU_LIMIT:.0} °C)"));
            }
            if let Some(h) = t.gpu.hotspot.filter(|h| *h >= GPU_HOTSPOT_LIMIT) {
                self.end(&format!("hotspot da GPU chegou a {h:.0} °C (limite {GPU_HOTSPOT_LIMIT:.0} °C)"));
            }
        }
    }

    fn load(&'static self, t: Target) -> Load {
        let stop = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();
        match t {
            Target::Cpu => {
                let n = std::thread::available_parallelism().map_or(1, |n| n.get());
                for i in 0..n {
                    let stop = stop.clone();
                    threads.push(std::thread::spawn(move || cpu_load(i as u64, &stop)));
                }
            }
            Target::Memory => {
                let errors = Arc::new(AtomicU64::new(0));
                let mut sys = sysinfo::System::new();
                sys.refresh_memory();
                // most of the free memory, leaving 1.5 GB for the system
                let bytes = (sys.available_memory() as f64 * 0.75 - 1.5e9).max(256e6) as u64;
                self.st.lock().unwrap().mem_gb = bytes as f64 / 1e9;
                let n = (std::thread::available_parallelism().map_or(2, |n| n.get()) / 2).max(2);
                for i in 0..n {
                    let (stop, errors) = (stop.clone(), errors.clone());
                    let share = bytes / n as u64;
                    threads.push(std::thread::spawn(move || {
                        mem_load(i as u64, share, &stop, &errors);
                        let e = errors.load(Ordering::Relaxed);
                        global().st.lock().unwrap().mem_errors = e;
                    }));
                }
            }
            Target::Disk => {
                let stop = stop.clone();
                threads.push(std::thread::spawn(move || {
                    if let Err(e) = disk_load(&stop) {
                        global().st.lock().unwrap().disk_error = Some(e);
                    }
                }));
            }
            Target::Gpu => {
                let stop = stop.clone();
                threads.push(std::thread::spawn(move || {
                    if let Err(e) = crate::gpu_stress::run(&stop, |name| global().st.lock().unwrap().gpu_name = name) {
                        crate::log::info(format!("stress: GPU: {e}"));
                        global().st.lock().unwrap().gpu_error = Some(e);
                    }
                }));
            }
        }
        Load { stop, threads }
    }

    /// Writes `stress-<date>.csv` (every reading) and `stress-<date>-resumo.txt`
    /// (min / average / max per phase) in Mark II's "stress" folder.
    fn write_files(&self) -> Option<PathBuf> {
        let rec = self.rec.lock().unwrap().take()?;
        let st = self.state();
        if rec.rows.is_empty() {
            return None;
        }
        let dir = dir();
        let _ = std::fs::create_dir_all(&dir);
        let stamp: String = crate::log::now().chars().map(|c| if c.is_ascii_digit() { c } else { '-' }).collect();
        let stamp = stamp.get(..16).unwrap_or(&stamp).to_string();
        // ';' and decimal comma: opens straight in Excel / LibreOffice in Portuguese
        let num = |v: f64| format!("{v:.3}").trim_end_matches('0').trim_end_matches('.').replace('.', ",");
        // the BOM tells Excel the file is UTF-8 (accents would come out garbled)
        let mut csv = String::from("\u{feff}tempo (s);fase");
        for c in &rec.columns {
            csv.push(';');
            csv.push_str(c);
        }
        csv.push('\n');
        for (t, ph, row) in &rec.rows {
            csv.push_str(&num(*t));
            csv.push(';');
            csv.push_str(st.phases.get(*ph).map_or("", |p| p.name.as_str()));
            for i in 0..rec.columns.len() {
                csv.push(';');
                if let Some(Some(v)) = row.get(i) {
                    csv.push_str(&num(*v));
                }
            }
            csv.push('\n');
        }
        let path = dir.join(format!("stress-{stamp}.csv"));
        if let Err(e) = std::fs::write(&path, csv) {
            crate::log::info(format!("stress: não foi possível salvar {}: {e}", path.display()));
            return None;
        }
        let mut txt = format!("\u{feff}Mark II · teste de stress · {}\n", crate::log::now());
        if let Some(e) = &st.ended {
            txt += &format!("Terminou antes: {e}\n");
        }
        if st.mem_gb > 0.0 {
            txt += &format!("Memória testada: {} GB · erros encontrados: {}\n", num(st.mem_gb), st.mem_errors);
        }
        if !st.gpu_name.is_empty() {
            txt += &format!("GPU: {}\n", st.gpu_name);
        }
        for (i, ph) in st.phases.iter().enumerate() {
            let Some(stats) = st.stats.get(i).filter(|s| !s.is_empty()) else { continue };
            txt += &format!("\n== {} ==\n", ph.name);
            for (k, s) in stats {
                txt += &format!("{k}: mín {} · média {} · máx {}\n", num(s.min), num(s.avg()), num(s.max));
            }
        }
        let _ = std::fs::write(dir.join(format!("stress-{stamp}-resumo.txt")), txt);
        crate::log::info(format!("stress: registros em {}", path.display()));
        Some(path)
    }
}

/// Where the stress records go.
pub fn dir() -> PathBuf {
    bench::disk_dir().join("stress")
}

struct Load {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl Load {
    fn end(self) {
        self.stop.store(true, Ordering::SeqCst);
        for t in self.threads {
            let _ = t.join();
        }
    }
}

/// Integer work and a floating point multiply-add loop the compiler turns into
/// vector instructions: both halves of the cores get busy.
fn cpu_load(seed: u64, stop: &AtomicBool) {
    let mut a = [1.000_1f64; 64];
    let b = [0.999_9f64; 64];
    let mut acc = 0u64;
    let mut n = seed;
    while !stop.load(Ordering::Relaxed) {
        for _ in 0..4 {
            acc ^= bench::unit(n);
            n += 1;
        }
        for _ in 0..20_000 {
            for (x, y) in a.iter_mut().zip(&b) {
                *x = x.mul_add(*y, 1e-9);
            }
        }
    }
    std::hint::black_box((acc, a));
}

/// Fills memory with a pattern and reads it back, over and over: any value
/// that comes back different is a memory error.
fn mem_load(seed: u64, bytes: u64, stop: &AtomicBool, errors: &AtomicU64) {
    const CHUNK: usize = 8 << 20; // u64s (64 MB)
    let mut blocks: Vec<Vec<u64>> = Vec::new();
    let mut left = bytes / 8;
    while left > 0 && !stop.load(Ordering::Relaxed) {
        let n = (left as usize).min(CHUNK);
        let mut v = Vec::new();
        if v.try_reserve_exact(n).is_err() {
            break;
        }
        v.resize(n, 0);
        blocks.push(v);
        left -= n as u64;
    }
    let mut pass = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    while !stop.load(Ordering::Relaxed) {
        pass = pass.wrapping_add(0xD1B5_4A32_D192_ED03);
        for (bi, b) in blocks.iter_mut().enumerate() {
            let k = pass ^ (bi as u64) << 32;
            for (i, x) in b.iter_mut().enumerate() {
                *x = k ^ (i as u64).wrapping_mul(0x2545_F491_4F6C_DD1D);
            }
            if stop.load(Ordering::Relaxed) {
                return;
            }
        }
        for (bi, b) in blocks.iter().enumerate() {
            let k = pass ^ (bi as u64) << 32;
            let bad = b.iter().enumerate().filter(|(i, x)| **x != k ^ (*i as u64).wrapping_mul(0x2545_F491_4F6C_DD1D)).count();
            if bad > 0 {
                let total = errors.fetch_add(bad as u64, Ordering::Relaxed) + bad as u64;
                global().st.lock().unwrap().mem_errors = total;
                crate::log::info(format!("stress: {bad} erro(s) de memória"));
            }
            if stop.load(Ordering::Relaxed) {
                return;
            }
        }
    }
}

const DISK_FILE: &str = "markii-stress.tmp";

/// Writes a file (flushed to the disk) and reads it back uncached, over and over.
fn disk_load(stop: &AtomicBool) -> Result<(), String> {
    const BLOCK: usize = 4 << 20;
    let dir = bench::disk_dir();
    let file = dir.join(DISK_FILE);
    let size = (1u64 << 30).min(bench::free_space(&dir) / 4) / BLOCK as u64 * BLOCK as u64;
    if size < 64 << 20 {
        return Err("pouco espaço livre no disco".into());
    }
    let mut buf = AlignedBuf::new(BLOCK);
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    for b in buf.as_mut().chunks_mut(8) {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        b.copy_from_slice(&x.to_le_bytes());
    }
    let err = |e: std::io::Error| format!("disco: {e}");
    let (t0, mut moved) = (Instant::now(), 0u64);
    let show = |moved: u64| {
        let s = t0.elapsed().as_secs_f64();
        if s > 0.5 {
            global().st.lock().unwrap().disk_mbs = moved as f64 / s / 1e6;
        }
    };
    let r = (|| {
        while !stop.load(Ordering::Relaxed) {
            {
                let mut f = std::fs::File::create(&file).map_err(err)?;
                for _ in 0..size as usize / BLOCK {
                    if stop.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                    f.write_all(buf.as_ref()).map_err(err)?;
                    moved += BLOCK as u64;
                    show(moved);
                }
                f.sync_all().map_err(err)?;
                bench::drop_cache(&f);
            }
            let mut f = bench::open_uncached(&file).map_err(err)?;
            loop {
                if stop.load(Ordering::Relaxed) {
                    return Ok(());
                }
                let n = f.read(buf.as_mut()).map_err(err)?;
                if n == 0 {
                    break;
                }
                moved += n as u64;
                show(moved);
            }
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&file);
    r
}

/// A leftover load file from a test that was cut off.
pub fn clean_leftovers() {
    let _ = std::fs::remove_file(bench::disk_dir().join(DISK_FILE));
}

/// Every reading in a sample, with its name and unit: the CSV's columns.
pub fn readings(t: &Telemetry) -> Vec<(String, f64)> {
    let mut v: Vec<(String, f64)> = Vec::new();
    let mut put = |k: String, x: Option<f64>| {
        if let Some(x) = x.filter(|x| x.is_finite()) {
            v.push((k, x));
        }
    };
    let h = &t.hw;
    // CPU
    put("CPU uso (%)".into(), Some(t.cpu.load as f64));
    put("CPU temperatura pacote (°C)".into(), t.cpu.package_temp);
    put("CPU temperatura núcleo mais quente (°C)".into(), t.cpu.core_max);
    put("CPU consumo pacote (W)".into(), t.cpu.power.or(h.cpu.power));
    put("CPU consumo núcleos (W)".into(), t.cpu.cores_power.or(h.cpu.ia_power));
    put("CPU consumo system agent (W)".into(), h.cpu.sa_power);
    put("CPU consumo memória (W)".into(), t.cpu.mem_power.or(h.cpu.mem_power));
    put("CPU Vcore (V)".into(), t.cpu.vcore.or(h.cpu.vcore));
    put("CPU VID (V)".into(), t.cpu.vid.or(h.cpu.vid));
    put("CPU VR VCC (V)".into(), h.cpu.vr_vcc);
    put("CPU VRM temperatura (°C)".into(), h.cpu.vrm);
    put("CPU clock médio (MHz)".into(), Some(t.cpu.mhz_avg as f64).filter(|v| *v > 0.0));
    put("CPU clock mais alto (MHz)".into(), Some(t.cpu.mhz_max as f64).filter(|v| *v > 0.0));
    put("CPU clock mais baixo (MHz)".into(), Some(t.cpu.mhz_min as f64).filter(|v| *v > 0.0));
    put("CPU ring/cache clock (MHz)".into(), h.cpu.ring_clock);
    put("CPU barramento (MHz)".into(), t.cpu.bus_mhz.or(h.cpu.bus));
    for c in &h.cpu.cores {
        let n = format!("CPU núcleo {}{}", if c.kind.is_empty() { String::new() } else { format!("{} ", c.kind) }, c.idx);
        put(format!("{n} temperatura (°C)"), c.temp);
        put(format!("{n} clock (MHz)"), c.clock);
        put(format!("{n} VID (V)"), c.vid);
        put(format!("{n} uso (%)"), c.load);
    }
    for d in &h.cpu.dimms {
        put(format!("RAM {} temperatura (°C)", d.name), d.temp);
        put(format!("RAM {} consumo (W)", d.name), d.power);
        put(format!("RAM {} tensão (V)", d.name), d.voltage);
    }
    // GPU
    put("GPU uso (%)".into(), t.gpu.load.map(|v| v as f64).or(h.gpu.load));
    put("GPU memória uso (%)".into(), t.gpu.mem_load.map(|v| v as f64).or(h.gpu.mem_load));
    put("GPU temperatura (°C)".into(), t.gpu.temp.map(|v| v as f64).or(h.gpu.temp));
    put("GPU hotspot (°C)".into(), t.gpu.hotspot.or(h.gpu.hotspot));
    put("GPU memória temperatura (°C)".into(), t.gpu.mem_temp.or(h.gpu.mem_junction));
    put("GPU VRM temperatura (°C)".into(), t.gpu.vrm_temp.or(h.gpu.vrm));
    put("GPU consumo (W)".into(), t.gpu.power_w.or(h.gpu.power));
    put("GPU limite de consumo (W)".into(), t.gpu.power_limit_w);
    put("GPU consumo núcleo (W)".into(), h.gpu.core_power);
    put("GPU consumo memória (W)".into(), h.gpu.mem_power);
    put("GPU consumo conector 16 pinos (W)".into(), h.gpu.p16);
    put("GPU tensão conector 16 pinos (V)".into(), h.gpu.v16);
    put("GPU consumo slot PCIe (W)".into(), h.gpu.slot);
    put("GPU tensão slot PCIe (V)".into(), h.gpu.vslot);
    put("GPU tensão núcleo (V)".into(), t.gpu.voltage.or(h.gpu.voltage));
    put("GPU clock (MHz)".into(), t.gpu.clock.map(|v| v as f64).or(h.gpu.clock));
    put("GPU clock memória (MHz)".into(), t.gpu.mem_clock.map(|v| v as f64).or(h.gpu.mem_clock));
    put("GPU ventoinha (%)".into(), t.gpu.fan.map(|v| v as f64).or(h.gpu.fan_pct));
    put("GPU ventoinha (rpm)".into(), t.gpu.fan_rpm.or(h.gpu.fan_rpm));
    put("GPU VRAM usada (MB)".into(), t.gpu.vram_used.map(|v| v as f64 / 1048576.0).or(h.gpu.vram_used_mb));
    for (chip, val) in &h.gpu.chips {
        put(format!("GPU memória chip {chip} (°C)"), *val);
    }
    // memory
    put("RAM usada (GB)".into(), Some(t.mem.used as f64 / 1e9));
    put("RAM uso (%)".into(), t.mem_pct());
    // board
    for n in &h.board.temps {
        put(format!("Placa-mãe {} (°C)", n.label), Some(n.value));
    }
    for n in &h.board.volts {
        put(format!("Placa-mãe {} (V)", n.label), Some(n.value));
    }
    put("Placa-mãe VRM (°C)".into(), h.board.vrm);
    put("Placa-mãe VRM memória (°C)".into(), h.board.vrm_mem);
    put("Chipset (°C)".into(), h.board.pch);
    put("Tensão da RAM (V)".into(), h.board.dram_v);
    put("Placa-mãe consumo (W)".into(), h.board.power);
    for s in &h.spd {
        put(format!("RAM {} temperatura SPD (°C)", s.name), s.temp);
    }
    // cooling
    for f in &t.fans {
        put(format!("Ventoinha {} (rpm)", f.label), Some(f.rpm));
        put(format!("Ventoinha {} (%)", f.label), f.pct);
    }
    put("Bomba do water cooler (rpm)".into(), t.cooling.pump_rpm);
    // drives
    for d in &h.drives {
        put(format!("Disco {} temperatura (°C)", d.name), d.temp);
    }
    // remove duplicates (two sensors with the same name): keep the first
    let mut seen = std::collections::HashSet::new();
    v.retain(|(k, _)| seen.insert(k.clone()));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans() {
        let p = plan(&[Target::Cpu, Target::Gpu], false, 60);
        let names: Vec<_> = p.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Repouso (antes)", "CPU", "Repouso (depois: CPU)", "GPU", "Repouso (depois: GPU)"]);
        let p = plan(&[Target::Cpu, Target::Memory], true, 60);
        assert_eq!(p[1].name, "CPU + Memória");
        assert_eq!(p[1].targets.len(), 2);
    }

    #[test]
    fn memory_pattern_finds_no_errors() {
        let (stop, errors) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let s2 = stop.clone();
        let e2 = errors.clone();
        let h = std::thread::spawn(move || mem_load(1, 32 << 20, &s2, &e2));
        std::thread::sleep(Duration::from_millis(500));
        stop.store(true, Ordering::SeqCst);
        h.join().unwrap();
        assert_eq!(errors.load(Ordering::Relaxed), 0);
    }

    /// Every load for a few seconds on this machine:
    /// `cargo test -p markii-core --release short_run -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn short_run() {
        let s = global();
        let ph = |n: &str, t: Vec<Target>| Phase { name: n.into(), targets: t, secs: 4 };
        s.start(vec![ph("Repouso", vec![]), ph("CPU", vec![Target::Cpu]), ph("GPU", vec![Target::Gpu]), ph("Memória", vec![Target::Memory]), ph("Disco", vec![Target::Disk])]);
        let mut sys = sysinfo::System::new();
        while s.running() {
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            let mut t = Telemetry::default();
            t.cpu.load = sys.global_cpu_usage();
            t.mem.used = sys.used_memory();
            t.mem.total = sys.total_memory();
            s.record(&t);
            std::thread::sleep(Duration::from_millis(500));
        }
        let st = s.state();
        println!("ended={:?} gpu={} gpu_err={:?} mem={:.1}GB errors={} disk={:.0}MB/s file={:?}", st.ended, st.gpu_name, st.gpu_error, st.mem_gb, st.mem_errors, st.disk_mbs, st.file);
        for (i, p) in st.phases.iter().enumerate() {
            let cpu = st.stats[i].iter().find(|(k, _)| k == "CPU uso (%)").map(|(_, s)| s.avg());
            let ram = st.stats[i].iter().find(|(k, _)| k == "RAM usada (GB)").map(|(_, s)| s.max);
            println!("{}: CPU média {:?} · RAM máx {:?}", p.name, cpu, ram);
        }
        assert!(st.file.as_ref().is_some_and(|f| f.exists()));
        assert!(!bench::disk_dir().join(DISK_FILE).exists());
        assert_eq!(st.mem_errors, 0);
    }

    #[test]
    fn readings_have_names() {
        let mut t = Telemetry::default();
        t.cpu.package_temp = Some(55.0);
        t.cpu.power = Some(65.5);
        let r = readings(&t);
        assert!(r.iter().any(|(k, v)| k == "CPU temperatura pacote (°C)" && *v == 55.0));
        assert!(r.iter().any(|(k, _)| k == "CPU consumo pacote (W)"));
    }
}
