// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn item(m: HMENU, id: usize, s: &str, flags: u32) {
    unsafe {
        AppendMenuW(m, flags, id, wide(s).as_ptr());
    }
}
fn sep(m: HMENU) {
    item(m, 0, "", MF_SEPARATOR)
}
fn sub(m: HMENU, s: &str) -> HMENU {
    let child = unsafe { CreatePopupMenu() };
    item(m, child as usize, s, MF_POPUP);
    child
}
fn checked(b: bool) -> u32 {
    if b {
        MF_CHECKED
    } else {
        0
    }
}
fn disabled(b: bool) -> u32 {
    if b {
        MF_GRAYED
    } else {
        0
    }
}

impl App {
    pub fn main_menu(&self) {
        let w = self.w();
        let bar = unsafe { CreateMenu() };
        let f = sub(bar, &self.t(FILE));
        item(f, 155, &format!("{}…\tF2", self.t(SETTINGS)), 0);
        item(f, 205, &self.t(ADMIN), disabled(self.admin));
        sep(f);
        item(f, 156, &self.t(EXIT), 0);
        let v = sub(bar, &self.t(VIEW));
        for (cmd, id) in [(157, 38), (159, 87), (161, 41)] {
            item(v, cmd, &self.t(id), checked(self.option(id)));
        }
        sep(v);
        let lang = sub(v, &self.t(LANGUAGE));
        for i in 0..self.l.names.len() {
            item(
                lang,
                1000 + i,
                self.l.label(i),
                checked(self.l.index.get() == i),
            );
        }
        let s = sub(bar, &self.t(SETTINGS));
        item(s, 155, &format!("{}…\tF2", self.t(SETTINGS)), 0);
        sep(s);
        for (cmd, id) in [(158, 39), (160, 40)] {
            item(s, cmd, &self.t(id), checked(self.option(id)));
        }
        let h = sub(bar, &self.t(HELP));
        for (cmd, id) in [
            (164, WEBSITE),
            (165, FORK_UPDATE_CHECK),
            (163, FORK_UPDATE_AUTO),
            (450, PROJECTS),
            (453, UPSTREAM),
        ] {
            item(h, cmd, &self.t(id), checked(cmd == 163 && self.option(201)));
        }
        sep(h);
        item(h, 451, &format!("{}\tCtrl+Shift+C", self.t(COPY_MEMORY)), 0);
        item(h, 452, &self.t(TASK_MANAGER), 0);
        sep(h);
        item(h, 166, &format!("{}\tF1", self.t(ABOUT)), 0);
        unsafe {
            let old = GetMenu(w);
            if SetMenu(w, bar) != 0 {
                if old != 0 {
                    DestroyMenu(old);
                }
                DrawMenuBar(w);
            } else {
                DestroyMenu(bar);
            }
        }
    }
    fn popup(&self, m: HMENU, x: i32, y: i32) {
        unsafe {
            SetForegroundWindow(self.w());
            let cmd = TrackPopupMenu(
                m,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                x,
                y,
                0,
                self.w(),
                null(),
            );
            DestroyMenu(m);
            PostMessageW(self.w(), WM_NULL, 0, 0);
            if cmd != 0 {
                self.command(cmd as usize);
            }
        }
    }
    pub fn split(&self) {
        if self.busy.get() {
            return;
        }
        let m = unsafe { CreatePopupMenu() };
        for (i, (bit, title)) in AREAS.iter().enumerate() {
            item(
                m,
                500 + i,
                &self.t(*title),
                disabled(self.support & bit == 0),
            );
        }
        let r = rect(unsafe { GetDlgItem(self.w(), 103) });
        self.popup(m, r.left, r.bottom);
    }
    pub(super) fn tray_items(&self) -> HMENU {
        let m = unsafe { CreatePopupMenu() };
        item(m, 167, &self.t(TRAY_SHOW), 0);
        sep(m);
        item(m, 168, &self.t(CLEAN), disabled(self.busy.get()));
        if !self.admin {
            item(m, 205, &self.t(ADMIN), 0);
        }
        let areas = sub(m, &self.t(TRAY_POPUP_1));
        for (i, (bit, label)) in AREAS.iter().enumerate() {
            item(
                areas,
                520 + i,
                &self.t(*label),
                checked(self.p.mask() & bit != 0) | disabled(self.support & bit == 0),
            );
        }
        for (base, key, name, current, mut choices) in [
            (
                2000,
                "AutoreductEnable",
                TRAY_POPUP_2,
                self.p.limit(),
                vec![30, 40, 50, 60, 70, 75, 80, 85, 90, 95, 99],
            ),
            (
                3000,
                "AutoreductIntervalEnable",
                TRAY_POPUP_3,
                self.p.interval(),
                vec![1, 5, 10, 15, 20, 30, 45, 60, 120, 240, 360, 720, 1440],
            ),
        ] {
            let menu = sub(m, &self.t(name));
            let enabled = self.p.flag(key, false);
            item(menu, base, &self.t(TRAY_DISABLE), checked(!enabled));
            sep(menu);
            choices.push(current);
            choices.sort_unstable();
            choices.dedup();
            for n in choices {
                let unit = if base == 2000 {
                    "%".to_string()
                } else {
                    format!(" {}", self.t(MINUTES))
                };
                item(
                    menu,
                    base + n as usize,
                    &format!("{n}{unit}"),
                    checked(enabled && current == n),
                );
            }
        }
        sep(m);
        for (id, title) in [(155, SETTINGS), (164, WEBSITE), (166, ABOUT), (156, EXIT)] {
            item(m, id, &self.t(title), 0);
        }
        m
    }
    pub fn tray_menu(&self) {
        let m = self.tray_items();
        let mut pos = unsafe { zeroed() };
        unsafe {
            GetCursorPos(&mut pos);
        }
        self.popup(m, pos.x, pos.y);
    }
    pub fn command(&self, cmd: usize) {
        if self.modal.get() || self.exit.get() || (self.elevating.borrow().is_some() && cmd != 156)
        {
            return;
        }
        if self.mandatory.get() && cmd != 156 {
            self.offer();
            return;
        }
        match cmd {
            1 | 103 | 168 => self.clean(LOG_MANUAL, self.p.mask()),
            2 | 167 => self.toggle(),
            155 => self.open_settings(),
            156 => self.quit(),
            157..=161 | 163 => {
                let id = match cmd {
                    157 => 38,
                    158 => 39,
                    159 => 87,
                    160 => 40,
                    161 => 41,
                    _ => 201,
                };
                self.change(id, !self.option(id));
                self.refresh();
            }
            164 | 450 | 453 => {
                let url = match cmd {
                    164 => REPO,
                    450 => PROJECTS_URL,
                    _ => UPSTREAM_URL,
                };
                if !system::open_url(self.w(), url) {
                    self.warn(CHECK_FAILED);
                }
            }
            165 => self.check(true),
            166 => {
                let s=format!("{APP}\r\n{} {VERSION} · Rust · {}\r\n\r\n{}\r\n© 2011–2025 Henry++\r\n© 2026 Ryydflw\r\n\r\n{} GNU GPL v3.",self.t(VERSION_LABEL),if cfg!(target_pointer_width="64"){"x64"}else{"x86"},self.t(UPSTREAM),self.t(GPL_NOTICE));
                message(self.w(), &s, MB_ICONINFORMATION);
            }
            191 => {
                let s = self.details.borrow().clone();
                if !s.is_empty() {
                    message(self.w(), &s, MB_ICONINFORMATION);
                } else {
                    self.open_settings();
                }
            }
            205 => self.elevate(),
            300..=302 => {
                self.fold.set(self.fold.get() ^ (1 << (cmd - 300)));
                self.redraw(cmd - 300, true);
            }
            451 => {
                let s = (0..3)
                    .map(|i| self.summary(i))
                    .collect::<Vec<_>>()
                    .join("\r\n\r\n");
                let ok = system::copy(self.w(), &s);
                self.status(&self.t(if ok {
                    MEMORY_COPIED
                } else {
                    COPY_MEMORY_FAILED
                }));
            }
            452 => {
                if !system::task_manager() {
                    self.warn(TASK_MANAGER_FAILED);
                }
            }
            500..=507 => self.clean(LOG_REGION, AREAS[cmd - 500].0),
            520..=527 => self.toggle_area(AREAS[cmd - 520].0),
            1000..=1099 => self.language(cmd - 1000),
            2000..=2099 | 3000..=4440 => {
                let (n, k, flag) = if cmd < 3000 {
                    (cmd - 2000, "AutoreductValue", "AutoreductEnable")
                } else {
                    (
                        cmd - 3000,
                        "AutoreductIntervalValue",
                        "AutoreductIntervalEnable",
                    )
                };
                if n == 0 || self.save(k, n) {
                    self.save(flag, n != 0);
                }
            }
            _ => (),
        }
    }
    pub fn confirm_areas(&self, mask: u32) -> bool {
        let names = AREAS
            .iter()
            .filter(|(b, _)| b & mask != 0)
            .map(|(_, id)| format!("•  {}", self.t(*id)))
            .collect::<Vec<_>>()
            .join("\r\n");
        let heading = wide(&self.t(QUESTION));
        let title = wide(APP);
        let list = wide(&names);
        let check = wide(&self.t(QUESTION_FLAG_CHK));
        unsafe {
            let config = TASKDIALOGCONFIG {
                cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
                hwndParent: self.w(),
                dwFlags: TDF_POSITION_RELATIVE_TO_WINDOW | TDF_ALLOW_DIALOG_CANCELLATION,
                dwCommonButtons: TDCBF_YES_BUTTON | TDCBF_NO_BUTTON,
                pszWindowTitle: title.as_ptr(),
                pszMainInstruction: heading.as_ptr(),
                pszContent: list.as_ptr(),
                pszVerificationText: check.as_ptr(),
                nDefaultButton: IDNO,
                ..zeroed()
            };
            let mut id = 0;
            let mut never = 0;
            if TaskDialogIndirect(&config, &mut id, null_mut(), &mut never) < 0 {
                return confirm(self.w(), &format!("{}\r\n{names}", self.t(QUESTION)));
            }
            if id == IDYES && never != 0 {
                self.save("IsShowReductConfirmation", false);
                self.main_menu();
            }
            id == IDYES
        }
    }
    pub(super) fn required(&self, version: &str) -> i32 {
        let title = wide(APP);
        let head = wide(&format!("{}  {version}", self.t(MANDATORY)));
        let body = wide(&self.t(UPDATE_REQUIRED));
        let buttons = [OPEN_RELEASE, RETRY, EXIT].map(|id| wide(&self.t(id)));
        let actions: Vec<_> = buttons
            .iter()
            .enumerate()
            .map(|(n, b)| TASKDIALOG_BUTTON {
                nButtonID: 101 + n as i32,
                pszButtonText: b.as_ptr(),
            })
            .collect();
        unsafe {
            let cfg = TASKDIALOGCONFIG {
                cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
                hwndParent: self.w(),
                dwFlags: TDF_POSITION_RELATIVE_TO_WINDOW
                    | TDF_USE_COMMAND_LINKS
                    | TDF_ALLOW_DIALOG_CANCELLATION,
                pszWindowTitle: title.as_ptr(),
                pszMainInstruction: head.as_ptr(),
                pszContent: body.as_ptr(),
                cButtons: 3,
                pButtons: actions.as_ptr(),
                nDefaultButton: 102,
                ..zeroed()
            };
            let mut id = 0;
            if TaskDialogIndirect(&cfg, &mut id, null_mut(), null_mut()) < 0 {
                if confirm(
                    self.w(),
                    &format!("{}\r\n{}", self.t(UPDATE_REQUIRED), self.t(OPEN_RELEASE)),
                ) {
                    101
                } else {
                    103
                }
            } else {
                id
            }
        }
    }
    pub fn offer(&self) {
        if self.modal.get() || self.prefs.get() != 0 || self.busy.get() || self.exit.get() {
            return;
        }
        let Some(offer) = self.pending.take() else {
            return;
        };
        self.modal.set(true);
        match offer {
            Offer::Current => {
                message(self.w(), &self.t(FORK_UPDATE_CURRENT), MB_ICONINFORMATION);
            }
            Offer::Offline => self.warn(FORK_UPDATE_FAILED),
            Offer::Optional(v) => {
                if confirm(
                    self.w(),
                    &format!(
                        "{}\r\n\r\n{}",
                        update::version(v),
                        self.t(FORK_UPDATE_AVAILABLE)
                    ),
                ) && !system::open_url(self.w(), update::LATEST)
                {
                    self.warn(CHECK_FAILED);
                }
            }
            Offer::Required(v) => match self.required(&update::version(v)) {
                101 => {
                    if system::open_url(self.w(), update::LATEST) {
                        self.quit();
                    } else {
                        self.warn(CHECK_FAILED);
                        self.pending.set(Some(offer));
                    }
                }
                102 => {
                    self.status(&self.t(UPDATE_INIT));
                    self.check(true);
                }
                _ => self.quit(),
            },
        }
        self.modal.set(false);
    }
}
