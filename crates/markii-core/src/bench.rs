//! Benchmark: CPU on one core and on all of them, memory copy speed and disk
//! write / read speed. It only runs when the user starts it, in one thread that
//! `stop()` ends (closing Mark II calls it), and the disk test's file is always
//! deleted afterwards.
//!
//! The CPU work unit is the same as the Android app's (`Bench.kt`), so the
//! scores of a phone and a PC can be put side by side.
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Seconds each CPU test runs.
const CPU_SECS: f64 = 5.0;
/// Units per second that score 1 point (a score is units/s ÷ this).
const UNITS_PER_POINT: f64 = 50.0;
const DISK_FILE: &str = "markii-benchmark.tmp";
const BLOCK: usize = 4 << 20;
/// Results kept in the history.
const KEEP: usize = 20;

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
pub struct Result {
    /// Unix seconds.
    pub when: u64,
    /// Local date and time, "2026-11-29 14:02".
    #[serde(default)]
    pub date: String,
    pub cpu: String,
    pub threads: u32,
    pub cpu_single: f64,
    pub cpu_multi: f64,
    /// Memory copy, GB/s.
    pub mem_gbs: f64,
    /// Sequential disk speed, MB/s.
    pub disk_write: f64,
    pub disk_read: f64,
    /// Where the disk test wrote its file (the drive or folder).
    pub disk: String,
    /// Hottest CPU and fastest core clock seen while it ran (from the sensors).
    pub max_temp: Option<f64>,
    pub max_mhz: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    CpuSingle,
    CpuMulti,
    Memory,
    DiskWrite,
    DiskRead,
}

impl Step {
    pub const ALL: [Step; 5] = [Step::CpuSingle, Step::CpuMulti, Step::Memory, Step::DiskWrite, Step::DiskRead];

    pub fn label(self) -> &'static str {
        match self {
            Step::CpuSingle => "CPU · 1 núcleo",
            Step::CpuMulti => "CPU · todos os núcleos",
            Step::Memory => "Memória · cópia",
            Step::DiskWrite => "Disco · escrita",
            Step::DiskRead => "Disco · leitura",
        }
    }
}

#[derive(Clone, Default, Debug)]
pub struct State {
    pub running: bool,
    /// Test running now and how far it is (0..1).
    pub step: Option<Step>,
    pub frac: f32,
    /// The run so far (filled step by step), or the last finished one.
    pub current: Option<Result>,
    pub error: Option<String>,
}

pub struct Bench {
    st: Mutex<State>,
    stop: AtomicBool,
    worker: Mutex<Option<JoinHandle<()>>>,
}

pub fn global() -> &'static Bench {
    static B: OnceLock<Bench> = OnceLock::new();
    B.get_or_init(|| Bench { st: Mutex::new(State::default()), stop: AtomicBool::new(false), worker: Mutex::new(None) })
}

impl Bench {
    pub fn state(&self) -> State {
        self.st.lock().unwrap().clone()
    }

    pub fn running(&self) -> bool {
        self.st.lock().unwrap().running
    }

    pub fn start(&'static self, cpu_name: String) {
        let mut w = self.worker.lock().unwrap();
        if self.running() {
            return;
        }
        if let Some(h) = w.take() {
            let _ = h.join();
        }
        self.stop.store(false, Ordering::SeqCst);
        *self.st.lock().unwrap() = State { running: true, ..Default::default() };
        crate::log::info("benchmark: começou");
        *w = Some(std::thread::spawn(move || {
            let r = self.run(cpu_name);
            let mut st = self.st.lock().unwrap();
            st.running = false;
            st.step = None;
            match r {
                Ok(res) => {
                    crate::log::info(format!(
                        "benchmark: CPU {:.0} / {:.0} · memória {:.1} GB/s · disco {:.0} / {:.0} MB/s",
                        res.cpu_single, res.cpu_multi, res.mem_gbs, res.disk_write, res.disk_read
                    ));
                    save(&res);
                    st.current = Some(res);
                }
                Err(e) => {
                    crate::log::info(format!("benchmark: {e}"));
                    st.error = Some(e);
                }
            }
        }));
    }

    /// Ends a run and waits for it (the disk file is removed before it returns).
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.worker.lock().unwrap().take() {
            let _ = h.join();
        }
    }

    /// The sensors' reading while a test runs: keeps the hottest and fastest.
    pub fn note(&self, temp: Option<f64>, mhz: u64) {
        let mut st = self.st.lock().unwrap();
        if !st.running {
            return;
        }
        if let Some(r) = st.current.as_mut() {
            if let Some(t) = temp.filter(|t| t.is_finite() && *t > 0.0) {
                r.max_temp = Some(r.max_temp.map_or(t, |m| m.max(t)));
            }
            if mhz > 0 {
                r.max_mhz = Some(r.max_mhz.map_or(mhz, |m| m.max(mhz)));
            }
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn progress(&self, step: Step, frac: f32, f: impl FnOnce(&mut Result)) {
        let mut st = self.st.lock().unwrap();
        st.step = Some(step);
        st.frac = frac.clamp(0.0, 1.0);
        f(st.current.get_or_insert_with(Result::default));
    }

    fn run(&self, cpu_name: String) -> std::result::Result<Result, String> {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()) as u32;
        self.progress(Step::CpuSingle, 0.0, |r| {
            r.cpu = cpu_name.clone();
            r.threads = threads;
            r.when = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
            r.date = crate::log::now().chars().take(16).collect();
        });
        let single = self.cpu(Step::CpuSingle, 1)?;
        self.progress(Step::CpuMulti, 0.0, |r| r.cpu_single = single);
        let multi = self.cpu(Step::CpuMulti, threads as usize)?;
        self.progress(Step::Memory, 0.0, |r| r.cpu_multi = multi);
        let mem = self.memory()?;
        self.progress(Step::DiskWrite, 0.0, |r| r.mem_gbs = mem);
        let dir = disk_dir();
        self.progress(Step::DiskWrite, 0.0, |r| r.disk = dir.display().to_string());
        let file = dir.join(DISK_FILE);
        let disk = self.disk(&file);
        let _ = std::fs::remove_file(&file);
        let (w, rd) = disk?;
        self.progress(Step::DiskRead, 1.0, |r| {
            r.disk_write = w;
            r.disk_read = rd;
        });
        Ok(self.st.lock().unwrap().current.clone().unwrap_or_default())
    }

    fn cpu(&self, step: Step, threads: usize) -> std::result::Result<f64, String> {
        let t0 = Instant::now();
        let end = t0 + Duration::from_secs_f64(CPU_SECS);
        let total: u64 = std::thread::scope(|s| {
            let hs: Vec<_> = (0..threads)
                .map(|i| {
                    s.spawn(move || {
                        let (mut n, mut acc) = (0u64, 0u64);
                        while Instant::now() < end && !self.stopped() {
                            for _ in 0..8 {
                                acc ^= unit(n.wrapping_add(i as u64 * 7919));
                                n += 1;
                            }
                        }
                        std::hint::black_box(acc);
                        n
                    })
                })
                .collect();
            while hs.iter().any(|h| !h.is_finished()) {
                self.progress(step, (t0.elapsed().as_secs_f64() / CPU_SECS) as f32, |_| {});
                std::thread::sleep(Duration::from_millis(100));
            }
            hs.into_iter().map(|h| h.join().unwrap_or(0)).sum()
        });
        if self.stopped() {
            return Err("parado".into());
        }
        Ok(total as f64 / t0.elapsed().as_secs_f64() / UNITS_PER_POINT)
    }

    /// Copies a large buffer with every core for ~2 s: GB copied per second.
    fn memory(&self) -> std::result::Result<f64, String> {
        let mut sys = sysinfo::System::new();
        sys.refresh_memory();
        // 256 MB each way, less when the PC has little free memory
        let bytes = (256u64 << 20).min(sys.available_memory() / 8).max(16 << 20) as usize;
        let n = bytes / 8;
        let src: Vec<u64> = (0..n as u64).collect();
        let mut dst = vec![0u64; n];
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let chunk = n.div_ceil(threads);
        let copy = |dst: &mut [u64]| {
            std::thread::scope(|s| {
                for (d, sr) in dst.chunks_mut(chunk).zip(src.chunks(chunk)) {
                    s.spawn(move || d.copy_from_slice(sr));
                }
            })
        };
        copy(&mut dst); // warm-up: pages get mapped here, not in the timing
        let (t0, mut copied) = (Instant::now(), 0u64);
        while t0.elapsed() < Duration::from_secs(2) {
            if self.stopped() {
                return Err("parado".into());
            }
            copy(&mut dst);
            copied += bytes as u64;
            self.progress(Step::Memory, t0.elapsed().as_secs_f32() / 2.0, |_| {});
        }
        std::hint::black_box(&dst);
        Ok(copied as f64 / t0.elapsed().as_secs_f64() / 1e9)
    }

    /// Writes a file in 4 MB blocks (flushed to the disk), then reads it back
    /// without the system's cache: (write, read) in MB/s.
    fn disk(&self, file: &std::path::Path) -> std::result::Result<(f64, f64), String> {
        let free = free_space(file.parent().unwrap_or(file));
        let size = (1u64 << 30).min(free / 4) / BLOCK as u64 * BLOCK as u64;
        if size < 64 << 20 {
            return Err("pouco espaço livre no disco para o teste".into());
        }
        let blocks = size as usize / BLOCK;
        let mut buf = AlignedBuf::new(BLOCK);
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        for b in buf.as_mut().chunks_mut(8) {
            // random data, so a drive that compresses can't cheat
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            b.copy_from_slice(&x.to_le_bytes());
        }
        let err = |e: std::io::Error| format!("disco: {e}");
        let t0 = Instant::now();
        {
            let mut f = std::fs::File::create(file).map_err(err)?;
            for i in 0..blocks {
                if self.stopped() {
                    return Err("parado".into());
                }
                f.write_all(buf.as_ref()).map_err(err)?;
                self.progress(Step::DiskWrite, i as f32 / blocks as f32, |_| {});
            }
            f.sync_all().map_err(err)?;
            drop_cache(&f);
        }
        let write = size as f64 / t0.elapsed().as_secs_f64() / 1e6;
        self.progress(Step::DiskRead, 0.0, |r| r.disk_write = write);
        let t0 = Instant::now();
        let mut f = open_uncached(file).map_err(err)?;
        let mut read = 0u64;
        loop {
            if self.stopped() {
                return Err("parado".into());
            }
            let n = f.read(buf.as_mut()).map_err(err)?;
            if n == 0 {
                break;
            }
            read += n as u64;
            self.progress(Step::DiskRead, read as f32 / size as f32, |_| {});
        }
        Ok((write, read as f64 / t0.elapsed().as_secs_f64() / 1e6))
    }
}

/// One CPU work unit: integer mixing and a small Mandelbrot grid (floating point
/// with branches). `Bench.kt` on Android does exactly the same.
pub fn unit(seed: u64) -> u64 {
    let mut x = seed | 1;
    let mut acc = 0u64;
    for _ in 0..2048 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        acc = acc.wrapping_add(x.wrapping_mul(0x2545_F491_4F6C_DD1D));
    }
    let mut n = 0u64;
    let off = (seed & 7) as f64 * 1e-3;
    for py in 0..16 {
        for px in 0..16 {
            let cr = -2.0 + px as f64 * (2.5 / 16.0) + off;
            let ci = -1.25 + py as f64 * (2.5 / 16.0);
            let (mut zr, mut zi, mut i) = (0.0f64, 0.0f64, 0u64);
            while i < 64 && zr * zr + zi * zi <= 4.0 {
                let t = zr * zr - zi * zi + cr;
                zi = 2.0 * zr * zi + ci;
                zr = t;
                i += 1;
            }
            n += i;
        }
    }
    acc ^ n
}

/// The disk test goes where Mark II keeps its files (the system drive on
/// Windows, the home folder on Linux: /tmp is often in memory there).
pub(crate) fn disk_dir() -> PathBuf {
    let d = crate::rgb::config_dir().parent().map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let _ = std::fs::create_dir_all(&d);
    d
}

pub(crate) fn free_space(dir: &std::path::Path) -> u64 {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let dir = dir.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase();
    disks
        .list()
        .iter()
        .filter(|d| dir.starts_with(&d.mount_point().to_string_lossy().to_lowercase()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map_or(u64::MAX, |d| d.available_space())
}

/// A page-aligned buffer (uncached reads on Windows need one).
pub(crate) struct AlignedBuf {
    v: Vec<u8>,
    off: usize,
    len: usize,
}

impl AlignedBuf {
    pub(crate) fn new(len: usize) -> Self {
        let v = vec![0u8; len + 4096];
        let off = (4096 - (v.as_ptr() as usize % 4096)) % 4096;
        AlignedBuf { v, off, len }
    }
    pub(crate) fn as_ref(&self) -> &[u8] {
        &self.v[self.off..self.off + self.len]
    }
    pub(crate) fn as_mut(&mut self) -> &mut [u8] {
        &mut self.v[self.off..self.off + self.len]
    }
}

#[cfg(windows)]
pub(crate) fn open_uncached(p: &std::path::Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
    std::fs::OpenOptions::new().read(true).custom_flags(FILE_FLAG_NO_BUFFERING).open(p)
}

/// macOS: forget the pages the write left in the cache, then read without caching.
#[cfg(target_os = "macos")]
pub(crate) fn open_uncached(p: &std::path::Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::io::AsRawFd;
    let f = std::fs::File::open(p)?;
    let len = f.metadata()?.len() as usize;
    unsafe {
        let m = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, f.as_raw_fd(), 0);
        if m != libc::MAP_FAILED {
            libc::msync(m, len, libc::MS_INVALIDATE);
            libc::munmap(m, len);
        }
        libc::fcntl(f.as_raw_fd(), libc::F_NOCACHE, 1);
    }
    Ok(f)
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn open_uncached(p: &std::path::Path) -> std::io::Result<std::fs::File> {
    std::fs::File::open(p)
}

/// Linux: drop the file's pages from the cache, so the read hits the disk.
#[cfg(target_os = "linux")]
pub(crate) fn drop_cache(f: &std::fs::File) {
    use std::os::unix::io::AsRawFd;
    unsafe {
        libc::posix_fadvise(f.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED);
    }
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn drop_cache(_: &std::fs::File) {}

fn history_path() -> PathBuf {
    crate::rgb::config_dir().parent().map(|p| p.join("benchmark.json")).unwrap_or_else(|| PathBuf::from("benchmark.json"))
}

/// Past results, newest first.
pub fn history() -> Vec<Result> {
    std::fs::read_to_string(history_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(r: &Result) {
    let mut h = history();
    h.insert(0, r.clone());
    h.truncate(KEEP);
    if let Ok(s) = serde_json::to_string_pretty(&h) {
        let _ = std::fs::write(history_path(), s);
    }
}

/// Removes the saved results.
pub fn clear_history() {
    let _ = std::fs::remove_file(history_path());
}

/// A leftover test file from a run that was cut off (power loss, crash).
pub fn clean_leftovers() {
    let _ = std::fs::remove_file(disk_dir().join(DISK_FILE));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_matches_android() {
        // Bench.kt checks the same two numbers; if the unit changes here, the
        // Android one has to change with it
        assert_eq!(unit(0), 16031745875932852815);
        assert_eq!(unit(12345), 15866235487391439900);
    }

    /// The whole run on this machine (about 30 s): `cargo test -p markii-core --release full_run -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn full_run() {
        let b = global();
        b.start("test".into());
        std::thread::sleep(Duration::from_millis(200));
        while b.running() {
            std::thread::sleep(Duration::from_millis(200));
        }
        let st = b.state();
        println!("{:?}\n{:?}", st.error, st.current);
        assert!(st.error.is_none());
        assert!(!disk_dir().join(DISK_FILE).exists());
    }

    #[test]
    fn aligned() {
        let mut b = AlignedBuf::new(BLOCK);
        assert_eq!(b.as_mut().as_ptr() as usize % 4096, 0);
        assert_eq!(b.as_ref().len(), BLOCK);
    }
}
