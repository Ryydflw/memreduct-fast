// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;

pub const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}
pub const COLOURS: [(&str, u32); 4] = [
    ("TrayColorText", 0xffffff),
    ("TrayColorBg", rgb(0, 128, 64)),
    ("TrayColorWarning", rgb(255, 128, 64)),
    ("TrayColorDanger", rgb(236, 28, 36)),
];

pub unsafe fn fill(dc: HDC, r: RECT, c: u32) {
    let brush = CreateSolidBrush(c);
    FillRect(dc, &r, brush);
    DeleteObject(brush);
}
pub unsafe fn text(dc: HDC, mut r: RECT, s: &str, c: u32, align: u32) {
    SetTextColor(dc, c);
    SetBkMode(dc, TRANSPARENT as i32);
    DrawTextW(
        dc,
        wide(s).as_ptr(),
        -1,
        &mut r,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align,
    );
}
fn area(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

impl App {
    pub fn colour(&self, dc: HDC) -> isize {
        if self.dark.get() {
            unsafe {
                SetTextColor(dc, 0xf8f8f8);
                SetBkColor(dc, 0x202020);
                SetDCBrushColor(dc, 0x202020);
                GetStockObject(DC_BRUSH)
            }
        } else {
            0
        }
    }
    pub fn theme(&self, w: HWND) {
        unsafe {
            let dark = self.dark.get() as i32;
            let attr = &dark as *const i32 as _;
            if DwmSetWindowAttribute(w, 20, attr, 4) < 0 {
                DwmSetWindowAttribute(w, 19, attr, 4);
            }
            let style = wide(if dark != 0 {
                "DarkMode_Explorer"
            } else {
                "Explorer"
            });
            let mut ctrl = GetWindow(w, GW_CHILD);
            while ctrl != 0 {
                SetWindowTheme(ctrl, style.as_ptr(), null());
                ctrl = GetWindow(ctrl, GW_HWNDNEXT);
            }
            RedrawWindow(
                w,
                null(),
                0,
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME,
            );
        }
    }
    pub fn tooltips(&self) {
        unsafe {
            let old = self.tools.take();
            if old != 0 {
                DestroyWindow(old);
            }
            let tt = CreateWindowExW(
                WS_EX_TOPMOST,
                TOOLTIPS_CLASSW,
                null(),
                WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
                0,
                0,
                0,
                0,
                self.w(),
                0,
                GetModuleHandleW(null()),
                null(),
            );
            if tt == 0 {
                return;
            }
            self.tools.set(tt);
            SendMessageW(tt, TTM_SETMAXTIPWIDTH, 0, 380);
            for (id, key) in [
                (103, if self.admin { CLEAN_HINT } else { UAC_HINT }),
                (302, PEAK_HINT),
                (191, STATUS_INFO),
            ] {
                let mut label = wide(&self.t(key));
                let info = TTTOOLINFOW {
                    cbSize: size_of::<TTTOOLINFOW>() as u32,
                    uFlags: TTF_IDISHWND | TTF_SUBCLASS,
                    hwnd: self.w(),
                    uId: GetDlgItem(self.w(), id) as usize,
                    lpszText: label.as_mut_ptr(),
                    ..zeroed()
                };
                SendMessageW(tt, TTM_ADDTOOLW, 0, &info as *const _ as isize);
            }
        }
    }
    pub fn color(&self, n: usize) -> u32 {
        self.p.num(COLOURS[n].0, COLOURS[n].1) & 0xffffff
    }
    pub fn alert(&self, n: u32) -> Option<u32> {
        if n >= self.p.num("TrayLevelDanger", 90).clamp(1, 99) {
            Some(self.color(3))
        } else if n >= self.p.num("TrayLevelWarning", 70).clamp(1, 99) {
            Some(self.color(2))
        } else {
            None
        }
    }
    pub fn rows(&self, i: usize) -> [(String, String); 3] {
        let r = self.snapshot.get()[i];
        let pct = r
            .percent()
            .map(|p| self.l.decimal(format!("{p:.1}%")))
            .unwrap_or_else(|| self.t(UNAVAILABLE));
        let (k2, k3, n) = if i == 2 {
            (CACHE_NOW, CACHE_PEAK, r.used)
        } else {
            (ITEM_2, ITEM_3, r.free())
        };
        let amount = |n| {
            if r.total == 0 {
                "—".into()
            } else {
                self.l.bytes(n)
            }
        };
        [
            (self.t(ITEM_1), pct),
            (self.t(k2), amount(n)),
            (self.t(k3), amount(r.total)),
        ]
    }
    pub fn summary(&self, i: usize) -> String {
        let mut s = self.t(GROUP_1 + i);
        for (name, v) in self.rows(i) {
            s.push_str(&format!("\r\n{name}  {v}"));
        }
        s
    }
    pub fn redraw(&self, i: usize, force: bool) {
        unsafe {
            let ctrl = GetDlgItem(self.w(), 300 + i as i32);
            let s = wide(&self.summary(i));
            let mut old = [0u16; 512];
            GetWindowTextW(ctrl, old.as_mut_ptr(), 512);
            if !old.starts_with(&s) {
                SetWindowTextW(ctrl, s.as_ptr());
                InvalidateRect(ctrl, null(), 0);
            } else if force {
                InvalidateRect(ctrl, null(), 0);
            }
        }
    }
    pub unsafe fn draw_group(&self, d: &DRAWITEMSTRUCT, i: usize) {
        let r = d.rcItem;
        let (width, h) = (r.right, r.bottom);
        let dc = CreateCompatibleDC(d.hDC);
        let bmp = CreateCompatibleBitmap(d.hDC, width, h);
        let prev = SelectObject(dc, bmp);
        let font = SendMessageW(d.hwndItem, WM_GETFONT, 0, 0);
        let old_font = SelectObject(dc, font);
        let (panel, fg, muted, track, neutral) = if self.dark.get() {
            (
                rgb(42, 42, 42),
                0xf8f8f8,
                0xd2d2d2,
                0x484848,
                rgb(61, 204, 156),
            )
        } else {
            (
                0xffffff,
                rgb(27, 35, 44),
                rgb(67, 76, 87),
                rgb(228, 232, 235),
                rgb(0, 125, 84),
            )
        };
        let reading = self.snapshot.get()[i];
        let color = self.alert(reading.level()).unwrap_or(neutral);
        let pad = width / 35;
        let fh = h / 4;
        fill(dc, r, panel);
        let heading = area(pad, 0, width - pad, fh);
        let mut lf: LOGFONTW = zeroed();
        GetObjectW(font, size_of::<LOGFONTW>() as i32, ptr(&mut lf));
        lf.lfWeight = 600;
        let bold = CreateFontIndirectW(&lf);
        SelectObject(dc, bold);
        text(dc, heading, &self.t(GROUP_1 + i), fg, DT_LEFT);
        SelectObject(dc, font);
        DeleteObject(bold);
        let folded = self.fold.get() & (1 << i) != 0;
        let right = if folded {
            self.rows(i)[0].1.clone()
        } else {
            "−".into()
        };
        text(dc, heading, &right, muted, DT_RIGHT);
        if !folded {
            for (j, (k, v)) in self.rows(i).iter().enumerate() {
                let y = fh + (j as i32) * (h - fh - pad / 2) / 3;
                let row = area(pad, y, width - pad, y + (h - fh - pad / 2) / 3);
                text(
                    dc,
                    area(pad, y, width * 62 / 100, row.bottom),
                    k,
                    muted,
                    DT_LEFT,
                );
                text(
                    dc,
                    area(width * 63 / 100, y, width - pad, row.bottom),
                    v,
                    fg,
                    DT_RIGHT,
                );
                if j == 0 && reading.total != 0 {
                    let x = width * 49 / 100;
                    let w = width * 26 / 100;
                    let cy = (y + row.bottom) / 2;
                    let dy = (h / 36).max(2);
                    fill(dc, area(x, cy - dy, x + w, cy + dy), track);
                    let n =
                        (w as f64 * reading.percent().unwrap_or_default() / 100.).round() as i32;
                    if n > 0 {
                        fill(dc, area(x, cy - dy, x + n, cy + dy), color);
                    }
                }
            }
        } else {
            text(dc, area(pad, fh, width - pad, h), "+", muted, DT_CENTER);
        }
        if d.itemState & ODS_FOCUS != 0
            && SendMessageW(d.hwndItem, WM_QUERYUISTATE, 0, 0) & UISF_HIDEFOCUS as isize == 0
        {
            DrawFocusRect(dc, &r);
        }
        BitBlt(d.hDC, 0, 0, width, h, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old_font);
        SelectObject(dc, prev);
        DeleteObject(bmp);
        DeleteDC(dc);
    }
}
