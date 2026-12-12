//! FPS and sensors over the game, like Afterburner's. It is a separate transparent window
//! that stays on top and lets clicks through: nothing is injected into the game. Because of
//! that it can't cover a game in exclusive full screen, only borderless or windowed ones.
//! The FPS comes from the sensors helper (sensors/Fps.cs).

use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use markii_core::{lhm, Config, Telemetry};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateEventW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Default, PartialEq)]
struct Opts {
    pos: String,
    size: String,
    full: bool,
}

#[derive(Default)]
pub struct Overlay {
    on: AtomicBool,
    /// Bumped on every start/stop, so a window thread that was replaced ends.
    gen: AtomicU32,
    /// Event that tells the helper to measure the FPS while it exists.
    signal: AtomicIsize,
    data: Mutex<(Opts, Option<Telemetry>)>,
}

pub fn global() -> &'static Overlay {
    static O: OnceLock<Overlay> = OnceLock::new();
    O.get_or_init(Overlay::default)
}

impl Overlay {
    /// Turns it on or off and takes the look from the settings.
    pub fn apply(&'static self, c: &Config) {
        self.data.lock().unwrap().0 = Opts { pos: c.overlay_pos.clone(), size: c.overlay_size.clone(), full: c.overlay_full };
        if !c.overlay_enabled {
            return self.stop();
        }
        if self.on.swap(true, Ordering::SeqCst) {
            return;
        }
        let name = wide(&format!("Local\\markii-sensors-{}-fps", std::process::id()));
        self.signal.store(unsafe { CreateEventW(std::ptr::null(), 1, 0, name.as_ptr()) } as isize, Ordering::SeqCst);
        let gen = self.gen.fetch_add(1, Ordering::SeqCst) + 1;
        markii_core::log::info("overlay de FPS: ligado");
        std::thread::spawn(move || unsafe { self.run(gen) });
    }

    pub fn stop(&self) {
        if self.on.swap(false, Ordering::SeqCst) {
            self.gen.fetch_add(1, Ordering::SeqCst);
            let h = self.signal.swap(0, Ordering::SeqCst);
            if h != 0 {
                unsafe { CloseHandle(h as HANDLE) };
            }
            markii_core::log::info("overlay de FPS: desligado");
        }
    }

    pub fn send(&self, t: &Telemetry) {
        if self.on.load(Ordering::Relaxed) {
            self.data.lock().unwrap().1 = Some(t.clone());
        }
    }

    unsafe fn run(&self, gen: u32) {
        let Some(font) = crate::vr::load_font() else { return };
        let class = wide("MarkIIOverlay");
        let inst = GetModuleHandleW(std::ptr::null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(DefWindowProcW);
        wc.hInstance = inst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc); // fails harmlessly the second time
        let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let title = wide("Mark II overlay");
        let hwnd = CreateWindowExW(style, class.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null());
        if hwnd.is_null() {
            markii_core::log::error("overlay de FPS: não consegui criar a janela");
            return;
        }
        // Ctrl+Shift+F10 hides / shows it without leaving the game
        let hotkey = RegisterHotKey(std::ptr::null_mut(), 1, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, VK_F10 as u32) != 0;
        if !hotkey {
            markii_core::log::warn("overlay de FPS: Ctrl+Shift+F10 já é usado por outro programa");
        }
        let (mut hidden, mut shown) = (false, false);
        let mut raised = Instant::now();
        let mut last = (Vec::new(), 0isize, Opts::default());
        while self.gen.load(Ordering::SeqCst) == gen {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_HOTKEY {
                    hidden = !hidden;
                } else {
                    DispatchMessageW(&msg);
                }
            }
            let (opts, t) = self.data.lock().unwrap().clone();
            let game = if hidden { None } else { game() };
            match (game, t) {
                (Some((front, fps)), Some(t)) => {
                    let rows = rows(&t, fps, opts.full);
                    let now = (rows, front as isize, opts);
                    if now != last || !shown {
                        let monitor = screen(front);
                        let h = (monitor.bottom - monitor.top) as f32;
                        let img = draw(&font, &now.0, text_px(&now.2.size, h));
                        let (x, y) = corner(&now.2.pos, &monitor, &img);
                        put(hwnd, &img, x, y);
                        last = now;
                    }
                    if !shown {
                        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                        shown = true;
                    }
                    // games that come to the front as topmost would cover it
                    if raised.elapsed() > Duration::from_secs(1) {
                        raised = Instant::now();
                        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    }
                }
                _ if shown => {
                    ShowWindow(hwnd, SW_HIDE);
                    shown = false;
                }
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if hotkey {
            UnregisterHotKey(std::ptr::null_mut(), 1);
        }
        DestroyWindow(hwnd);
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// The window in front, when it is something to measure: a program presenting frames, or one
/// that fills the screen (FPS unknown, for example without administrator).
unsafe fn game() -> Option<(HWND, Option<lhm::Fps>)> {
    let front = GetForegroundWindow();
    if front.is_null() || IsIconic(front) != 0 {
        return None;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(front, &mut pid);
    if pid == std::process::id() {
        return None;
    }
    let mut buf = [0u16; 64];
    let n = GetClassNameW(front, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
    let class = String::from_utf16_lossy(&buf[..n]);
    // desktop, taskbar, Start, Alt+Tab
    if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Windows.UI.Core.CoreWindow" | "XamlExplorerHostIslandWindow") {
        return None;
    }
    let fps = lhm::global().latest().and_then(|s| s.fps).and_then(|f| f.into_iter().find(|f| f.pid == pid));
    let (mut w, m): (RECT, RECT) = (std::mem::zeroed(), screen(front));
    GetWindowRect(front, &mut w);
    let fills = w.left <= m.left && w.top <= m.top && w.right >= m.right && w.bottom >= m.bottom;
    (fps.is_some() || fills).then_some((front, fps))
}

unsafe fn screen(h: HWND) -> RECT {
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
    mi.rcMonitor
}

// ---------------------------------------------------------------- what it shows

type Color = (u8, u8, u8);
const LABEL: Color = (255, 150, 60);
const VALUE: Color = (240, 240, 240);
const FRAME: Color = (110, 230, 140);

#[derive(Clone, PartialEq, Debug)]
struct Row {
    label: String,
    color: Color,
    cells: Vec<String>,
}

fn rows(t: &Telemetry, fps: Option<lhm::Fps>, full: bool) -> Vec<Row> {
    let row = |label: &str, color, cells: Vec<Option<String>>| Row { label: label.into(), color, cells: cells.into_iter().map(Option::unwrap_or_default).collect() };
    let gb = |b: u64| format!("{:.1} GB", b as f64 / 1073741824.0);
    let mut out = Vec::new();
    if full {
        let g = &t.gpu;
        out.push(row("GPU", LABEL, vec![
            g.temp.map(|v| format!("{v} °C")),
            g.load.map(|v| format!("{v} %")),
            g.clock.map(|v| format!("{v} MHz")),
            g.power_w.map(|v| format!("{v:.0} W")),
        ]));
        if let Some(v) = g.vram_used.filter(|_| !g.integrated) {
            out.push(row("VRAM", LABEL, vec![Some(gb(v))]));
        }
        out.push(row("CPU", LABEL, vec![
            t.cpu.package_temp.map(|v| format!("{v:.0} °C")),
            Some(format!("{:.0} %", t.cpu.load)),
            (t.cpu.mhz_avg > 0).then(|| format!("{} MHz", t.cpu.mhz_avg)),
            t.cpu.power.map(|v| format!("{v:.0} W")),
        ]));
        out.push(row("RAM", LABEL, vec![Some(gb(t.mem.used))]));
    }
    match fps {
        Some(f) => {
            out.push(row("FPS", FRAME, vec![Some(format!("{:.0}", f.fps)), full.then(|| format!("{:.1} ms", f.ms))]));
            if full {
                out.push(row("1% low", FRAME, vec![Some(format!("{:.0}", f.low))]));
            }
        }
        None => out.push(row("FPS", FRAME, vec![Some("—".into())])),
    }
    out
}

// ---------------------------------------------------------------- drawing

/// Premultiplied BGRA, the format layered windows take.
struct Image {
    w: i32,
    h: i32,
    px: Vec<u8>,
}

/// Text height for a screen this tall, so it looks the same at 1080p and 4K.
fn text_px(size: &str, screen_h: f32) -> f32 {
    let k = match size {
        "pequeno" => 0.015,
        "grande" => 0.027,
        _ => 0.020,
    };
    (screen_h * k).clamp(12.0, 72.0)
}

fn corner(pos: &str, m: &RECT, img: &Image) -> (i32, i32) {
    let gap = (m.bottom - m.top) / 100;
    let x = if pos.ends_with("dir") { m.right - img.w - gap } else { m.left + gap };
    let y = if pos.starts_with("inf") { m.bottom - img.h - gap } else { m.top + gap };
    (x, y)
}

fn width(font: &FontVec, px: f32, s: &str) -> f32 {
    let f = font.as_scaled(PxScale::from(px));
    s.chars().map(|c| f.h_advance(f.glyph_id(c))).sum()
}

fn draw(font: &FontVec, rows: &[Row], px: f32) -> Image {
    let (pad, gap, line) = (px * 0.5, px * 0.8, px * 1.25);
    let label_w = rows.iter().map(|r| width(font, px, &r.label)).fold(0.0, f32::max);
    // Columns as wide as a usual value, so the panel doesn't jump when a number gains a digit.
    let wide = ["100 °C", "100 %", "0000 MHz", "000 W"];
    let n = rows.iter().map(|r| r.cells.len()).max().unwrap_or(0);
    let cols: Vec<f32> = (0..n)
        .map(|i| {
            let min = if n > 2 { wide.get(i).map_or(0.0, |s| width(font, px, s)) } else { width(font, px, "0000") };
            rows.iter().filter_map(|r| r.cells.get(i)).map(|s| width(font, px, s)).fold(min, f32::max)
        })
        .collect();
    let w = (pad * 2.0 + label_w + cols.iter().map(|c| c + gap).sum::<f32>()).ceil() as i32;
    let h = (pad * 2.0 + line * rows.len() as f32).ceil() as i32;
    let mut img = Image { w, h, px: [0u8, 0, 0, 120].repeat((w * h) as usize) };
    for (i, r) in rows.iter().enumerate() {
        let y = pad + line * i as f32;
        text(&mut img, font, px, pad, y, &r.label, r.color);
        let mut x = pad + label_w;
        for (cell, cw) in r.cells.iter().zip(&cols) {
            x += gap + cw;
            text(&mut img, font, px, x - width(font, px, cell), y, cell, VALUE);
        }
    }
    img
}

fn text(img: &mut Image, font: &FontVec, px: f32, mut x: f32, y: f32, s: &str, col: Color) {
    let f = font.as_scaled(PxScale::from(px));
    let base = y + f.ascent();
    for c in s.chars() {
        let id = f.glyph_id(c);
        if let Some(o) = font.outline_glyph(id.with_scale_and_position(PxScale::from(px), ab_glyph::point(x, base))) {
            let b = o.px_bounds();
            o.draw(|gx, gy, a| {
                let (ix, iy) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if ix < 0 || iy < 0 || ix >= img.w || iy >= img.h {
                    return;
                }
                let (a, p) = (a.clamp(0.0, 1.0), ((iy * img.w + ix) * 4) as usize);
                for (k, v) in [col.2, col.1, col.0, 255].into_iter().enumerate() {
                    img.px[p + k] = (v as f32 * a + img.px[p + k] as f32 * (1.0 - a)).round() as u8;
                }
            });
        }
        x += f.h_advance(id);
    }
}

/// Hands the image to Windows and moves the window to (x, y).
unsafe fn put(hwnd: HWND, img: &Image, x: i32, y: i32) {
    let dc = CreateCompatibleDC(std::ptr::null_mut());
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = img.w;
    bi.bmiHeader.biHeight = -img.h; // top row first
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    let mut bits = std::ptr::null_mut();
    let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
    if !bmp.is_null() {
        std::ptr::copy_nonoverlapping(img.px.as_ptr(), bits as *mut u8, img.px.len());
        let old = SelectObject(dc, bmp);
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        UpdateLayeredWindow(hwnd, std::ptr::null_mut(), &POINT { x, y }, &SIZE { cx: img.w, cy: img.h }, dc, &POINT { x: 0, y: 0 }, 0, &blend, ULW_ALPHA);
        SelectObject(dc, old);
        DeleteObject(bmp);
    }
    DeleteDC(dc);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_stay_inside_the_screen() {
        let m = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };
        let img = Image { w: 200, h: 100, px: vec![] };
        assert_eq!(corner("sup-esq", &m, &img), (1930, 10));
        assert_eq!(corner("inf-dir", &m, &img), (3630, 970));
    }

    #[test]
    fn fps_only_is_one_row_and_unknown_fps_is_a_dash() {
        let t = Telemetry::default();
        let f = lhm::Fps { pid: 1, fps: 143.6, low: 98.0, ms: 6.96 };
        let r = rows(&t, Some(f), false);
        assert_eq!((r.len(), r[0].cells[0].as_str()), (1, "144"));
        assert_eq!(rows(&t, None, true).last().unwrap().cells, ["—"]);
    }
}
