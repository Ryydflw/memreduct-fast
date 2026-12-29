// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use std::path::{Path, PathBuf};
use windows_sys::Win32::{
    Security::*,
    System::{
        DataExchange::*, Memory::*, Registry::*, SystemInformation::GetSystemDirectoryW,
        Threading::*,
    },
    UI::Shell::*,
};

pub struct Handle(pub HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
pub fn singleton(name: &str) -> Result<(Handle, bool), u32> {
    unsafe {
        SetLastError(0);
        let h = CreateMutexW(null(), 0, wide(name).as_ptr());
        let e = GetLastError();
        if h == 0 {
            Err(e)
        } else {
            Ok((Handle(h), e == ERROR_ALREADY_EXISTS))
        }
    }
}

pub fn elevated() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}
pub fn open_url(hwnd: HWND, url: &'static str) -> bool {
    unsafe {
        ShellExecuteW(
            hwnd,
            wide("open").as_ptr(),
            wide(url).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) > 32
    }
}
pub fn task_manager() -> bool {
    unsafe {
        let mut buf = [0u16; 512];
        let n = GetSystemDirectoryW(buf.as_mut_ptr(), 512) as usize;
        if n == 0 || n >= buf.len() {
            return false;
        }
        let path = PathBuf::from(String::from_utf16_lossy(&buf[..n])).join("Taskmgr.exe");
        std::process::Command::new(path).spawn().is_ok()
    }
}
pub fn copy(hwnd: HWND, text: &str) -> bool {
    unsafe {
        let s = wide(text);
        let b = GlobalAlloc(GMEM_MOVEABLE, s.len() * 2);
        if b.is_null() {
            return false;
        }
        let ptr = GlobalLock(b);
        if ptr.is_null() {
            GlobalFree(b);
            return false;
        }
        std::ptr::copy_nonoverlapping(s.as_ptr(), ptr as *mut u16, s.len());
        GlobalUnlock(b);
        let mut ok = false;
        if OpenClipboard(hwnd) != 0 {
            ok = EmptyClipboard() != 0 && SetClipboardData(13, b as isize) != 0;
            CloseClipboard();
        }
        if !ok {
            GlobalFree(b);
        }
        ok
    }
}
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
pub fn registry_dark() -> bool {
    unsafe {
        let mut value = 1u32;
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(),
            wide("AppsUseLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            ptr(&mut value),
            &mut 4,
        ) == 0
            && value == 0
    }
}
fn startup_command(exe: &Path) -> String {
    format!("\"{}\" -minimized", exe.display())
}
pub fn startup(exe: &Path) -> bool {
    unsafe {
        let mut b = [0u16; 1024];
        let mut len = 2048;
        if RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN).as_ptr(),
            wide(APP).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            ptr(&mut b),
            &mut len,
        ) != 0
        {
            return false;
        }
        let s = String::from_utf16_lossy(&b[..len as usize / 2]);
        s.trim_end_matches('\0').to_lowercase() == startup_command(exe).to_lowercase()
    }
}
// This is called only from a user click. Never delete another copy's entry.
pub fn set_startup(exe: &Path, enabled: bool) -> bool {
    unsafe {
        let key = wide(RUN);
        let name = wide(APP);
        if enabled {
            let data = wide(&startup_command(exe));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            ) == 0
        } else {
            startup(exe) && RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) == 0
        }
    }
}

pub const TAKE: u32 = WM_APP + 77;
const MARK: &str = "Ryydflw.MemReductFast.Rust.Main";
pub fn mark(w: HWND) {
    unsafe {
        SetPropW(w, wide(MARK).as_ptr(), 1);
    }
}
pub fn unmark(w: HWND) {
    unsafe {
        RemovePropW(w, wide(MARK).as_ptr());
    }
}
unsafe extern "system" fn find(w: HWND, data: LPARAM) -> i32 {
    if GetPropW(w, wide(MARK).as_ptr()) != 0 {
        *(data as *mut HWND) = w;
        return 0;
    }
    1
}
pub fn existing() -> HWND {
    let mut w = 0;
    unsafe {
        EnumWindows(Some(find), &mut w as *mut HWND as isize);
    }
    w
}
pub fn activate(w: HWND) {
    unsafe {
        ShowWindowAsync(w, SW_RESTORE);
        SetForegroundWindow(w);
    }
}
pub fn show_on_start(
    admin: bool,
    explicit: bool,
    minimized: bool,
    start_hidden: bool,
    previous: bool,
) -> bool {
    explicit || previous || (!minimized && (admin || !start_hidden))
}
pub fn accept(
    current_admin: bool,
    ready: bool,
    same_image: bool,
    peer_admin: bool,
    busy: bool,
) -> bool {
    !current_admin && ready && same_image && peer_admin && !busy
}
fn peer(w: HWND) -> Option<(String, bool)> {
    unsafe {
        let mut pid = 0;
        if w == 0 || GetWindowThreadProcessId(w, &mut pid) == 0 || pid == GetCurrentProcessId() {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == 0 {
            return None;
        }
        let h = Handle(h);
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(h.0, 0, buf.as_mut_ptr(), &mut len) == 0 {
            return None;
        }
        let path = String::from_utf16(&buf[..len as usize]).ok()?;
        let mut token = 0;
        if OpenProcessToken(h.0, TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let token = Handle(token);
        let mut e = TOKEN_ELEVATION { TokenIsElevated: 0 };
        if GetTokenInformation(
            token.0,
            TokenElevation,
            ptr(&mut e),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        ) == 0
        {
            return None;
        }
        Some((path, e.TokenIsElevated != 0))
    }
}
pub fn peer_admin(w: HWND, exe: &Path) -> Option<bool> {
    let (p, admin) = peer(w)?;
    (p.to_lowercase() == exe.to_string_lossy().to_lowercase()).then_some(admin)
}
pub fn can_retire(w: HWND, exe: &Path, admin: bool, busy: bool) -> bool {
    let ready = unsafe {
        IsWindowVisible(w) != 0 && IsIconic(w) == 0 && GetPropW(w, wide(MARK).as_ptr()) != 0
    };
    let peer = peer_admin(w, exe);
    accept(admin, ready, peer.is_some(), peer == Some(true), busy)
}
pub fn take_over(old: HWND, new: HWND) -> bool {
    // Both processes keep a handle to the singleton throughout the transfer.
    // Only the new (higher integrity) process sends a message to the old one.
    unsafe {
        let mut reply = 0;
        SendMessageTimeoutW(
            old,
            TAKE,
            new as usize,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            4000,
            &mut reply,
        );
        IsWindow(old) == 0
    }
}
pub fn elevation_args(portable: bool) -> &'static str {
    if portable {
        "-show -portable"
    } else {
        "-show"
    }
}
pub fn elevate(w: HWND, exe: &Path, portable: bool) -> Result<Handle, u32> {
    unsafe {
        let file = wide(&exe.to_string_lossy());
        let verb = wide("runas");
        let args = wide(elevation_args(portable));
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            hwnd: w,
            lpVerb: verb.as_ptr(),
            lpFile: file.as_ptr(),
            lpParameters: args.as_ptr(),
            nShow: SW_SHOWNORMAL,
            ..zeroed()
        };
        if ShellExecuteExW(&mut info) == 0 {
            return Err(GetLastError());
        }
        if info.hProcess == 0 {
            return Err(ERROR_INVALID_HANDLE);
        }
        let process = Handle(info.hProcess);
        AllowSetForegroundWindow(GetProcessId(process.0));
        Ok(process)
    }
}
pub fn finished(process: &Handle) -> bool {
    unsafe { WaitForSingleObject(process.0, 0) != WAIT_TIMEOUT }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn takeover_and_decline() {
        assert!(show_on_start(true, true, true, true, true));
        assert!(show_on_start(true, false, false, true, false));
        assert!(show_on_start(false, true, true, true, false));
        assert!(!show_on_start(false, false, false, true, false));
        assert!(!show_on_start(true, false, true, true, false));
        assert_eq!(elevation_args(true), "-show -portable");
        assert_eq!(elevation_args(false), "-show");
        for bits in 0..32 {
            assert_eq!(
                accept(
                    bits & 1 != 0,
                    bits & 2 != 0,
                    bits & 4 != 0,
                    bits & 8 != 0,
                    bits & 16 != 0
                ),
                bits == 14
            );
        }
        let name = format!("mrf-test-transfer-{}", std::process::id());
        let (old, dup) = singleton(&name).unwrap();
        assert!(!dup);
        let (candidate, dup) = singleton(&name).unwrap();
        assert!(dup);
        drop(candidate);
        assert!(singleton(&name).unwrap().1);
        let (next, dup) = singleton(&name).unwrap();
        assert!(dup);
        drop(old);
        assert!(singleton(&name).unwrap().1);
        drop(next);
        assert!(!singleton(&name).unwrap().1);
    }
}
