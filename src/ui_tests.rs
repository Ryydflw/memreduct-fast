// SPDX-License-Identifier: GPL-3.0-only
// Isolated Win32 smoke test. No Explorer session, registry writes, elevation,
// global hotkey registration, network requests, or system cleanup calls.
use super::*;
use std::{fs, thread, time::Duration};
use windows_sys::Win32::System::StationsAndDesktops::*;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

fn control(w: HWND, id: i32) -> String {
    unsafe {
        let mut buf = [0; 512];
        let n = GetDlgItemTextW(w, id, buf.as_mut_ptr(), 512);
        String::from_utf16_lossy(&buf[..n as usize])
    }
}
fn wait_event(a: &App) {
    let start = Instant::now();
    while a.active.get() {
        unsafe {
            let mut msg = zeroed();
            while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        assert!(start.elapsed().as_secs() < 5);
        thread::sleep(Duration::from_millis(2));
    }
}

unsafe extern "system" fn mock_owner(w: HWND, m: u32, wp: usize, _: isize) -> isize {
    if m == system::TAKE {
        // Only the peer's token is mocked. Use the real visibility gate.
        if system::accept(false, shown(wp as HWND), true, true, false) {
            DestroyWindow(w);
        }
        return 1;
    }
    0
}
fn dismiss(w: HWND, button: i32) -> thread::JoinHandle<bool> {
    thread::spawn(move || unsafe {
        for _ in 0..200 {
            let modal = GetLastActivePopup(w);
            if modal != 0 && modal != w && shown(modal) {
                PostMessageW(modal, TDM_CLICK_BUTTON as u32, button as usize, 0);
                thread::sleep(Duration::from_millis(100));
                if IsWindow(modal) != 0 {
                    PostMessageW(modal, WM_CLOSE, 0, 0);
                }
                return true;
            }
            thread::sleep(Duration::from_millis(10));
        }
        false
    })
}

#[test]
#[ignore = "Requires an interactive Windows session with private desktop support"]
fn private_desktop() {
    unsafe {
        let old = GetThreadDesktop(GetCurrentThreadId());
        let key = format!("MemReductFastTest-{}", std::process::id());
        let desktop = CreateDesktopW(wide(&key).as_ptr(), null(), null(), 0, 0x02000000, null());
        assert_ne!(desktop, 0);
        assert_ne!(SetThreadDesktop(desktop), 0);
        let dir = std::env::temp_dir().join(format!("{key}-{}", now()));
        fs::create_dir(&dir).unwrap();
        let p = Profile::open(&dir, true);
        let l = Languages::new(&dir, "Russian");
        assert!(
            p.set(AUTO, false)
                && p.set("IsStartMinimized", true)
                && p.set("BalloonCleanResults", false)
        );
        STATE.with(|s| {
            assert!(s
                .set(App::new(std::env::current_exe().unwrap(), p, l, false))
                .is_ok())
        });
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES | ICC_STANDARD_CLASSES,
        });
        let w = dialog(100, 0, Some(main_proc));
        assert_ne!(w, 0);
        ShowWindow(w, SW_SHOWNORMAL);
        with_app(|a| {
            a.ready.set(true);
            a.tray.retry.set(Some(Instant::now()));
            a.sample(true);
            a.remember();
            let orig = rect(w);
            for e in [ERROR_CANCELLED, ERROR_ACCESS_DENIED] {
                a.busy.set(true);
                a.elevation_result(Err(e));
                assert!(shown(w) && !a.busy.get());
                assert_eq!((rect(w).left, rect(w).top), (orig.left, orig.top));
                assert_eq!(
                    control(w, 191),
                    a.t(if e == ERROR_CANCELLED {
                        ELEVATE_CANCELLED
                    } else {
                        ELEVATE_FAILED
                    })
                );
            }
            let before = dialog(100, 0, Some(mock_owner));
            ShowWindow(before, SW_SHOW);
            ShowWindow(w, SW_HIDE);
            assert!(!system::take_over(before, w));
            assert!(shown(before));
            if system::show_on_start(true, true, false, a.p.flag("IsStartMinimized", false), true) {
                ShowWindow(w, SW_RESTORE);
            }
            assert!(system::take_over(before, w));
            assert!(shown(w));
            assert_eq!(a.p.position(), Some((orig.left, orig.top)));
            assert_eq!(control(w, 103), "Очистить память");
            let m = a.tray_items();
            for (id, title) in [
                (167, TRAY_SHOW),
                (168, CLEAN),
                (155, SETTINGS),
                (156, EXIT),
                (205, ADMIN),
            ] {
                let mut b = [0u16; 128];
                let len = GetMenuStringW(m, id, b.as_mut_ptr(), 128, MF_BYCOMMAND);
                assert_eq!(String::from_utf16_lossy(&b[..len as usize]), a.t(title));
            }
            DestroyMenu(m);
            assert_eq!(SendMessageW(a.tools.get(), TTM_GETTOOLCOUNT, 0, 0), 3);
            let t = dismiss(w, IDNO);
            assert!(!a.confirm_areas(7));
            assert!(t.join().unwrap());
            let t = dismiss(w, 102);
            assert_eq!(a.required(VERSION), 102);
            assert!(t.join().unwrap());
            let mut delays = vec![];
            for _ in 0..7 {
                a.busy.set(true);
                let guard = system::singleton(&key).unwrap().0;
                a.start_job(1, LOG_MANUAL, guard, |_, step| {
                    step(1, REGION_WORKINGSET);
                    thread::sleep(Duration::from_millis(1200));
                    memory::Report {
                        ok: 1,
                        errors: vec![],
                        gain: Some(0),
                        ms: 1200,
                    }
                });
                let start = Instant::now();
                a.clean(LOG_HOTKEY, 7);
                SendMessageW(w, WM_COMMAND, 155, 0);
                assert!(shown(a.prefs.get()));
                SendMessageW(a.prefs.get(), WM_CLOSE, 0, 0);
                delays.push(start.elapsed().as_micros());
                assert!(a.active.get());
                wait_event(a);
                assert!(control(w, 191).contains("Без прироста"));
            }
            delays.sort_unstable();
            println!("Settings open + close during 1200 ms mock, microseconds {delays:?}");
            let guard = system::singleton(&key).unwrap().0;
            a.busy.set(true);
            a.start_job(7, LOG_MANUAL, guard, |stop, _| {
                thread::sleep(Duration::from_millis(100));
                assert!(stop.load(Ordering::Acquire));
                memory::Report {
                    ok: 1,
                    errors: vec![],
                    gain: None,
                    ms: 100,
                }
            });
            a.quit();
            wait_event(a);
            assert_eq!(IsWindow(w), 0);
        });
        fs::remove_dir_all(dir).unwrap();
        SetThreadDesktop(old);
        CloseDesktop(desktop);
    }
}
