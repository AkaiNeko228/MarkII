//! Memory helpers shared by the front ends: SPD timings in clock cycles and the
//! motherboard slot map (which slots exist and which hold a module).

use crate::hw::{Dimm, MemLive, MemProfile, Spd};
use crate::pcinfo::{PcInfo, RamModule};
use regex::Regex;
use std::sync::OnceLock;

/// Converts an SPD time (ns) to clock cycles at `mts` MT/s, JEDEC-style rounding.
pub fn cycles(t_ns: f64, mts: u32) -> Option<u32> {
    if mts == 0 || !t_ns.is_finite() || t_ns <= 0.0 {
        return None;
    }
    let tck = 2000.0 / mts as f64;
    Some((t_ns / tck - 0.025).ceil().max(1.0) as u32)
}

/// First-word latency in ns for a CAS latency in cycles.
pub fn cas_ns(cl: u32, mts: u32) -> Option<f64> {
    (mts > 0).then(|| cl as f64 * 2000.0 / mts as f64)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Timings {
    pub cl: u32,
    pub trcd: u32,
    pub trp: u32,
    pub tras: u32,
    pub trfc: Option<u32>,
    /// Where they come from: "em uso", "XMP 1", "EXPO 1", "JEDEC".
    pub from: String,
}

fn running(m: &RamModule) -> u32 {
    if m.configured > 0 { m.configured } else { m.speed }
}

/// Speed of the module's JEDEC (non-overclocked) timings.
fn jedec_mts(s: &Spd) -> Option<f64> {
    s.tck_min.filter(|t| *t > 0.0).map(|t| 2000.0 / t)
}

/// The XMP / EXPO profile the module is running: same speed, and either faster than the
/// module's JEDEC speed or with the profile's voltage set in the BIOS.
fn active_profile<'a>(m: &RamModule, s: &'a Spd) -> Option<&'a MemProfile> {
    let mts = running(m) as f64;
    let faster = jedec_mts(s).is_some_and(|j| mts > j * 1.02);
    let standard = if m.kind == 34 { 1.1 } else { 1.2 };
    s.profiles
        .iter()
        .filter(|p| p.tck > 0.0 && (2000.0 / p.tck - mts).abs() < mts * 0.02)
        .find(|p| faster || (p.volts > standard + 0.04 && (m.mv as f64 / 1000.0 - p.volts).abs() < 0.016))
}

/// Timings of a module, best source first: what the memory controller is using, the active
/// XMP / EXPO profile, the JEDEC times. `None` when it is overclocked by hand and the
/// controller can't be read: the JEDEC times would be wrong.
pub fn timings(m: &RamModule, spd: Option<&Spd>, live: Option<&MemLive>) -> Option<Timings> {
    if let Some(l) = live {
        return Some(Timings { cl: l.cl, trcd: l.trcd, trp: l.trp, tras: l.tras, trfc: l.trfc, from: "em uso".into() });
    }
    let (s, mts) = (spd?, running(m));
    let cyc = |v: f64| cycles(v, mts);
    // DDR5 only has even CAS latencies
    let cl = |v: f64| cyc(v).map(|c| if matches!(m.kind, 34 | 35) { c + c % 2 } else { c });
    if let Some(p) = active_profile(m, s) {
        return Some(Timings { cl: cl(p.taa)?, trcd: cyc(p.trcd)?, trp: cyc(p.trp)?, tras: cyc(p.tras)?, trfc: cyc(p.trfc), from: p.name.clone() });
    }
    if jedec_mts(s).is_some_and(|j| mts as f64 > j * 1.02) {
        return None;
    }
    Some(Timings { cl: cl(s.taa?)?, trcd: cyc(s.trcd?)?, trp: cyc(s.trp?)?, tras: cyc(s.tras?)?, trfc: s.trfc.and_then(cyc), from: "JEDEC".into() })
}

/// Voltage the module's PMIC is set to. Some PMICs can use two scales: when both readings are
/// possible, the one closest to the active profile is it (1.1 V, the standard, without one).
fn pmic(m: &RamModule, spd: Option<&Spd>, (lo, hi): (f64, f64)) -> Option<f64> {
    let s = spd?;
    let near = active_profile(m, s).map_or(1.1, |p| p.volts);
    s.vdd.iter().copied().filter(|v| (lo..=hi).contains(v)).min_by(|a, b| (a - near).abs().total_cmp(&(b - near).abs()))
}

/// Memory voltage and where it comes from. Readings outside what the memory type can use
/// (another rail, a wrong scale) are ignored. DDR5 makes its voltage on the module, so the
/// board's sensor does not measure it: only used when nothing else is known.
pub fn voltage(m: &RamModule, spd: Option<&Spd>, dimms: &[Dimm], board: Option<f64>) -> Option<(f64, String)> {
    let (lo, hi) = match m.kind {
        24 => (1.2, 1.8),
        26 => (1.1, 1.7),
        34 => (1.0, 1.7),
        30 | 35 => (0.4, 1.3),
        _ => (0.9, 2.0),
    };
    let dimm = dimms.iter().find_map(|d| d.voltage).map(|v| (v, "medida no pente".to_string()));
    let board = board.map(|v| (v, "medida na placa-mãe".to_string()));
    let profile = spd.and_then(|s| active_profile(m, s)).map(|p| (p.volts, format!("perfil {}", p.name)));
    let bios = (m.mv > 0).then(|| (m.mv as f64 / 1000.0, "informada pela BIOS".to_string()));
    let order = if m.kind == 34 {
        // 1.1 V is what BIOSes report by default; any other value was set by someone
        let (set, default) = if m.mv != 1100 { (bios, None) } else { (None, bios) };
        vec![dimm, pmic(m, spd, (lo, hi)).map(|v| (v, "ajustada no pente".to_string())), set, profile, default, board]
    } else {
        vec![dimm, board, profile, bios]
    };
    order.into_iter().flatten().find(|(v, _)| (lo..=hi).contains(v))
}

/// Standard CAS latency for a speed, for systems that don't report timings (Macs, which
/// don't overclock memory).
pub fn standard_cl(kind: u32, mts: u32) -> Option<u32> {
    Some(match (kind, mts) {
        (24, 1066..=1067) => 7,
        (24, 1333..=1334) => 9,
        (24, 1600) => 11,
        (24, 1866..=1867) => 13,
        (26, 2133) => 15,
        (26, 2400) => 17,
        (26, 2666..=2667) => 19,
        (26, 2933) => 21,
        (26, 3200) => 22,
        _ => return None,
    })
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Slot {
    pub name: String,
    pub module: Option<RamModule>,
}

fn loc_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)channel\s*([A-H])\W*dimm\s*(\d)").unwrap())
}

/// How many memory slots the board has. Many BIOSes copy a 4-slot SMBIOS template,
/// so a board with an Intel chipset limited to one DIMM per channel (H310, H410,
/// H510, H610) is capped at 2, unless more modules are actually installed.
pub fn slot_count(pc: &PcInfo) -> usize {
    static R: OnceLock<Regex> = OnceLock::new();
    let one_dpc = R.get_or_init(|| Regex::new(r"(?i)\bH[3-6]10").unwrap());
    let mut n = pc.ram_slots as usize;
    if n > 2 && one_dpc.is_match(&pc.board) {
        n = 2;
    }
    n.max(pc.ram.len())
}

/// Builds the list of slots the board reports, marking the populated ones.
/// SMBIOS gives the slot count and each module's locator ("ChannelB-DIMM0");
/// empty slot names are inferred from that pattern when the board uses it.
pub fn slots(pc: &PcInfo) -> Vec<Slot> {
    let n = slot_count(pc);
    if n == 0 {
        return Vec::new();
    }
    let parsed: Vec<Option<(char, u32)>> = pc
        .ram
        .iter()
        .map(|m| loc_re().captures(&m.slot).map(|c| (c[1].to_ascii_uppercase().chars().next().unwrap_or('A'), c[2].parse().unwrap_or(0))))
        .collect();
    if !pc.ram.is_empty() && parsed.iter().all(|p| p.is_some()) {
        let channels = if n >= 2 && n % 2 == 0 { 2 } else { 1 };
        let per = n / channels;
        let base = parsed.iter().flatten().map(|p| p.1).min().unwrap_or(0).min(1);
        let mut out = Vec::new();
        for ch in 0..channels {
            let letter = (b'A' + ch as u8) as char;
            for d in 0..per {
                let dimm = base + d as u32;
                let module = pc.ram.iter().zip(&parsed).find(|(_, p)| **p == Some((letter, dimm))).map(|(m, _)| m.clone());
                out.push(Slot { name: format!("{letter}{dimm}"), module });
            }
        }
        // Modules whose locator fell outside the inferred grid still get shown.
        for (m, p) in pc.ram.iter().zip(&parsed) {
            if !out.iter().any(|s| s.module.as_ref().is_some_and(|x| x.slot == m.slot)) {
                let (l, d) = p.unwrap();
                out.push(Slot { name: format!("{l}{d}"), module: Some(m.clone()) });
            }
        }
        return out;
    }
    (0..n)
        .map(|i| Slot {
            name: pc.ram.get(i).map(|m| m.slot.clone()).unwrap_or_else(|| format!("Slot {}", i + 1)),
            module: pc.ram.get(i).cloned(),
        })
        .collect()
}

/// "Single", "Dual", "Quad"... from how many distinct channels hold a module.
pub fn channel_mode(pc: &PcInfo) -> &'static str {
    let mut ch: Vec<char> = pc.ram.iter().filter_map(|m| loc_re().captures(&m.slot)).map(|c| c[1].to_ascii_uppercase().chars().next().unwrap_or('A')).collect();
    ch.sort();
    ch.dedup();
    let n = if ch.is_empty() { pc.ram.len().min(2) } else { ch.len() };
    match n {
        0 => "—",
        1 => "Single channel",
        2 => "Dual channel",
        3 => "Triple channel",
        _ => "Quad channel",
    }
}

#[cfg(test)]
mod timing_tests {
    use super::*;

    fn ddr5(configured: u32, mv: u32) -> RamModule {
        RamModule { kind: 34, speed: configured, configured, mv, ..Default::default() }
    }

    fn spd() -> Spd {
        // 4800 MT/s JEDEC kit with a 6000 CL30 EXPO profile at 1.35 V
        let p = MemProfile { name: "EXPO 1".into(), volts: 1.35, tck: 0.333, taa: 10.0, trcd: 12.0, trp: 12.0, tras: 25.333, trfc: 295.0 };
        Spd { tck_min: Some(0.416), taa: Some(16.0), trcd: Some(16.0), trp: Some(16.0), tras: Some(32.0), trfc: Some(295.0), profiles: vec![p], ..Default::default() }
    }

    #[test]
    fn ddr5_jedec_cl_is_even() {
        let t = timings(&ddr5(4800, 1100), Some(&spd()), None).unwrap();
        assert_eq!((t.cl, t.trcd, t.trp, t.tras, t.trfc, t.from.as_str()), (40, 39, 39, 77, Some(708), "JEDEC"));
    }

    #[test]
    fn ddr5_profile_sets_timings_and_voltage() {
        let m = ddr5(6000, 1100); // many BIOSes keep reporting 1.1 V
        let s = spd();
        let t = timings(&m, Some(&s), None).unwrap();
        assert_eq!((t.cl, t.trcd, t.trp, t.tras, t.trfc, t.from.as_str()), (30, 36, 36, 76, Some(885), "EXPO 1"));
        assert_eq!(voltage(&m, Some(&s), &[], Some(1.1)), Some((1.35, "perfil EXPO 1".into())));
    }

    #[test]
    fn manual_overclock_is_not_guessed_and_live_wins() {
        let m = ddr5(6400, 0);
        assert_eq!(timings(&m, Some(&spd()), None), None);
        let live = MemLive { cl: 32, trcd: 38, trp: 38, tras: 80, trfc: Some(512) };
        let t = timings(&m, Some(&spd()), Some(&live)).unwrap();
        assert_eq!((t.cl, t.trfc), (32, Some(512)));
    }

    #[test]
    fn ddr5_voltage_is_the_one_set_not_the_profile() {
        // 7800X3D with a 1.40 V EXPO kit running at 1.35 V: the PMIC byte is 220
        let mut s = spd();
        s.profiles[0].volts = 1.4;
        s.vdd = vec![1.35, 1.9];
        assert_eq!(voltage(&ddr5(6000, 1100), Some(&s), &[], None), Some((1.35, "ajustada no pente".into())));
        // 1.40 V on the PMIC's other scale reads 1.10 V on the standard one
        s.vdd = vec![1.1, 1.4];
        assert_eq!(voltage(&ddr5(6000, 1100), Some(&s), &[], None).unwrap().0, 1.4);
        // no PMIC: what the BIOS was set to beats the profile
        s.vdd.clear();
        assert_eq!(voltage(&ddr5(6000, 1350), Some(&s), &[], None), Some((1.35, "informada pela BIOS".into())));
    }

    #[test]
    fn implausible_voltage_is_ignored() {
        let m = RamModule { kind: 26, configured: 3200, mv: 1200, ..Default::default() };
        // 0.6 V is the termination rail
        assert_eq!(voltage(&m, None, &[], Some(0.6)).unwrap().0, 1.2);
        assert_eq!(voltage(&m, None, &[], Some(1.352)).unwrap().0, 1.352);
    }
}

#[cfg(test)]
mod slot_tests {
    use super::*;

    #[test]
    fn h310_has_two_slots_even_if_smbios_says_four() {
        let m = RamModule { slot: "ChannelB-DIMM0".into(), size_gb: 16.0, ..Default::default() };
        let pc = PcInfo { board: "H310M H 2.0".into(), ram_slots: 4, ram: vec![m.clone()], ..Default::default() };
        let s = slots(&pc);
        assert_eq!(s.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["A0", "B0"]);
        assert!(s[1].module.is_some());
        let b450 = PcInfo { board: "B450M DS3H".into(), ram_slots: 4, ram: vec![m], ..Default::default() };
        assert_eq!(slot_count(&b450), 4);
    }
}
