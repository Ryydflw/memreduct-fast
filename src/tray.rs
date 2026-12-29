// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use windows_sys::Win32::UI::Shell::*;

pub fn copy_into(dst: &mut [u16], s: &str) {
    let count = dst.len() - 1;
    for (d, c) in dst.iter_mut().take(count).zip(s.encode_utf16()) {
        *d = c;
    }
    if (0xd800..=0xdbff).contains(&dst[count - 1]) {
        dst[count - 1] = 0;
    }
    dst[count] = 0;
}
pub fn font(p: &Profile, scale: i32) -> LOGFONTW {
    let value = p.string("TrayFont", "Segoe UI;8;700");
    let mut parts = value.split(';');
    let mut lf: LOGFONTW = unsafe { zeroed() };
    copy_into(&mut lf.lfFaceName, parts.next().unwrap_or("Segoe UI"));
    lf.lfHeight = -(parts
        .next()
        .and_then(|n| n.parse::<i32>().ok())
        .unwrap_or(8)
        .clamp(4, 40)
        * scale
        + 36)
        / 72;
    lf.lfWeight = parts.next().and_then(|n| n.parse().ok()).unwrap_or(700);
    lf.lfCharSet = DEFAULT_CHARSET;
    lf.lfQuality = if p.flag("TrayUseAntialiasing", false) {
        ANTIALIASED_QUALITY
    } else {
        NONANTIALIASED_QUALITY
    };
    lf
}
#[derive(Default)]
pub struct Tray {
    pub added: Cell<bool>,
    pub retry: Cell<Option<Instant>>,
    pub last: Cell<Option<u32>>,
    tip: RefCell<String>,
}
fn base(w: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: w,
        uID: TICK as u32,
        ..unsafe { zeroed() }
    }
}
unsafe fn icon(a: &App, level: Option<u32>) -> HICON {
    let size = GetSystemMetrics(SM_CXSMICON).max(16);
    let screen = GetDC(0);
    let dc = CreateCompatibleDC(screen);
    let bmp = CreateCompatibleBitmap(screen, size, size);
    let mask = CreateBitmap(size, size, 1, 1, null());
    ReleaseDC(0, screen);
    let old = SelectObject(dc, bmp);
    let rect = RECT {
        left: 0,
        top: 0,
        right: size,
        bottom: size,
    };
    let (mut fg, mut bg) = (a.color(0), a.color(1));
    if let Some(alert) = level.and_then(|n| a.alert(n)) {
        if a.p.flag("TrayChangeBg", true) {
            bg = alert
        } else {
            fg = alert
        }
    }
    let rounded = a.p.flag("TrayRoundCorners", false);
    let transparent = a.p.flag("TrayUseTransparency", false);
    let border = a.p.flag("TrayShowBorder", false);
    let mut lf = font(&a.p, size * 6);
    if level == Some(100) {
        lf.lfHeight = lf.lfHeight * 3 / 4;
    }
    let font = CreateFontIndirectW(&lf);
    let prev = SelectObject(dc, font);
    let label = level.map(|p| p.to_string()).unwrap_or_else(|| "–".into());
    for is_mask in [false, true] {
        if is_mask {
            SelectObject(dc, mask);
        }
        let outside = if is_mask { 0xffffff } else { 0 };
        let inside = if transparent {
            outside
        } else if is_mask {
            0
        } else {
            bg
        };
        let ink = if is_mask { 0 } else { fg };
        draw::fill(dc, rect, outside);
        let brush = CreateSolidBrush(inside);
        let pen = CreatePen(PS_SOLID, 1, if border { ink } else { inside });
        let prev_brush = SelectObject(dc, brush);
        let prev_pen = SelectObject(dc, pen);
        let radius = if rounded { size / 2 } else { 0 };
        RoundRect(dc, 0, 0, size, size, radius, radius);
        SelectObject(dc, prev_brush);
        SelectObject(dc, prev_pen);
        DeleteObject(brush);
        DeleteObject(pen);
        draw::text(dc, rect, &label, ink, DT_CENTER);
    }
    SelectObject(dc, prev);
    SelectObject(dc, old);
    let info = ICONINFO {
        fIcon: 1,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask,
        hbmColor: bmp,
    };
    let h = CreateIconIndirect(&info);
    DeleteObject(font);
    DeleteObject(bmp);
    DeleteObject(mask);
    DeleteDC(dc);
    h
}
impl Tray {
    pub fn refresh(&self, a: &App, force: bool) {
        if self.retry.get().is_some_and(|t| t.elapsed().as_secs() < 30) {
            return;
        }
        let values = a.snapshot.get();
        let level = values[0].percent().map(|p| p as u32);
        let tooltip = (0..3)
            .map(|i| format!("{}  {}", a.t(GROUP_1 + i), a.rows(i)[0].1))
            .collect::<Vec<_>>()
            .join("\n");
        let redraw = force || !self.added.get() || self.last.get() != level;
        if !redraw && *self.tip.borrow() == tooltip {
            return;
        }
        unsafe {
            let mut d = base(a.w());
            d.uCallbackMessage = TRAY;
            d.uFlags = NIF_MESSAGE | NIF_TIP;
            let mut tip = [0; 128];
            copy_into(&mut tip, &tooltip);
            d.szTip = tip;
            if redraw {
                d.hIcon = icon(a, level);
                d.uFlags |= NIF_ICON;
            }
            let op = if self.added.get() {
                NIM_MODIFY
            } else {
                NIM_ADD
            };
            if Shell_NotifyIconW(op, &d) != 0 {
                self.last.set(level);
                self.tip.replace(tooltip);
                self.added.set(true);
                self.retry.set(None);
            } else {
                self.added.set(false);
                self.retry.set(Some(Instant::now()));
                if !shown(a.w()) {
                    ShowWindow(a.w(), SW_RESTORE);
                }
            }
            if d.hIcon != 0 {
                DestroyIcon(d.hIcon);
            }
        }
    }
    pub fn balloon(&self, a: &App, info: &str, warning: bool) {
        if !self.added.get() {
            return;
        }
        let mut d = base(a.w());
        d.uFlags = NIF_INFO;
        let mut title = [0u16; 64];
        let mut text = [0u16; 256];
        copy_into(&mut title, APP);
        copy_into(&mut text, info);
        d.szInfoTitle = title;
        d.szInfo = text;
        d.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO };
        if !a.p.flag("IsNotificationsSound", true) {
            d.dwInfoFlags |= NIIF_NOSOUND;
        }
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }
    pub fn remove(&self, w: HWND) {
        if self.added.replace(false) {
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &base(w));
            }
        }
    }
}
impl App {
    pub fn tray_click(&self, event: u32) {
        if self.prefs.get() != 0 || self.modal.get() {
            unsafe {
                SetForegroundWindow(self.owner());
            }
            return;
        }
        let action = match event {
            WM_LBUTTONUP => self.p.num("TrayActionDc", 0),
            WM_MBUTTONUP => self.p.num("TrayActionMc", 1),
            WM_RBUTTONUP | WM_CONTEXTMENU => {
                self.tray_menu();
                return;
            }
            _ => return,
        };
        match action {
            1 => self.command(103),
            2 => self.command(452),
            _ => self.toggle(),
        }
    }
}
