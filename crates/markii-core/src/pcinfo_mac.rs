//! PC identification on macOS: `sysctl` for the CPU and `system_profiler -json`
//! for the model, GPUs, RAM modules and disks. Read-only.

use crate::pcinfo::{DiskModel, PcInfo, RamModule};
use serde_json::Value;
use std::process::Command;

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(cmd).args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn sysctl(k: &str) -> String {
    run("sysctl", &["-n", k]).unwrap_or_default()
}

fn profiler(kind: &str) -> Value {
    run("system_profiler", &[kind, "-json"]).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null)
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("").trim()
}

/// "8 GB" / "512 MB" / "1 TB" -> GB.
fn gb(s: &str) -> f64 {
    let mut it = s.split_whitespace();
    let n: f64 = it.next().and_then(|n| n.replace(',', ".").parse().ok()).unwrap_or(0.0);
    match it.next() {
        Some("TB") => n * 1024.0,
        Some("MB") => n / 1024.0,
        _ => n,
    }
}

/// "0x43543130..." (hex of ASCII) -> text.
fn hex_ascii(s: &str) -> String {
    let h = s.trim_start_matches("0x");
    let b: Vec<u8> = (0..h.len() / 2).filter_map(|i| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).ok()).collect();
    if b.is_empty() || !b.iter().all(|c| c.is_ascii_graphic() || *c == b' ') {
        return s.to_string();
    }
    String::from_utf8_lossy(&b).trim().to_string()
}

fn ram(info: &mut PcInfo) {
    let v = profiler("SPMemoryDataType");
    let Some(items) = v["SPMemoryDataType"][0]["_items"].as_array() else { return };
    for m in items {
        let size = gb(text(m, "dimm_size"));
        if size <= 0.0 {
            continue; // empty slot
        }
        let speed = text(m, "dimm_speed").split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let kind = match text(m, "dimm_type") {
            "DDR5" => 34,
            "DDR4" => 26,
            "DDR3" => 24,
            "LPDDR4" | "LPDDR4X" => 30,
            "LPDDR5" => 35,
            _ => 0,
        };
        info.ram.push(RamModule {
            slot: text(m, "_name").to_string(),
            size_gb: size,
            speed,
            configured: speed,
            kind,
            part: hex_ascii(text(m, "dimm_part_number")),
            ..Default::default()
        });
    }
    info.ram_slots = items.len() as u32;
}

fn disks(info: &mut PcInfo) {
    for kind in ["SPSerialATADataType", "SPNVMeDataType"] {
        let v = profiler(kind);
        for ctl in v[kind].as_array().into_iter().flatten() {
            for d in ctl["_items"].as_array().into_iter().flatten() {
                let ssd = text(d, "spsata_medium_type") != "Rotational";
                let nvme = kind == "SPNVMeDataType";
                info.disks.push(DiskModel {
                    model: text(d, "device_model").to_string().trim().to_string().chars().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" "),
                    size_gb: (d["size_in_bytes"].as_f64().unwrap_or(0.0) / 1e9).round(),
                    media: if ssd || nvme { "SSD".into() } else { "HDD".into() },
                    bus: if nvme { "NVMe".into() } else { "SATA".into() },
                });
            }
        }
    }
    for d in &mut info.disks {
        if d.model.is_empty() {
            d.model = "Disco".into();
        }
    }
}

pub fn collect() -> PcInfo {
    let mut info = PcInfo { maker: "Apple".into(), ..Default::default() };
    let hw = profiler("SPHardwareDataType");
    let h = &hw["SPHardwareDataType"][0];
    info.model = {
        let name = text(h, "machine_name");
        let id = text(h, "machine_model");
        let id = if id.is_empty() { sysctl("hw.model") } else { id.to_string() };
        if name.is_empty() { id } else { format!("{name} ({id})") }
    };
    info.board_maker = "Apple".into();
    info.board = {
        let id = text(h, "machine_model");
        if id.is_empty() { sysctl("hw.model") } else { id.to_string() }
    };
    info.bios = text(h, "boot_rom_version").to_string();
    let ver = run("sw_vers", &["-productVersion"]).unwrap_or_default();
    info.os = format!("macOS {ver}").trim().to_string();
    info.os_build = format!("build {}", run("sw_vers", &["-buildVersion"]).unwrap_or_default());
    info.cpu = sysctl("machdep.cpu.brand_string").split_whitespace().collect::<Vec<_>>().join(" ");
    info.cpu_cores = sysctl("hw.physicalcpu").parse().unwrap_or(0);
    info.cpu_threads = sysctl("hw.logicalcpu").parse().unwrap_or(0);
    info.cpu_max_mhz = (sysctl("hw.cpufrequency_max").parse::<f64>().unwrap_or(0.0) / 1e6) as u32;
    info.cpu_l3_kb = (sysctl("hw.l3cachesize").parse::<f64>().unwrap_or(0.0) / 1024.0) as u32;
    let gp = profiler("SPDisplaysDataType");
    info.gpus = gp["SPDisplaysDataType"].as_array().into_iter().flatten().map(|g| text(g, "sppci_model").to_string()).filter(|n| !n.is_empty()).collect();
    ram(&mut info);
    disks(&mut info);
    info
}
