//! Extra monitor: the tablet as a real second screen.
//!
//! Windows only sees a monitor when a display driver offers one. Mark II uses
//! the "Virtual Display Driver" (open source, MttVDD) installed separately:
//! it adds a monitor (\\.\DISPLAYn) that Windows extends the desktop onto.
//! Mark II captures that monitor, sends it as JPEG frames to the paired app
//! (remote.rs, GET /v1/screen) and turns the app's touches into mouse input on
//! the same monitor (POST /v1/input). Off by default ("Permitir monitor extra").
//!
//! The monitor is on the desktop only while the app shows it: [`acquire`] puts
//! it there when a stream starts, [`release`] takes it off a few seconds after
//! the last one ends (no admin needed; Windows moves its windows back).

use serde::Deserialize;

/// Name the Virtual Display Driver gives its adapter.
pub const VDD_NAME: &str = "Virtual Display Driver";

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    /// \\.\DISPLAYn
    pub device: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// A touch from the app; x and y go from 0 to 1 inside the monitor.
#[derive(Clone, Debug, Deserialize)]
pub struct Input {
    /// move | down | up | click | right | scroll
    pub t: String,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    /// scroll: wheel steps (+ = up)
    #[serde(default)]
    pub d: f64,
}

#[cfg(windows)]
mod win {
    use super::{Input, Monitor, VDD_NAME};
    use windows_sys::Win32::Foundation::{BOOL, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    fn wide_str(w: &[u16]) -> String {
        let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
        String::from_utf16_lossy(&w[..n])
    }

    /// Every monitor on the desktop: (\\.\DISPLAYn, rect).
    fn monitors() -> Vec<(String, RECT)> {
        unsafe extern "system" fn cb(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
            let out = &mut *(data as *mut Vec<(String, RECT)>);
            let mut mi: MONITORINFOEXW = std::mem::zeroed();
            mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(h, &mut mi as *mut _ as *mut MONITORINFO) != 0 {
                out.push((wide_str(&mi.szDevice), mi.monitorInfo.rcMonitor));
            }
            1
        }
        let mut out: Vec<(String, RECT)> = Vec::new();
        unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(cb), &mut out as *mut _ as LPARAM) };
        out
    }

    /// The monitor of the Virtual Display Driver, when it is on the desktop.
    pub fn find() -> Option<Monitor> {
        let mut i = 0;
        loop {
            let mut dd: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
            dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
            if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut dd, 0) } == 0 {
                return None;
            }
            i += 1;
            if wide_str(&dd.DeviceString).contains(VDD_NAME) && dd.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP != 0 {
                let name = wide_str(&dd.DeviceName);
                let (_, r) = monitors().into_iter().find(|(n, _)| *n == name)?;
                return Some(Monitor { device: name, x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top });
            }
        }
    }

    /// The driver's adapter (\\.\DISPLAYn), on the desktop or not.
    fn adapter() -> Option<String> {
        let mut i = 0;
        loop {
            let mut dd: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
            dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
            if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut dd, 0) } == 0 {
                return None;
            }
            if wide_str(&dd.DeviceString).contains(VDD_NAME) {
                return Some(wide_str(&dd.DeviceName));
            }
            i += 1;
        }
    }

    /// Whether the driver is installed at all (its adapter exists, attached or not).
    pub fn driver_present() -> bool {
        adapter().is_some()
    }

    // ---- turning the monitor on and off: the display topology API (SetDisplayConfig),
    // the same thing Windows' own display settings do; no admin needed, and Windows
    // keeps the monitor's place and resolution in its database between uses.
    use windows_sys::Win32::Devices::Display::*;

    type Config = (Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>);

    fn query(flags: QUERY_DISPLAY_CONFIG_FLAGS) -> Result<Config, String> {
        unsafe {
            let (mut np, mut nm) = (0u32, 0u32);
            let r = GetDisplayConfigBufferSizes(flags, &mut np, &mut nm);
            if r != 0 {
                return Err(format!("o Windows não listou as telas (erro {r})"));
            }
            let mut p: Vec<DISPLAYCONFIG_PATH_INFO> = vec![std::mem::zeroed(); np as usize];
            let mut m: Vec<DISPLAYCONFIG_MODE_INFO> = vec![std::mem::zeroed(); nm as usize];
            let r = QueryDisplayConfig(flags, &mut np, p.as_mut_ptr(), &mut nm, m.as_mut_ptr(), std::ptr::null_mut());
            if r != 0 {
                return Err(format!("o Windows não listou as telas (erro {r})"));
            }
            p.truncate(np as usize);
            m.truncate(nm as usize);
            Ok((p, m))
        }
    }

    /// \\.\DISPLAYn of a path's source.
    fn source_name(p: &DISPLAYCONFIG_PATH_INFO) -> String {
        unsafe {
            let mut r: DISPLAYCONFIG_SOURCE_DEVICE_NAME = std::mem::zeroed();
            r.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            r.header.size = std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            r.header.adapterId = p.sourceInfo.adapterId;
            r.header.id = p.sourceInfo.id;
            if DisplayConfigGetDeviceInfo(&mut r.header) != 0 {
                return String::new();
            }
            wide_str(&r.viewGdiDeviceName)
        }
    }

    fn apply(paths: &[DISPLAYCONFIG_PATH_INFO], modes: &[DISPLAYCONFIG_MODE_INFO]) -> Result<(), String> {
        let flags = SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_SAVE_TO_DATABASE | SDC_ALLOW_CHANGES;
        let r = unsafe { SetDisplayConfig(paths.len() as u32, paths.as_ptr(), modes.len() as u32, modes.as_ptr(), flags) };
        if r == 0 {
            Ok(())
        } else {
            Err(format!("o Windows recusou mudar as telas (erro {r})"))
        }
    }

    /// Puts the virtual monitor on the desktop, where it was last time.
    pub fn attach() -> Result<(), String> {
        if find().is_some() {
            return Ok(());
        }
        let name = adapter().ok_or("o driver de tela virtual não está instalado")?;
        let (mut paths, modes) = query(QDC_ONLY_ACTIVE_PATHS)?;
        let (all, _) = query(QDC_ALL_PATHS)?;
        let mut p = *all
            .iter()
            .find(|p| p.targetInfo.targetAvailable != 0 && p.flags & DISPLAYCONFIG_PATH_ACTIVE == 0 && source_name(p) == name)
            .ok_or("o Windows não ofereceu a tela virtual")?;
        p.flags |= DISPLAYCONFIG_PATH_ACTIVE;
        // let Windows pick the mode and place (its database remembers the last ones)
        p.sourceInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
        p.targetInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
        paths.push(p);
        apply(&paths, &modes)
    }

    /// Takes the virtual monitor off the desktop: Windows stops drawing it and
    /// moves its windows back to the other screens.
    pub fn detach() -> Result<(), String> {
        let Some(m) = find() else { return Ok(()) };
        let (paths, modes) = query(QDC_ONLY_ACTIVE_PATHS)?;
        let keep: Vec<_> = paths.iter().copied().filter(|p| source_name(p) != m.device).collect();
        if keep.len() == paths.len() || keep.is_empty() {
            return Ok(());
        }
        apply(&keep, &modes)
    }

    /// Screen grabber for one monitor: a memory DC + DIB kept between frames.
    pub struct Capture {
        mem: HDC,
        bmp: HBITMAP,
        old: HGDIOBJ,
        bits: *mut u8,
        w: i32,
        h: i32,
    }

    impl Capture {
        pub fn new() -> Self {
            Capture { mem: std::ptr::null_mut(), bmp: std::ptr::null_mut(), old: std::ptr::null_mut(), bits: std::ptr::null_mut(), w: 0, h: 0 }
        }

        fn free(&mut self) {
            unsafe {
                if !self.mem.is_null() {
                    SelectObject(self.mem, self.old);
                    DeleteObject(self.bmp);
                    DeleteDC(self.mem);
                }
            }
            self.mem = std::ptr::null_mut();
            self.w = 0;
            self.h = 0;
        }

        /// BGRA pixels of the monitor (cursor drawn in), top row first.
        pub fn grab(&mut self, m: &Monitor) -> Result<&[u8], String> {
            unsafe {
                let screen = GetDC(std::ptr::null_mut());
                if screen.is_null() {
                    return Err("GetDC falhou".into());
                }
                if self.w != m.w || self.h != m.h || self.mem.is_null() {
                    self.free();
                    let mut bi: BITMAPINFO = std::mem::zeroed();
                    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                    bi.bmiHeader.biWidth = m.w;
                    bi.bmiHeader.biHeight = -m.h; // top-down
                    bi.bmiHeader.biPlanes = 1;
                    bi.bmiHeader.biBitCount = 32;
                    bi.bmiHeader.biCompression = BI_RGB;
                    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
                    let mem = CreateCompatibleDC(screen);
                    let bmp = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                    if mem.is_null() || bmp.is_null() || bits.is_null() {
                        ReleaseDC(std::ptr::null_mut(), screen);
                        return Err("não consegui criar a imagem da tela".into());
                    }
                    self.old = SelectObject(mem, bmp);
                    (self.mem, self.bmp, self.bits, self.w, self.h) = (mem, bmp, bits as *mut u8, m.w, m.h);
                }
                let ok = BitBlt(self.mem, 0, 0, m.w, m.h, screen, m.x, m.y, SRCCOPY);
                ReleaseDC(std::ptr::null_mut(), screen);
                if ok == 0 {
                    return Err("o Windows não deixou capturar a tela (tela bloqueada?)".into());
                }
                // the mouse pointer is not part of the screen image: draw it
                let mut ci: CURSORINFO = std::mem::zeroed();
                ci.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
                if GetCursorInfo(&mut ci) != 0 && ci.flags & CURSOR_SHOWING != 0 {
                    let (px, py) = (ci.ptScreenPos.x - m.x, ci.ptScreenPos.y - m.y);
                    if px >= -32 && py >= -32 && px < m.w && py < m.h {
                        let mut ii: ICONINFO = std::mem::zeroed();
                        let (mut hx, mut hy) = (0, 0);
                        if GetIconInfo(ci.hCursor, &mut ii) != 0 {
                            hx = ii.xHotspot as i32;
                            hy = ii.yHotspot as i32;
                            if !ii.hbmMask.is_null() {
                                DeleteObject(ii.hbmMask);
                            }
                            if !ii.hbmColor.is_null() {
                                DeleteObject(ii.hbmColor);
                            }
                        }
                        DrawIconEx(self.mem, px - hx, py - hy, ci.hCursor, 0, 0, 0, std::ptr::null_mut(), DI_NORMAL);
                    }
                }
                GdiFlush();
                Ok(std::slice::from_raw_parts(self.bits, (m.w * m.h * 4) as usize))
            }
        }
    }

    impl Drop for Capture {
        fn drop(&mut self) {
            self.free();
        }
    }

    fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: data as _, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
        }
    }

    pub fn input(m: &Monitor, e: &Input) -> Result<(), String> {
        let x = m.x + (e.x.clamp(0.0, 1.0) * (m.w - 1) as f64).round() as i32;
        let y = m.y + (e.y.clamp(0.0, 1.0) * (m.h - 1) as f64).round() as i32;
        let events: Vec<INPUT> = match e.t.as_str() {
            "move" => vec![],
            "down" => vec![mouse(MOUSEEVENTF_LEFTDOWN, 0)],
            "up" => vec![mouse(MOUSEEVENTF_LEFTUP, 0)],
            "click" => vec![mouse(MOUSEEVENTF_LEFTDOWN, 0), mouse(MOUSEEVENTF_LEFTUP, 0)],
            "right" => vec![mouse(MOUSEEVENTF_RIGHTDOWN, 0), mouse(MOUSEEVENTF_RIGHTUP, 0)],
            "scroll" => vec![mouse(MOUSEEVENTF_WHEEL, (e.d.clamp(-20.0, 20.0) * 120.0) as i32)],
            other => return Err(format!("toque desconhecido: {other}")),
        };
        unsafe {
            if e.t != "scroll" {
                SetCursorPos(x, y);
            }
            if !events.is_empty() && SendInput(events.len() as u32, events.as_ptr(), std::mem::size_of::<INPUT>() as i32) as usize != events.len() {
                return Err("o Windows bloqueou o mouse (janela de administrador em foco?)".into());
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
pub use win::{attach, detach, driver_present, find, input, Capture};

#[cfg(not(windows))]
pub fn find() -> Option<Monitor> {
    None
}
#[cfg(not(windows))]
pub fn attach() -> Result<(), String> {
    Err("monitor extra só no Windows".into())
}
#[cfg(not(windows))]
pub fn detach() -> Result<(), String> {
    Ok(())
}

// ---- on demand: the monitor exists only while the app is showing it
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
/// Streams running right now.
static VIEWERS: AtomicUsize = AtomicUsize::new(0);
/// Bumped on every acquire, so a pending "take it off" from an old viewer is dropped.
static EPOCH: AtomicU64 = AtomicU64::new(0);
/// Seconds without a viewer before the monitor is taken off (switching tabs is not leaving).
const GRACE_S: u64 = 8;

/// A viewer starts: puts the virtual monitor on the desktop when needed and
/// waits for Windows to show it. Pair every Ok with [`release`].
pub fn acquire() -> Result<Monitor, String> {
    VIEWERS.fetch_add(1, Ordering::SeqCst);
    EPOCH.fetch_add(1, Ordering::SeqCst);
    let fail = |e: String| {
        VIEWERS.fetch_sub(1, Ordering::SeqCst);
        Err(e)
    };
    if let Some(m) = find() {
        return Ok(m);
    }
    if !driver_present() {
        return fail("o driver de tela virtual (Virtual Display Driver) não está instalado neste PC".into());
    }
    // Inside the GPUI app Windows can refuse to add a screen (access denied) while the
    // same call works from a plain process: then ask a short-lived copy of Mark II.
    if let Err(e) = attach() {
        crate::log::info(format!("monitor extra: {e}; tentando por um processo auxiliar"));
        if let Err(e2) = attach_helper() {
            return fail(format!("{e} / {e2}"));
        }
    }
    crate::log::info("monitor extra: tela virtual ligada");
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if let Some(m) = find() {
            return Ok(m);
        }
    }
    fail("o Windows não mostrou a tela virtual".into())
}

/// Command-line flag of the front end that only turns the virtual monitor on and exits
/// (see [`attach_helper`]); front ends check it first thing in `main`.
pub const ATTACH_FLAG: &str = "--monitor-on";

/// Runs `<this exe> --monitor-on` and waits for it (up to 10 s).
fn attach_helper() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(ATTACH_FLAG);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no console window
    }
    let mut child = cmd.spawn().map_err(|e| format!("processo auxiliar: {e}"))?;
    for _ in 0..100 {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            return if st.success() { Ok(()) } else { Err(format!("processo auxiliar saiu com {st}")) };
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let _ = child.kill();
    Err("processo auxiliar não respondeu".into())
}

/// A viewer ends: after a few seconds with nobody watching, the monitor goes away.
pub fn release() {
    if VIEWERS.fetch_sub(1, Ordering::SeqCst) != 1 {
        return;
    }
    let epoch = EPOCH.load(Ordering::SeqCst);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(GRACE_S));
        if VIEWERS.load(Ordering::SeqCst) == 0 && EPOCH.load(Ordering::SeqCst) == epoch {
            hide();
        }
    });
}

/// Takes the virtual monitor off now (Mark II starting or closing, nobody watching).
pub fn hide() {
    if VIEWERS.load(Ordering::SeqCst) == 0 && find().is_some() {
        match detach() {
            Ok(()) => crate::log::info("monitor extra: tela virtual desligada"),
            Err(e) => crate::log::warn(format!("monitor extra: {e}")),
        }
    }
}
#[cfg(not(windows))]
pub fn driver_present() -> bool {
    false
}
#[cfg(not(windows))]
pub fn input(_m: &Monitor, _e: &Input) -> Result<(), String> {
    Err("monitor extra só no Windows".into())
}
#[cfg(not(windows))]
pub struct Capture;
#[cfg(not(windows))]
impl Capture {
    pub fn new() -> Self {
        Capture
    }
    pub fn grab(&mut self, _m: &Monitor) -> Result<&[u8], String> {
        Err("monitor extra só no Windows".into())
    }
}

/// Cheap fingerprint of a frame (every 61st pixel), to skip sending unchanged screens.
pub fn fingerprint(px: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for c in px.chunks_exact(4).step_by(61) {
        h ^= u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// BGRA -> JPEG.
pub fn jpeg(px: &[u8], w: i32, h: i32, quality: u8) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(160 * 1024);
    jpeg_encoder::Encoder::new(&mut out, quality)
        .encode(px, w as u16, h as u16, jpeg_encoder::ColorType::Bgra)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    /// Changes this PC's screens: run by hand with `cargo test -p markii-core on_off -- --ignored`.
    #[test]
    #[ignore]
    fn on_off() {
        println!("attach: {:?}", super::attach());
        std::thread::sleep(std::time::Duration::from_secs(2));
        println!("found: {:?}", super::find());
        println!("detach: {:?}", super::detach());
    }

    #[test]
    fn jpeg_and_fingerprint() {
        let (w, h) = (64, 40);
        let mut px = vec![0u8; (w * h * 4) as usize];
        let a = super::fingerprint(&px);
        let j = super::jpeg(&px, w, h, 60).unwrap();
        assert!(j.starts_with(&[0xFF, 0xD8]) && j.len() > 100);
        for b in px.iter_mut().step_by(3) {
            *b = 200;
        }
        assert_ne!(a, super::fingerprint(&px));
    }
}
