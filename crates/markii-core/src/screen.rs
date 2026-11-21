//! Extra monitor: the tablet as a real second screen.
//!
//! Windows only sees a monitor when a display driver offers one. Mark II uses
//! the "Virtual Display Driver" (open source, MttVDD) installed separately:
//! it adds a monitor (\\.\DISPLAYn) that Windows extends the desktop onto.
//! Mark II captures that monitor, sends it as JPEG frames to the paired app
//! (remote.rs, GET /v1/screen) and turns the app's touches into mouse input on
//! the same monitor (POST /v1/input). Off by default ("Permitir monitor extra").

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

    /// Whether the driver is installed at all (its adapter exists, attached or not).
    pub fn driver_present() -> bool {
        let mut i = 0;
        loop {
            let mut dd: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
            dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
            if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut dd, 0) } == 0 {
                return false;
            }
            if wide_str(&dd.DeviceString).contains(VDD_NAME) {
                return true;
            }
            i += 1;
        }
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
pub use win::{driver_present, find, input, Capture};

#[cfg(not(windows))]
pub fn find() -> Option<Monitor> {
    None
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
