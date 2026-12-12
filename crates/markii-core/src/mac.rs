//! macOS sensor backend (Intel). Temperatures and fans come from the SMC through
//! IOKit; GPU load comes from the `IOAccelerator` performance statistics. Readings
//! are put in the same shape the LibreHardwareMonitor helper uses on Windows
//! ([`lhm::Sample`]) so [`lhm::map`] turns them into a snapshot the same way on
//! every system. Everything is read-only.

use crate::lhm::{Hw, Sample, Sensor};
use std::ffi::{c_char, c_void, CString};
use std::process::Command;

type Kern = i32;
type MachPort = u32;

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    static mach_task_self_: MachPort;
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(master: MachPort, matching: *mut c_void) -> MachPort;
    fn IOServiceOpen(service: MachPort, owner: MachPort, kind: u32, conn: *mut MachPort) -> Kern;
    fn IOServiceClose(conn: MachPort) -> Kern;
    fn IOObjectRelease(obj: MachPort) -> Kern;
    fn IOConnectCallStructMethod(conn: MachPort, selector: u32, input: *const c_void, input_size: usize, output: *mut c_void, output_size: *mut usize) -> Kern;
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Vers {
    major: u8,
    minor: u8,
    build: u8,
    reserved: u8,
    release: u16,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct PLimit {
    version: u16,
    length: u16,
    cpu: u32,
    gpu: u32,
    mem: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct KeyInfo {
    size: u32,
    kind: u32,
    attrs: u8,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct KeyData {
    key: u32,
    vers: Vers,
    plimit: PLimit,
    info: KeyInfo,
    result: u8,
    status: u8,
    data8: u8,
    data32: u32,
    bytes: [u8; 32],
}

const SMC_READ_BYTES: u8 = 5;
const SMC_READ_KEYINFO: u8 = 9;

struct Smc {
    conn: MachPort,
}

fn fourcc(s: &str) -> u32 {
    s.bytes().fold(0u32, |a, b| (a << 8) | b as u32)
}

impl Smc {
    fn open() -> Option<Smc> {
        unsafe {
            let name = CString::new("AppleSMC").ok()?;
            let svc = IOServiceGetMatchingService(0, IOServiceMatching(name.as_ptr()));
            if svc == 0 {
                return None;
            }
            let mut conn = 0;
            let r = IOServiceOpen(svc, mach_task_self_, 0, &mut conn);
            IOObjectRelease(svc);
            (r == 0 && conn != 0).then_some(Smc { conn })
        }
    }

    fn call(&self, input: &KeyData) -> Option<KeyData> {
        let mut out = KeyData::default();
        let mut size = std::mem::size_of::<KeyData>();
        let r = unsafe { IOConnectCallStructMethod(self.conn, 2, input as *const _ as *const c_void, size, &mut out as *mut _ as *mut c_void, &mut size) };
        (r == 0 && out.result == 0).then_some(out)
    }

    /// Reads a key as a number. Supports the types the Intel SMC uses for sensors.
    fn read(&self, key: &str) -> Option<f64> {
        let mut q = KeyData { key: fourcc(key), data8: SMC_READ_KEYINFO, ..Default::default() };
        let info = self.call(&q)?.info;
        q.info = info;
        q.data8 = SMC_READ_BYTES;
        let b = self.call(&q)?.bytes;
        let kind = info.kind.to_be_bytes();
        let v = match (&kind, info.size) {
            (b"sp78", 2) => i16::from_be_bytes([b[0], b[1]]) as f64 / 256.0,
            (b"fpe2", 2) => u16::from_be_bytes([b[0], b[1]]) as f64 / 4.0,
            (b"flt ", 4) => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            (b"ui8 ", 1) => b[0] as f64,
            (b"ui16", 2) => u16::from_be_bytes([b[0], b[1]]) as f64,
            (b"ui32", 4) => u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as f64,
            // other fixed-point types: the last hex digit is the number of fraction bits
            ([b's', b'p', _, f], 2) => i16::from_be_bytes([b[0], b[1]]) as f64 / f64::from(1u32 << (*f as char).to_digit(16)?),
            ([b'f', b'p', _, f], 2) => u16::from_be_bytes([b[0], b[1]]) as f64 / f64::from(1u32 << (*f as char).to_digit(16)?),
            _ => return None,
        };
        Some(v)
    }
}

impl Drop for Smc {
    fn drop(&mut self) {
        unsafe { IOServiceClose(self.conn) };
    }
}

fn s(t: &str, n: impl Into<String>, v: Option<f64>) -> Sensor {
    Sensor { t: t.into(), n: n.into(), v }
}

fn plausible(v: f64) -> bool {
    v > 1.0 && v < 120.0
}

/// (is Intel, "Device Utilization %") of each accelerator that reports it.
fn gpu_loads() -> Vec<(bool, f64)> {
    let Ok(o) = Command::new("ioreg").args(["-r", "-c", "IOAccelerator", "-d", "1"]).output() else { return Vec::new() };
    let txt = String::from_utf8_lossy(&o.stdout);
    txt.split("+-o ")
        .filter_map(|acc| {
            let i = acc.find("\"Device Utilization %\"=")?;
            let v = acc[i + 23..].split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
            Some((acc.lines().next()?.contains("Intel"), v))
        })
        .collect()
}

struct MacGpu {
    name: String,
    integrated: bool,
    vram_mb: Option<f64>,
}

/// The GPUs system_profiler lists, dedicated (AMD/NVIDIA) first.
fn gpus() -> Vec<MacGpu> {
    let Ok(o) = Command::new("system_profiler").args(["SPDisplaysDataType", "-json"]).output() else { return Vec::new() };
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap_or_default();
    let mut out: Vec<MacGpu> = v["SPDisplaysDataType"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| {
            let name = g["sppci_model"].as_str()?.trim().to_string();
            // "4 GB" / "1536 MB"
            let vram = g["spdisplays_vram"].as_str().or(g["_spdisplays_vram"].as_str()).unwrap_or("");
            let n = vram.split_whitespace().next().and_then(|n| n.parse::<f64>().ok());
            let vram_mb = n.map(|n| if vram.contains("GB") { n * 1024.0 } else { n });
            Some(MacGpu { integrated: crate::brands::is_integrated(&name), name, vram_mb })
        })
        .collect();
    out.sort_by_key(|g| g.integrated);
    out
}

pub struct Reader {
    smc: Option<Smc>,
    gpus: Vec<MacGpu>,
}

impl Default for Reader {
    fn default() -> Self {
        Self::new()
    }
}

impl Reader {
    pub fn new() -> Self {
        Self { smc: Smc::open(), gpus: gpus() }
    }

    pub fn sample(&mut self) -> Sample {
        let mut cpu = Hw { t: "Cpu".into(), n: "CPU".into(), id: "/cpu/0".into(), ..Default::default() };
        let mut hw = Vec::new();
        if let Some(smc) = &self.smc {
            // CPU proximity, die, PECI and heat-sink keys: the first one that answers is the package
            let pkg = ["TC0P", "TC0D", "TC0E", "TC0F", "TCXC", "TCAD"].iter().find_map(|k| smc.read(k).filter(|v| plausible(*v)));
            cpu.s.push(s("Temperature", "CPU Package", pkg));
            for n in 0..16u32 {
                let hex = format!("{:X}", n);
                let Some(t) = smc.read(&format!("TC{hex}C")).filter(|v| plausible(*v)) else { continue };
                cpu.s.push(s("Temperature", format!("CPU Core #{}", n + 1), Some(t)));
            }
            let loads = gpu_loads();
            let two = self.gpus.len() > 1;
            // always listed when the system knows a GPU, even if no sensor answers
            for (i, mg) in self.gpus.iter().enumerate() {
                let kind = match crate::brands::gpu(&mg.name).key.as_str() {
                    "nvidia" => "GpuNvidia",
                    "amd" => "GpuAmd",
                    _ => "GpuIntel",
                };
                let mut g = Hw { t: kind.into(), n: mg.name.clone(), id: format!("/gpu/{i}"), ..Default::default() };
                // with two GPUs the TG keys are the dedicated one's; TCGC is the GPU inside the CPU
                let keys: &[&str] = if two && mg.integrated { &["TCGC"] } else { &["TG0P", "TG0D", "TGDD", "TG1D"] };
                g.s.push(s("Temperature", "GPU Core", keys.iter().find_map(|k| smc.read(k).filter(|v| plausible(*v)))));
                g.s.push(s("Load", "GPU Core", loads.iter().find(|l| !two || l.0 == mg.integrated).map(|l| l.1)));
                if !mg.integrated {
                    g.s.push(s("SmallData", "GPU Memory Total", mg.vram_mb));
                }
                hw.push(g);
            }
            let mut b = Hw { t: "SuperIO".into(), n: "SMC".into(), id: "/smc/0".into(), ..Default::default() };
            for (label, key) in [("Palm rest", "Ts0P"), ("Heat sink", "TH0P"), ("Memory", "TM0P"), ("Airflow", "TA0P"), ("Chipset", "TPCD")] {
                if let Some(t) = smc.read(key).filter(|v| plausible(*v)) {
                    b.s.push(s("Temperature", label, Some(t)));
                }
            }
            // memory rail; ram::voltage drops it if it is not a possible memory voltage
            b.s.push(s("Voltage", "Memory", smc.read("VM0R")));
            let fans = smc.read("FNum").unwrap_or(0.0) as u32;
            for i in 0..fans.min(8) {
                let rpm = smc.read(&format!("F{i}Ac"));
                let max = smc.read(&format!("F{i}Mx")).filter(|m| *m > 0.0);
                let name = format!("Fan #{}", i + 1);
                b.s.push(s("Fan", name.clone(), rpm));
                if let (Some(r), Some(m)) = (rpm, max) {
                    b.s.push(s("Control", name, Some((100.0 * r / m).clamp(0.0, 100.0))));
                }
            }
            if b.s.iter().any(|x| x.v.is_some()) {
                hw.push(b);
            }
        }
        hw.insert(0, cpu);
        Sample { pawnio: true, hw, fps: None }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_something() {
        let mut r = super::Reader::new();
        let sm = r.sample();
        let snap = crate::lhm::map(&sm);
        println!("{sm:#?}\ncpu pkg {:?} fans {:?}", snap.cpu.package, snap.fans.len());
        assert!(!sm.hw.is_empty());
    }
}
