// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use windows_sys::Win32::UI::Controls::Dialogs::*;

const PAGES: [usize; 5] = [
    SETTINGS_GENERAL,
    SETTINGS_MEMORY,
    SETTINGS_APPEARANCE,
    SETTINGS_TRAY,
    TITLE_ADVANCED,
];
const FLAGS: &[(usize, &str, bool)] = &[
    (38, "AlwaysOnTop", false),
    (40, "IsStartMinimized", false),
    (41, "IsShowReductConfirmation", true),
    (51, "AutoreductEnable", false),
    (52, "AutoreductIntervalEnable", false),
    (53, "HotkeyCleanEnable", false),
    (54, "TrayUseTransparency", false),
    (55, "TrayShowBorder", false),
    (56, "TrayRoundCorners", false),
    (57, "TrayChangeBg", true),
    (58, "TrayUseAntialiasing", false),
    (71, "BalloonCleanResults", true),
    (84, "IsNotificationsSound", true),
    (87, "IsDarkThemeEnabled", false),
    (105, "IsAllowStandbyListCleanup", false),
    (106, "LogCleanResults", false),
    (201, AUTO, true),
];
const NUMS: [(i32, &str, u32, u32); 4] = [
    (402, "AutoreductValue", 90, 99),
    (403, "AutoreductIntervalValue", 30, 1440),
    (410, "TrayLevelWarning", 70, 99),
    (411, "TrayLevelDanger", 90, 99),
];
fn combo(w: HWND, id: i32, strings: impl Iterator<Item = String>, index: usize) {
    unsafe {
        SendDlgItemMessageW(w, id, CB_RESETCONTENT, 0, 0);
        for s in strings {
            SendDlgItemMessageW(w, id, CB_ADDSTRING, 0, wide(&s).as_ptr() as isize);
        }
        SendDlgItemMessageW(w, id, CB_SETCURSEL, index, 0);
    }
}
fn selection(w: HWND, id: i32) -> usize {
    unsafe { SendDlgItemMessageW(w, id, CB_GETCURSEL, 0, 0) as usize }
}
fn check(w: HWND, id: usize, b: bool) {
    unsafe {
        CheckDlgButton(w, id as i32, b as u32);
    }
}
fn is_checked(w: HWND, id: usize) -> bool {
    unsafe { IsDlgButtonChecked(w, id as i32) == BST_CHECKED }
}
fn exists(w: HWND, id: i32) -> bool {
    unsafe { GetDlgItem(w, id) != 0 }
}
impl App {
    pub fn option(&self, id: usize) -> bool {
        if id == 39 {
            return system::startup(&self.exe);
        }
        if id == 87 {
            return self.dark.get();
        }
        FLAGS
            .iter()
            .find(|r| r.0 == id)
            .is_some_and(|&(_, key, default)| self.p.flag(key, default))
    }
    pub fn change(&self, id: usize, on: bool) {
        if id == 39 {
            if (!on || confirm(self.owner(), &self.t(ENABLE_STARTUP)))
                && !system::set_startup(&self.exe, on)
            {
                self.warn(AUTORUN_FAILED);
            }
        } else if let Some(&(_, key, _)) = FLAGS.iter().find(|r| r.0 == id) {
            if id == 105 && on && !confirm(self.owner(), &self.t(QUESTION_WARNING)) {
                return;
            }
            if !self.save(key, on) {
                return;
            }
            if id == 53 {
                self.hotkey();
            }
            if id == 201 && !on && !self.mandatory.get() {
                self.pending.set(None);
            }
        }
    }
    pub fn toggle_area(&self, bit: u32) {
        if bit & self.support == 0 {
            return;
        }
        if self.p.mask() & bit == 0
            && bit & memory::HEAVY != 0
            && !confirm(self.owner(), &self.t(QUESTION_WARNING))
        {
            return;
        }
        self.save("ReductMask2", self.p.mask() ^ bit);
    }
    pub fn language(&self, i: usize) {
        if let Some(name) = self.l.names.get(i) {
            if self.save("Language", name) {
                self.l.select(i);
                self.refresh();
                if self.prefs.get() != 0 {
                    self.fill();
                }
            }
        }
    }
    pub fn open_settings(&self) {
        if self.prefs.get() != 0 {
            unsafe {
                SetForegroundWindow(self.prefs.get());
            }
            return;
        }
        let s = dialog(101, self.w(), Some(prefs_proc));
        if s != 0 {
            unsafe {
                EnableWindow(self.w(), 0);
                ShowWindow(s, SW_SHOW);
                SetForegroundWindow(s);
            }
        }
    }
    fn load_page(&self, i: usize) {
        if i >= PAGES.len() {
            return;
        }
        let owner = self.prefs.get();
        self.filling.set(true);
        unsafe {
            let old = self.page.take();
            if old != 0 {
                DestroyWindow(old);
            }
            let p = dialog(102 + i, owner, Some(page_proc));
            if p == 0 {
                self.filling.set(false);
                return;
            }
            self.page_idx.set(i);
            self.page.set(p);
            let mut r = RECT {
                left: 10,
                top: 31,
                right: 342,
                bottom: 215,
            };
            MapDialogRect(owner, &mut r);
            SetWindowPos(
                p,
                0,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            self.fill();
            ShowWindow(p, SW_SHOW);
        }
    }
    fn fill(&self) {
        self.filling.set(true);
        let w = self.prefs.get();
        let p = self.page.get();
        unsafe {
            SetWindowTextW(w, wide(&format!("{} · {APP}", self.t(SETTINGS))).as_ptr());
        }
        for id in [224, 82, 28] {
            label(w, id, &self.t(id as usize));
        }
        combo(
            w,
            400,
            PAGES.iter().map(|&n| self.t(n)),
            self.page_idx.get(),
        );
        for id in 3..=230 {
            if exists(p, id) {
                label(p, id, &self.t(id as usize));
            }
        }
        for id in FLAGS.iter().map(|r| r.0).chain([39]) {
            if exists(p, id as i32) {
                check(p, id, self.option(id));
            }
        }
        match self.page_idx.get() {
            0 => {
                combo(
                    p,
                    401,
                    (0..self.l.names.len()).map(|i| self.l.label(i).into()),
                    self.l.index.get(),
                );
                label(
                    p,
                    218,
                    &self.t(if self.admin { ELEVATED } else { UAC_HINT }),
                );
            }
            1 => unsafe {
                for (b, id) in AREAS {
                    check(p, id, self.p.mask() & b != 0);
                    if self.support & b == 0 {
                        EnableWindow(GetDlgItem(p, id as i32), 0);
                    }
                }
                SendDlgItemMessageW(
                    p,
                    404,
                    HKM_SETHOTKEY,
                    self.p.num("HotkeyClean", 0x270) as usize,
                    0,
                );
            },
            2 => {
                let value = self.p.string("TrayFont", "Segoe UI;8;700");
                label(p, 405, &value.replace(';', "  "));
                for n in 0..4 {
                    label(p, 406 + n, &self.t(COLOR_TEXT_HINT + n as usize));
                }
            }
            3 => {
                for (id, k, d) in [(412, "TrayActionDc", 0), (413, "TrayActionMc", 1)] {
                    combo(
                        p,
                        id,
                        (68..=70).map(|n| self.t(n)),
                        self.p.num(k, d).min(2) as usize,
                    );
                }
            }
            4 => {
                if self.admin {
                    label(p, 222, "");
                }
            }
            _ => (),
        }
        for (id, key, default, max) in NUMS {
            if exists(p, id) {
                unsafe {
                    SendDlgItemMessageW(p, id, EM_SETLIMITTEXT, if max == 99 { 2 } else { 4 }, 0);
                }
                label(p, id, &self.p.num(key, default).clamp(1, max).to_string());
            }
        }
        self.theme(w);
        self.theme(p);
        self.filling.set(false);
    }
    fn save_inputs(&self) {
        let p = self.page.get();
        if p == 0 || self.filling.replace(true) {
            return;
        }
        for (id, key, default, max) in NUMS {
            if exists(p, id) {
                let mut ok = 0;
                let raw = unsafe { GetDlgItemInt(p, id, &mut ok, 0) };
                let old = self.p.num(key, default).clamp(1, max);
                let v = if ok == 0 { old } else { raw.clamp(1, max) };
                if old != v {
                    self.save(key, v);
                }
                if ok == 0 || raw != v {
                    label(p, id, &v.to_string());
                }
            }
        }
        if exists(p, 404) {
            let hk = unsafe { SendDlgItemMessageW(p, 404, HKM_GETHOTKEY, 0, 0) } as u32;
            if hk != self.p.num("HotkeyClean", 0x270) {
                self.save("HotkeyClean", hk);
                self.hotkey();
            }
        }
        self.filling.set(false);
    }
    fn choose_font(&self) {
        unsafe {
            let w = self.prefs.get();
            let dc = GetDC(w);
            let dpi = GetDeviceCaps(dc, LOGPIXELSY as i32).max(1);
            ReleaseDC(w, dc);
            let mut lf = tray::font(&self.p, dpi);
            let mut cfg = CHOOSEFONTW {
                lStructSize: size_of::<CHOOSEFONTW>() as u32,
                hwndOwner: w,
                lpLogFont: &mut lf,
                Flags: CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT | CF_LIMITSIZE | CF_FORCEFONTEXIST,
                nSizeMin: 4,
                nSizeMax: 40,
                ..zeroed()
            };
            if ChooseFontW(&mut cfg) != 0 {
                let name =
                    String::from_utf16_lossy(lf.lfFaceName.split(|&v| v == 0).next().unwrap());
                self.save(
                    "TrayFont",
                    format!("{};{};{}", name, cfg.iPointSize / 10, lf.lfWeight),
                );
                self.fill();
                self.sample(true);
            }
        }
    }
    fn choose_color(&self, index: usize) {
        unsafe {
            let mut custom = [0xffffff; 16];
            let mut cfg = CHOOSECOLORW {
                lStructSize: size_of::<CHOOSECOLORW>() as u32,
                hwndOwner: self.prefs.get(),
                lpCustColors: custom.as_mut_ptr(),
                rgbResult: self.color(index),
                Flags: CC_RGBINIT | CC_FULLOPEN,
                ..zeroed()
            };
            if ChooseColorW(&mut cfg) != 0 {
                self.save(draw::COLOURS[index].0, cfg.rgbResult);
                self.sample(true);
                InvalidateRect(self.page.get(), null(), 1);
            }
        }
    }
}
unsafe extern "system" fn prefs_proc(w: HWND, msg: u32, wp: usize, _: isize) -> isize {
    with_app(|a| {
        if matches!(msg, WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT) {
            return a.colour(wp as HDC);
        }
        if msg == WM_INITDIALOG {
            a.prefs.set(w);
            a.load_page(a.page_idx.get());
            return 1;
        }
        if msg == WM_CLOSE || (msg == WM_COMMAND && matches!(wp & 65535, 1 | 2 | 28)) {
            a.save_inputs();
            a.filling.set(true);
            EnableWindow(a.w(), 1);
            a.prefs.set(0);
            a.page.set(0);
            DestroyWindow(w);
            a.filling.set(false);
            SetForegroundWindow(a.w());
            a.sample(true);
            return 1;
        }
        if msg == WM_COMMAND && !a.filling.get() {
            if wp & 65535 == 400 && (wp >> 16) as u32 == CBN_SELCHANGE {
                let i = selection(w, 400);
                a.save_inputs();
                a.load_page(i);
                return 1;
            }
            if wp & 65535 == 82 && confirm(w, &a.t(QUESTION_RESET)) {
                if a.p.reset() {
                    a.l.select(0);
                    a.refresh();
                    a.hotkey();
                    a.fill();
                } else {
                    a.warn(SAVE_FAILED);
                }
                return 1;
            }
        }
        0
    })
}
unsafe extern "system" fn page_proc(w: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    with_app(|a| {
        if matches!(msg, WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT) {
            return a.colour(wp as HDC);
        }
        if msg == WM_DRAWITEM && (406..410).contains(&wp) && lp != 0 {
            let d = &*(lp as *const DRAWITEMSTRUCT);
            draw::fill(d.hDC, d.rcItem, a.color(wp - 406));
            FrameRect(d.hDC, &d.rcItem, GetSysColorBrush(COLOR_3DSHADOW));
            if d.itemState & ODS_FOCUS != 0 {
                DrawFocusRect(d.hDC, &d.rcItem);
            }
            return 1;
        }
        if msg != WM_COMMAND || a.filling.get() {
            return 0;
        }
        let id = wp & 65535;
        let event = (wp >> 16) as u32;
        match id {
            401 if event == CBN_SELCHANGE => a.language(selection(w, 401)),
            412 | 413 if event == CBN_SELCHANGE => {
                a.save(
                    if id == 412 {
                        "TrayActionDc"
                    } else {
                        "TrayActionMc"
                    },
                    selection(w, id as i32),
                );
            }
            402..=404 | 410 | 411 if event == EN_KILLFOCUS => a.save_inputs(),
            405 if event == 0 => a.choose_font(),
            406..=409 if event == 0 => a.choose_color(id - 406),
            97..=104 if event == 0 => {
                if let Some(&(b, _)) = AREAS.iter().find(|(_, n)| *n == id) {
                    a.toggle_area(b);
                    check(w, id, a.p.mask() & b != 0);
                }
            }
            _ if event == 0 && (id == 39 || FLAGS.iter().any(|r| r.0 == id)) => {
                a.save_inputs();
                a.change(id, is_checked(w, id));
                if id == 87 {
                    a.refresh();
                    a.fill();
                } else {
                    check(w, id, a.option(id));
                    a.main_menu();
                    a.sample(true);
                }
            }
            _ => return 0,
        }
        1
    })
}
