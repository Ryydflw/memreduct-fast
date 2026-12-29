// Mem Reduct (c) 2011-2025 Henry++. Mem Reduct Fast (c) 2026 Ryydflw.
// Rust port 2026-12-29. SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(not(test), windows_subsystem = "windows")]
use std::{
    cell::{Cell, OnceCell, RefCell},
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::*, WindowsAndMessaging::*},
};
mod memory;
mod profile;
mod system;
mod update;
#[allow(dead_code)]
mod ids {
    include!(concat!(env!("OUT_DIR"), "/strings.rs"));
}
use ids::*;
use profile::{Languages, Profile, AUTO};
use system::Handle;
const APP: &str = "Mem Reduct Fast";
const VERSION: &str = env!("VERSION");
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn ptr<T>(t: &mut T) -> *mut std::ffi::c_void {
    (t as *mut T).cast()
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

mod draw;
mod menu;
mod settings;
mod tray;
#[cfg(test)]
mod ui_tests;
use memory::{Snapshot, AREAS};
use std::sync::mpsc::{channel, Receiver, Sender};
use update::Offer;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
const TICK: usize = 1337;
const EVENT: u32 = WM_APP + 8;
const TRAY: u32 = WM_APP + 9;
const REPO: &str = "https://github.com/Ryydflw/memreduct-fast";
const PROJECTS_URL: &str = "https://github.com/Ryydflw?tab=repositories";
const UPSTREAM_URL: &str = "https://github.com/henrypp/memreduct";

fn label(w: HWND, id: i32, text: &str) {
    unsafe {
        SetDlgItemTextW(w, id, wide(text).as_ptr());
    }
}
fn message(w: HWND, text: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(w, wide(text).as_ptr(), wide(APP).as_ptr(), flags) }
}
fn confirm(w: HWND, text: &str) -> bool {
    message(w, text, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES
}
fn dialog(id: usize, owner: HWND, proc: DLGPROC) -> HWND {
    unsafe { CreateDialogParamW(GetModuleHandleW(null()), id as *const u16, owner, proc, 0) }
}
fn rect(w: HWND) -> RECT {
    unsafe {
        let mut r = zeroed();
        GetWindowRect(w, &mut r);
        r
    }
}
fn shown(w: HWND) -> bool {
    unsafe { IsWindowVisible(w) != 0 && IsIconic(w) == 0 }
}
fn position(w: HWND, (x, y): (i32, i32)) {
    unsafe {
        let r = rect(w);
        let dx = r.right - r.left;
        let dy = r.bottom - r.top;
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..zeroed()
        };
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            let a = info.rcWork;
            SetWindowPos(
                w,
                0,
                x.clamp(a.left, (a.right - dx).max(a.left)),
                y.clamp(a.top, (a.bottom - dy).max(a.top)),
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}
enum Event {
    Progress(usize, usize),
    Done(memory::Report, usize),
    Update(Offer),
}
fn publish(tx: &Sender<Event>, w: HWND, e: Event) {
    if tx.send(e).is_ok() {
        unsafe {
            PostMessageW(w, EVENT, 0, 0);
        }
    }
}
struct App {
    exe: std::path::PathBuf,
    p: Profile,
    l: Languages,
    admin: bool,
    support: u32,
    hwnd: Cell<HWND>,
    prefs: Cell<HWND>,
    page: Cell<HWND>,
    page_idx: Cell<usize>,
    filling: Cell<bool>,
    snapshot: Cell<Snapshot>,
    dark: Cell<bool>,
    fold: Cell<u8>,
    tools: Cell<HWND>,
    tray: tray::Tray,
    taskbar: u32,
    save_error: Cell<bool>,
    exit: Cell<bool>,
    busy: Cell<bool>,
    active: Cell<bool>,
    total: Cell<u32>,
    stop: Arc<AtomicBool>,
    details: RefCell<String>,
    cool: Cell<Option<Instant>>,
    elevating: RefCell<Option<(Handle, Instant)>>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    checked: Cell<bool>,
    checking: Cell<Option<Instant>>,
    manual: Cell<bool>,
    pending: Cell<Option<Offer>>,
    mandatory: Cell<bool>,
    modal: Cell<bool>,
    ready: Cell<bool>,
}
thread_local! {static STATE:OnceCell<App>=const{OnceCell::new()};}
fn with_app<T>(f: impl FnOnce(&App) -> T) -> T {
    STATE.with(|s| f(s.get().unwrap()))
}
impl App {
    fn new(exe: std::path::PathBuf, p: Profile, l: Languages, admin: bool) -> Self {
        let (tx, rx) = channel();
        let dark = Cell::new(p.flag("IsDarkThemeEnabled", system::registry_dark()));
        let taskbar = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
        let support = memory::supported(memory::os());
        Self {
            exe,
            p,
            l,
            admin,
            support,
            hwnd: Cell::new(0),
            prefs: Cell::new(0),
            page: Cell::new(0),
            page_idx: Cell::new(0),
            filling: Cell::new(false),
            snapshot: Cell::default(),
            dark,
            fold: Cell::new(0),
            tools: Cell::new(0),
            tray: tray::Tray::default(),
            taskbar,
            save_error: Cell::new(false),
            exit: Cell::new(false),
            busy: Cell::new(false),
            active: Cell::new(false),
            total: Cell::new(0),
            stop: Arc::new(AtomicBool::new(false)),
            details: RefCell::default(),
            cool: Cell::new(None),
            elevating: RefCell::default(),
            tx,
            rx,
            checked: Cell::new(false),
            checking: Cell::new(None),
            manual: Cell::new(false),
            pending: Cell::new(None),
            mandatory: Cell::new(false),
            modal: Cell::new(false),
            ready: Cell::new(false),
        }
    }
    fn w(&self) -> HWND {
        self.hwnd.get()
    }
    fn t(&self, id: usize) -> String {
        self.l.text(id)
    }
    fn owner(&self) -> HWND {
        if self.prefs.get() != 0 {
            self.prefs.get()
        } else {
            self.w()
        }
    }
    fn warn(&self, id: usize) {
        message(self.owner(), &self.t(id), MB_ICONWARNING);
    }
    fn save(&self, key: &str, v: impl ToString) -> bool {
        let ok = self.p.set(key, v);
        if !ok && !self.save_error.replace(true) {
            self.warn(SAVE_FAILED);
        }
        ok
    }
    fn status(&self, text: &str) {
        label(self.w(), 191, text);
    }
    fn hint(&self) {
        self.details.borrow_mut().clear();
        self.status(&self.t(if self.admin { READY_HINT } else { NEED_ADMIN }));
    }
    fn refresh(&self) {
        self.dark
            .set(self.p.flag("IsDarkThemeEnabled", system::registry_dark()));
        self.main_menu();
        self.theme(self.w());
        self.tooltips();
        let title = if self.admin {
            format!("{APP}  ·  {}", self.t(ELEVATED))
        } else {
            APP.into()
        };
        unsafe {
            SetWindowTextW(self.w(), wide(&title).as_ptr());
            SetWindowPos(
                self.w(),
                if self.p.flag("AlwaysOnTop", false) {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            SendDlgItemMessageW(self.w(), 103, BCM_SETSHIELD, 0, (!self.admin) as isize);
        }
        if !self.busy.get() {
            self.hint();
            label(self.w(), 103, &self.t(CLEAN));
        }
        if self.ready.get() {
            self.sample(true);
        }
    }
    fn hotkey(&self) {
        unsafe {
            UnregisterHotKey(self.w(), TICK as i32);
            if self.p.flag("HotkeyCleanEnable", false) {
                let key = self.p.num("HotkeyClean", 0x270);
                let f = key >> 8;
                let flags = MOD_NOREPEAT | (f & 2) | ((f & 4) >> 2) | ((f & 1) << 2);
                if key & 255 == 0 || RegisterHotKey(self.w(), TICK as i32, flags, key & 255) == 0 {
                    self.warn(HOTKEY_FAILED);
                }
            }
        }
    }
    fn toggle(&self) {
        let w = self.w();
        unsafe {
            if self.prefs.get() != 0 {
                SetForegroundWindow(self.prefs.get());
                return;
            }
            if shown(w) && self.tray.added.get() {
                ShowWindow(w, SW_HIDE);
            } else {
                ShowWindow(w, SW_RESTORE);
                SetForegroundWindow(w);
                self.sample(true);
            }
        }
    }
    fn remember(&self) {
        let r = rect(self.w());
        if unsafe { IsIconic(self.w()) } == 0
            && !self.p.save_position(r.left, r.top)
            && !self.save_error.replace(true)
        {
            self.warn(SAVE_FAILED);
        }
    }
    fn quit(&self) {
        if self.exit.replace(true) {
            return;
        }
        self.stop.store(true, Ordering::Release);
        self.remember();
        unsafe {
            if self.active.get() {
                self.status(&self.t(FINISHING));
            } else {
                DestroyWindow(self.w());
            }
        }
    }
    fn sample(&self, force: bool) {
        if self.active.get() || self.exit.get() {
            return;
        }
        let values = memory::snapshot();
        let last = self.snapshot.replace(values);
        if shown(self.w()) {
            for i in 0..3 {
                if force || last[i] != values[i] {
                    self.redraw(i, force);
                }
            }
        }
        self.tray.refresh(self, force);
    }
    fn tick(&self) {
        self.events();
        if self.exit.get() || !self.ready.get() {
            return;
        }
        let failed = self
            .elevating
            .borrow()
            .as_ref()
            .is_some_and(|(p, start)| system::finished(p) || start.elapsed().as_secs() >= 20);
        if failed {
            self.elevating.borrow_mut().take();
            self.busy.set(false);
            self.status(&self.t(ELEVATE_FAILED));
        }
        self.sample(false);
        if self
            .checking
            .get()
            .is_some_and(|i| i.elapsed().as_secs() > 18)
            && self.manual.replace(false)
        {
            self.mandatory.set(false);
            self.hint();
            self.warn(FORK_UPDATE_FAILED);
        }
        if self.modal.get() || self.prefs.get() != 0 || unsafe { IsWindowEnabled(self.w()) } == 0 {
            return;
        }
        if shown(self.w()) {
            if !self.checked.get() && self.p.flag(AUTO, true) {
                self.check(false);
            }
            if unsafe { GetForegroundWindow() } == self.w() || self.mandatory.get() {
                self.offer();
            }
        }
        if self.admin && !self.busy.get() && !self.mandatory.get() {
            let elapsed = self
                .cool
                .get()
                .map(|s| s.elapsed().as_secs())
                .unwrap_or(u64::MAX);
            if memory::due(
                &self.p,
                self.snapshot.get()[0].percent().map(|x| x as u32),
                now(),
                elapsed,
            ) {
                self.clean(LOG_AUTO, self.p.mask());
            }
        }
    }
    fn elevate(&self) {
        if self.admin || self.busy.replace(true) {
            return;
        }
        self.remember();
        self.status(&self.t(ADMIN_WAIT));
        self.elevation_result(system::elevate(self.w(), &self.exe, self.p.portable));
    }
    fn elevation_result(&self, result: Result<Handle, u32>) {
        match result {
            Ok(handle) => {
                self.elevating.replace(Some((handle, Instant::now())));
            }
            Err(code) => {
                self.busy.set(false);
                self.status(&self.t(if code == ERROR_CANCELLED {
                    ELEVATE_CANCELLED
                } else {
                    ELEVATE_FAILED
                }));
                unsafe {
                    ShowWindow(self.w(), SW_RESTORE);
                    SetForegroundWindow(self.w());
                }
            }
        }
    }
    fn clean(&self, reason: usize, bits: u32) {
        if self.busy.get() || self.exit.get() || self.mandatory.get() || self.modal.get() {
            return;
        }
        if !self.admin {
            if reason != LOG_AUTO {
                self.elevate();
            }
            return;
        }
        let auto = reason == LOG_AUTO;
        if auto {
            self.cool.set(Some(Instant::now()));
        }
        let mask = memory::plan(
            bits,
            self.support,
            auto,
            self.p.flag("IsAllowStandbyListCleanup", false),
        );
        if mask == 0 {
            if !auto {
                self.warn(NO_REGIONS);
            }
            return;
        }
        self.busy.set(true);
        if matches!(reason, LOG_MANUAL | LOG_REGION)
            && self.p.flag("IsShowReductConfirmation", true)
            && !self.confirm_areas(mask)
        {
            self.busy.set(false);
            return;
        }
        if self.exit.get() {
            return;
        }
        let guard = match system::singleton("memreduct-fast-cleanup") {
            Ok((h, false)) => h,
            _ => {
                self.busy.set(false);
                self.status(&self.t(CLEAN_BUSY));
                return;
            }
        };
        self.start_job(mask, reason, guard, move |cancel, step| {
            memory::run(mask, cancel, step)
        });
    }
    fn start_job(
        &self,
        mask: u32,
        reason: usize,
        guard: Handle,
        run: impl FnOnce(&AtomicBool, &mut dyn FnMut(usize, usize)) -> memory::Report + Send + 'static,
    ) {
        let (w, tx, stop) = (self.w(), self.tx.clone(), self.stop.clone());
        self.total.set(mask.count_ones());
        self.active.set(true);
        self.details.borrow_mut().clear();
        self.status(&self.t(CLEANING));
        unsafe {
            EnableWindow(GetDlgItem(w, 103), 0);
        }
        let result = std::thread::Builder::new().spawn(move || {
            let report = run(&stop, &mut |n, id| publish(&tx, w, Event::Progress(n, id)));
            drop(guard);
            publish(&tx, w, Event::Done(report, reason));
        });
        if result.is_err() {
            self.busy.set(false);
            self.active.set(false);
            self.status(&self.t(CLEAN_START_FAILED));
            unsafe {
                EnableWindow(GetDlgItem(w, 103), 1);
            }
        }
    }
    fn events(&self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Progress(n, id) => {
                    if !self.exit.get() {
                        label(
                            self.w(),
                            103,
                            &format!("{}  {}/{}", self.t(CLEANING), n, self.total.get()),
                        );
                        self.status(&self.t(id));
                    }
                }
                Event::Done(r, reason) => {
                    self.cool.set(Some(Instant::now()));
                    let saved = r.record(&self.p, &self.l, reason);
                    self.active.set(false);
                    self.busy.set(false);
                    if self.exit.get() {
                        unsafe {
                            DestroyWindow(self.w());
                        }
                        return;
                    }
                    let result = r.message(&self.l);
                    self.details.replace(result.clone());
                    let brief = if r.errors.is_empty() {
                        result.clone()
                    } else {
                        format!(
                            "{} · {}",
                            self.t(if r.ok == 0 { CLEAN_FAILED } else { PARTIAL }),
                            self.t(STATUS_INFO)
                        )
                    };
                    self.status(&brief);
                    label(self.w(), 103, &self.t(CLEAN));
                    unsafe {
                        EnableWindow(GetDlgItem(self.w(), 103), 1);
                    }
                    if self.p.flag("BalloonCleanResults", true)
                        || (!r.errors.is_empty() && reason != LOG_AUTO)
                    {
                        self.tray.balloon(self, &result, !r.errors.is_empty());
                    }
                    if !saved {
                        self.warn(SAVE_FAILED);
                    }
                    self.sample(true);
                }
                Event::Update(offer) => {
                    let started = self.checking.take();
                    if self.exit.get() {
                        continue;
                    }
                    let manual = self.manual.replace(false);
                    if started.is_some_and(|i| i.elapsed().as_secs() > 18) {
                        self.mandatory.set(false);
                        if manual {
                            self.hint();
                            self.warn(FORK_UPDATE_FAILED);
                        }
                        continue;
                    }
                    if self.mandatory.get() {
                        self.hint();
                    }
                    if manual
                        || (self.p.flag(AUTO, true)
                            && matches!(offer, Offer::Required(_) | Offer::Optional(_)))
                    {
                        self.pending.set(Some(offer));
                        self.mandatory.set(matches!(offer, Offer::Required(_)));
                        if manual
                            || (shown(self.w()) && unsafe { GetForegroundWindow() } == self.w())
                        {
                            self.offer();
                        }
                    }
                }
            }
        }
    }
    fn check(&self, manual: bool) {
        self.checked.set(true);
        if manual {
            self.manual.set(true);
        }
        if self.checking.get().is_some() {
            return;
        }
        self.pending.set(None);
        self.checking.set(Some(Instant::now()));
        let (w, tx) = (self.w(), self.tx.clone());
        if std::thread::Builder::new()
            .spawn(move || publish(&tx, w, Event::Update(update::check())))
            .is_err()
        {
            self.checking.set(None);
            self.mandatory.set(false);
            if manual {
                self.warn(FORK_UPDATE_FAILED);
            }
        }
    }
}

unsafe extern "system" fn main_proc(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    with_app(|a| {
        match msg {
            WM_INITDIALOG => {
                a.hwnd.set(w);
                let icon = LoadIconW(GetModuleHandleW(null()), 100 as *const u16);
                SendMessageW(w, WM_SETICON, ICON_BIG as usize, icon);
                SendMessageW(w, WM_SETICON, ICON_SMALL as usize, icon);
                a.refresh();
                return 1;
            }
            WM_COMMAND => {
                if a.ready.get() && !a.exit.get() {
                    a.command(wp & 65535);
                }
                return 1;
            }
            WM_NOTIFY if lp != 0 => {
                let h = &*(lp as *const NMHDR);
                if h.idFrom == 103 && h.code == BCN_DROPDOWN {
                    a.split();
                    return 1;
                }
            }
            WM_DRAWITEM if lp != 0 && (300..303).contains(&wp) => {
                a.draw_group(&*(lp as *const DRAWITEMSTRUCT), wp - 300);
                return 1;
            }
            WM_CTLCOLORDLG | WM_CTLCOLORSTATIC => return a.colour(wp as HDC),
            WM_TIMER if wp == TICK => a.tick(),
            EVENT => a.events(),
            WM_HOTKEY if wp == TICK => a.clean(LOG_HOTKEY, a.p.mask()),
            TRAY if a.ready.get() && !a.exit.get() => a.tray_click(lp as u32),
            WM_SYSCOMMAND if wp as u32 & 0xfff0 == SC_MINIMIZE && a.tray.added.get() => {
                ShowWindow(w, SW_HIDE);
                return 1;
            }
            WM_SHOWWINDOW if a.ready.get() => {
                // Back off in the tray unless an automatic threshold must be checked.
                let interval = if wp == 0 && !a.p.flag("AutoreductEnable", false) {
                    3000
                } else {
                    1000
                };
                SetTimer(w, TICK, interval, None);
                if wp != 0 {
                    a.sample(true);
                }
            }
            WM_CLOSE => {
                a.quit();
                return 1;
            }
            WM_QUERYENDSESSION => {
                a.remember();
                SetWindowLongPtrW(w, DWLP_MSGRESULT as i32, 1);
                return 1;
            }
            WM_ENDSESSION if wp != 0 => a.quit(),
            WM_DESTROY => {
                a.exit.set(true);
                a.stop.store(true, Ordering::Release);
                KillTimer(w, TICK);
                UnregisterHotKey(w, TICK as i32);
                a.tray.remove(w);
                system::unmark(w);
                PostQuitMessage(0);
            }
            system::TAKE => {
                if system::can_retire(
                    wp as HWND,
                    &a.exe,
                    a.admin,
                    !a.ready.get()
                        || a.exit.get()
                        || a.active.get()
                        || a.prefs.get() != 0
                        || a.mandatory.get()
                        || a.modal.get(),
                ) {
                    a.exit.set(true);
                    // Dismiss the old window only after verifying a visible, elevated replacement.
                    DestroyWindow(w);
                }
                return 1;
            }
            WM_DPICHANGED => {
                a.tray.last.set(None);
            }
            _ if msg == a.taskbar && msg != 0 && a.ready.get() => {
                a.tray.added.set(false);
                a.tray.retry.set(None);
                a.sample(true);
            }
            _ => (),
        }
        0
    })
}

fn cli(p: &Profile, l: &Languages, full: bool) -> u32 {
    if !system::elevated() {
        message(0, &l.text(STATUS_NOPRIVILEGES), MB_ICONWARNING);
        return ERROR_ELEVATION_REQUIRED;
    }
    let Ok((_guard, false)) = system::singleton("memreduct-fast-cleanup") else {
        return ERROR_BUSY;
    };
    let mask = memory::plan(
        if full { 255 } else { 7 },
        memory::supported(memory::os()),
        false,
        false,
    );
    let r = memory::run(mask, &AtomicBool::new(false), |_, _| {});
    r.record(p, l, LOG_COMMAND);
    r.exit()
}
fn run() -> u32 {
    let Ok(exe) = std::env::current_exe() else {
        return ERROR_FILE_NOT_FOUND;
    };
    let dir = exe.parent().unwrap();
    let args: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|a| {
            a.to_string_lossy()
                .trim_start_matches(['-', '/'])
                .to_ascii_lowercase()
        })
        .collect();
    let has = |s: &str| args.iter().any(|a| a == s);
    let p = Profile::open(dir, has("portable"));
    let l = Languages::new(dir, &p.string("Language", "Russian"));
    if has("help") || has("?") {
        message(
            0,
            &format!(
                "-clean  —  {}\r\n-clean:full  —  {}\r\n\r\n-show  —  {}",
                l.text(HELP_CLEAN),
                l.text(HELP_FULL),
                l.text(SHOW_WINDOW)
            ),
            MB_ICONINFORMATION,
        );
        return 0;
    }
    if has("clean") || has("clean:full") {
        return cli(&p, &l, has("clean:full"));
    }
    let admin = system::elevated();
    let guard = system::singleton("memreduct-fast-rust-ui");
    let mut transfer = None;
    let mut old = 0;
    if !matches!(guard, Ok((_, false))) {
        for _ in 0..20 {
            old = system::existing();
            if old != 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if old == 0 {
            message(0, &l.text(WRONG_PROFILE), MB_ICONWARNING);
            return ERROR_ALREADY_EXISTS;
        }
        if admin && guard.is_ok() && system::peer_admin(old, &exe) == Some(false) {
            if let Ok((h, false)) = system::singleton("memreduct-fast-rust-transfer") {
                transfer = Some(h);
            }
        }
        if transfer.is_none() {
            system::activate(old);
            return 0;
        }
    }
    let visible = system::show_on_start(
        admin,
        has("show"),
        has("minimized"),
        p.flag("IsStartMinimized", false),
        old != 0,
    );
    let pos = if old != 0 {
        let r = rect(old);
        Some((r.left, r.top))
    } else {
        p.position()
    };
    STATE.with(|s| assert!(s.set(App::new(exe, p, l, admin)).is_ok()));
    unsafe {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES | ICC_WIN95_CLASSES | ICC_HOTKEY_CLASS,
        });
        let w = dialog(100, 0, Some(main_proc));
        if w == 0 {
            return ERROR_APP_INIT_FAILURE;
        }
        // Native menu height varies by language, scaling and theme.
        // Leave the full bottom margin from the resource template in place.
        let mut cr = zeroed();
        GetClientRect(w, &mut cr);
        let mut desired = RECT {
            left: 0,
            top: 0,
            right: 243,
            bottom: 241,
        };
        MapDialogRect(w, &mut desired);
        if cr.bottom < desired.bottom {
            let window = rect(w);
            SetWindowPos(
                w,
                0,
                0,
                0,
                window.right - window.left,
                window.bottom - window.top + desired.bottom - cr.bottom,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        if let Some(pos) = pos {
            position(w, pos);
        }
        if SetTimer(w, TICK, 1000, None) == 0 {
            DestroyWindow(w);
            return ERROR_APP_INIT_FAILURE;
        }
        if visible {
            with_app(|a| {
                a.snapshot.set(memory::snapshot());
                for i in 0..3 {
                    a.redraw(i, true);
                }
            });
            ShowWindow(w, SW_SHOWNORMAL);
            if !shown(w) {
                ShowWindow(w, SW_RESTORE);
            }
            UpdateWindow(w);
            SetForegroundWindow(w);
        }
        if old != 0
            && (!shown(w)
                || !{
                    // Publish the new window after it is usable; a second simultaneous
                    // elevated launch must not be allowed to retire another elevated UI.
                    system::mark(w);
                    system::take_over(old, w)
                })
        {
            DestroyWindow(w);
            system::activate(old);
            return ERROR_BUSY;
        }
        system::mark(w);
        drop(transfer);
        with_app(|a| {
            a.ready.set(true);
            if !visible && !a.p.flag("AutoreductEnable", false) {
                SetTimer(w, TICK, 3000, None);
            }
            a.sample(true);
            a.hotkey();
            if !a.tray.added.get() {
                ShowWindow(w, SW_RESTORE);
                a.status(&a.t(TRAY_FAILED));
            }
            if visible && a.p.flag(AUTO, true) {
                a.check(false);
            }
        });
        let mut m = zeroed();
        while GetMessageW(&mut m, 0, 0, 0) > 0 {
            let prefs = with_app(|a| a.prefs.get());
            if prefs != 0 && IsDialogMessageW(prefs, &m) != 0 {
                continue;
            }
            if m.message == WM_KEYDOWN && prefs == 0 {
                let cmd = match m.wParam {
                    0x70 => 166,
                    0x71 => 155,
                    0x43 if GetKeyState(VK_CONTROL as i32) < 0
                        && GetKeyState(VK_SHIFT as i32) < 0 =>
                    {
                        451
                    }
                    _ => 0,
                };
                if cmd != 0 {
                    SendMessageW(w, WM_COMMAND, cmd, 0);
                    continue;
                }
            }
            if IsDialogMessageW(w, &m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
    drop(guard);
    0
}
fn main() {
    std::process::exit(run() as i32);
}
