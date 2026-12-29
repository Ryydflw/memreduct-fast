// Based on Mem Reduct (c) 2011-2025 Henry++ and Fast (c) 2026 Ryydflw.
// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use std::{
    ffi::c_void,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};
use windows_sys::Win32::{
    Security::*,
    Storage::FileSystem::*,
    System::{
        ProcessStatus::*,
        SystemInformation::*,
        Threading::*,
        WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE},
    },
};

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(class: u32, data: *mut c_void, len: u32, ret: *mut u32) -> i32;
    fn NtSetSystemInformation(class: u32, data: *mut c_void, len: u32) -> i32;
}

// Layouts from routine/ntapi.h in v3.5.2.3. The words containing pointers
// and page counts change width on 32-bit Windows.
#[derive(Default)]
#[repr(C)]
struct FileCache {
    current: usize,
    peak: usize,
    faults: u32,
    minimum: usize,
    maximum: usize,
    transition: usize,
    peak_transition: usize,
    repurposed: u32,
    flags: u32,
}
#[derive(Default)]
#[repr(C)]
struct Combine {
    handle: usize,
    combined: usize,
    flags: u32,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Reading {
    pub used: u64,
    pub total: u64,
}
impl Reading {
    fn new(used: u64, total: u64) -> Self {
        Self {
            used: used.min(total),
            total,
        }
    }
    pub fn free(self) -> u64 {
        self.total - self.used
    }
    pub fn percent(self) -> Option<f64> {
        (self.total > 0).then(|| 100. * self.used as f64 / self.total as f64)
    }
    pub fn level(self) -> u32 {
        self.percent().unwrap_or(0.) as u32
    }
}
pub type Snapshot = [Reading; 3];
pub fn physical() -> Option<Reading> {
    unsafe {
        let mut m = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..zeroed()
        };
        if GlobalMemoryStatusEx(&mut m) == 0 || m.ullTotalPhys == 0 {
            return None;
        }
        Some(Reading::new(
            m.ullTotalPhys.saturating_sub(m.ullAvailPhys),
            m.ullTotalPhys,
        ))
    }
}
unsafe extern "system" fn page_info(
    ctx: *mut c_void,
    info: *mut ENUM_PAGE_FILE_INFORMATION,
    _: *const u16,
) -> i32 {
    let m = &mut *(ctx as *mut Reading);
    m.total += (*info).TotalSize as u64;
    m.used += (*info).TotalInUse as u64;
    1
}
pub fn snapshot() -> Snapshot {
    unsafe {
        let mut page = Reading::default();
        let mut sys = zeroed();
        GetSystemInfo(&mut sys);
        let units = sys.dwPageSize as u64;
        let pages = if EnumPageFilesW(Some(page_info), ptr(&mut page)) != 0 {
            Reading::new(page.used * units, page.total * units)
        } else {
            Reading::default()
        };
        let mut c = FileCache::default();
        let cache =
            if NtQuerySystemInformation(21, ptr(&mut c), size_of::<FileCache>() as u32, null_mut())
                >= 0
            {
                Reading::new(c.current as u64, c.peak.max(c.current) as u64)
            } else {
                Reading::default()
            };
        [physical().unwrap_or_default(), pages, cache]
    }
}

// Pairs of legacy ReductMask2 bits and localized titles, in operation order.
pub const AREAS: [(u32, usize); 8] = [
    (1, REGION_WORKINGSET),
    (2, REGION_SYSTEMFILECACHE),
    (16, REGION_MODIFIEDLIST),
    (8, REGION_STANDBYLIST),
    (4, REGION_STANDBYLISTPRIORITY0),
    (128, REGION_MODIFIEDFILECACHE),
    (64, REGION_REGISTRYCACHE),
    (32, REGION_COMBINEMEMORYLISTS),
];
pub const HEAVY: u32 = 8 | 16;
pub fn supported(version: (u32, u32)) -> u32 {
    let mut m = 255;
    if version < (6, 3) {
        m &= !64;
    }
    if version < (10, 0) {
        m &= !32;
    }
    m
}
pub fn os() -> (u32, u32) {
    unsafe {
        let mut v = OSVERSIONINFOW {
            dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
            ..zeroed()
        };
        GetVersionExW(&mut v);
        (v.dwMajorVersion, v.dwMinorVersion)
    }
}
pub fn plan(mask: u32, available: u32, automatic: bool, allow_heavy: bool) -> u32 {
    let mut m = mask & available & 255;
    if automatic && !allow_heavy {
        m &= !HEAVY;
    }
    if m & 8 != 0 {
        m &= !4;
    }
    m
}
pub fn due(p: &Profile, load: Option<u32>, time: u64, elapsed: u64) -> bool {
    let last = p
        .string("StatisticLastReduct", "0")
        .parse::<u64>()
        .unwrap_or(0);
    let since = time.checked_sub(last).unwrap_or(60);
    elapsed >= 60
        && since >= 60
        && ((p.flag("AutoreductEnable", false) && load.is_some_and(|v| v >= p.limit()))
            || (p.flag("AutoreductIntervalEnable", false) && since >= p.interval() as u64 * 60))
}

pub struct Report {
    pub ok: u32,
    pub errors: Vec<(usize, u32)>,
    pub gain: Option<u64>,
    pub ms: u128,
}
impl Report {
    pub fn exit(&self) -> u32 {
        if self.ok == 0 {
            ERROR_GEN_FAILURE
        } else if !self.errors.is_empty() {
            ERROR_PARTIAL_COPY
        } else {
            0
        }
    }
    pub fn message(&self, l: &Languages) -> String {
        let mut s = if self.ok == 0 {
            l.text(CLEAN_FAILED)
        } else {
            match self.gain {
                None => l.text(UNMEASURED),
                Some(0) => l.text(NO_GAIN),
                Some(n) => l.text(STATUS_CLEANED).replace("%s", &l.bytes(n)),
            }
        };
        if self.ok != 0 && !self.errors.is_empty() {
            s.push(' ');
            s.push_str(&l.text(PARTIAL));
        }
        s.push_str(&format!(" · {} {}", self.ms, l.text(MILLISECONDS)));
        for &(title, error) in &self.errors {
            s.push_str(&format!("\r\n{} (0x{error:08X})", l.text(title)));
        }
        s
    }
    pub fn record(&self, p: &Profile, l: &Languages, reason: usize) -> bool {
        if !self.errors.is_empty() || p.flag("LogCleanResults", false) {
            p.log(&format!("{} — {}", l.text(reason), self.message(l)));
        }
        self.ok == 0 || p.set("StatisticLastReduct", now())
    }
}

// Keep all UI/config access outside the worker. Tests supply fake operations.
fn execute(
    mask: u32,
    cancel: &AtomicBool,
    mut step: impl FnMut(usize, usize),
    mut apply: impl FnMut(u32) -> u32,
    mut sample: impl FnMut() -> Option<u64>,
) -> Report {
    let start = Instant::now();
    let before = sample();
    let mut ok = 0;
    let mut errors = vec![];
    for (i, (bit, title)) in AREAS.into_iter().filter(|(b, _)| mask & b != 0).enumerate() {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        step(i + 1, title);
        let code = apply(bit);
        if code == 0 {
            ok |= bit
        } else {
            errors.push((title, code))
        }
    }
    let gain = before.zip(sample()).map(|(b, a)| a.saturating_sub(b));
    Report {
        ok,
        errors,
        gain,
        ms: start.elapsed().as_millis(),
    }
}
pub fn run(mask: u32, cancel: &AtomicBool, step: impl FnMut(usize, usize)) -> Report {
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        // Enable only the privileges required by these operations, on a
        // temporary thread token. Never modify the launching process token.
        let impersonated = ImpersonateSelf(SecurityImpersonation) != 0;
        let mut token = 0;
        if impersonated
            && OpenThreadToken(GetCurrentThread(), TOKEN_ADJUST_PRIVILEGES, 1, &mut token) != 0
        {
            let token = Handle(token);
            for (bits, name) in [
                (1 | 4 | 8 | 16 | 32, SE_PROF_SINGLE_PROCESS_NAME),
                (2, SE_INCREASE_QUOTA_NAME),
            ] {
                let mut p: TOKEN_PRIVILEGES = zeroed();
                if mask & bits != 0
                    && LookupPrivilegeValueW(null(), name, &mut p.Privileges[0].Luid) != 0
                {
                    p.PrivilegeCount = 1;
                    p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
                    AdjustTokenPrivileges(token.0, 0, &p, 0, null_mut(), null_mut());
                }
            }
        }
        let report = execute(
            mask,
            cancel,
            step,
            |bit| operation(bit, cancel),
            || physical().map(Reading::free),
        );
        if impersonated {
            RevertToSelf();
        }
        report
    }
}
unsafe fn set<T>(class: u32, data: &mut T) -> i32 {
    NtSetSystemInformation(class, ptr(data), size_of::<T>() as u32)
}
unsafe fn operation(bit: u32, cancel: &AtomicBool) -> u32 {
    let code = match bit {
        1 => set(80, &mut 2u32),
        16 => set(80, &mut 3u32),
        8 => set(80, &mut 4u32),
        4 => set(80, &mut 5u32),
        2 => set(
            81,
            &mut FileCache {
                minimum: usize::MAX,
                maximum: usize::MAX,
                ..Default::default()
            },
        ),
        64 => NtSetSystemInformation(155, null_mut(), 0),
        32 => set(130, &mut Combine::default()),
        128 => return flush(cancel),
        _ => return ERROR_INVALID_PARAMETER,
    };
    if code < 0 {
        code as u32
    } else {
        0
    }
}
unsafe fn flush(cancel: &AtomicBool) -> u32 {
    let mut vol = [0u16; 260];
    let search = FindFirstVolumeW(vol.as_mut_ptr(), 260);
    if search == INVALID_HANDLE_VALUE {
        return GetLastError();
    }
    let mut error = 0;
    let mut found = false;
    loop {
        if cancel.load(Ordering::Acquire) {
            error = ERROR_CANCELLED;
            break;
        }
        if matches!(GetDriveTypeW(vol.as_ptr()), DRIVE_FIXED | DRIVE_REMOVABLE) {
            if let Some(end) = vol
                .iter()
                .position(|c| *c == 0)
                .filter(|&n| n > 0 && vol[n - 1] == 92)
            {
                found = true;
                vol[end - 1] = 0;
                let h = CreateFileW(
                    vol.as_ptr(),
                    GENERIC_WRITE,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    null(),
                    OPEN_EXISTING,
                    0,
                    0,
                );
                if (h == INVALID_HANDLE_VALUE || FlushFileBuffers(h) == 0) && error == 0 {
                    error = GetLastError();
                }
                if h != INVALID_HANDLE_VALUE {
                    CloseHandle(h);
                }
            }
        }
        if FindNextVolumeW(search, vol.as_mut_ptr(), 260) == 0 {
            let e = GetLastError();
            if e != ERROR_NO_MORE_FILES && error == 0 {
                error = e;
            }
            break;
        }
    }
    FindVolumeClose(search);
    if error == 0 && !found {
        ERROR_NOT_FOUND
    } else {
        error
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accurate_counters() {
        let s = snapshot();
        let mut perf: PERFORMANCE_INFORMATION = unsafe { zeroed() };
        assert_ne!(
            unsafe { GetPerformanceInfo(&mut perf, size_of::<PERFORMANCE_INFORMATION>() as u32) },
            0
        );
        assert_eq!(
            s[0].total,
            (perf.PhysicalTotal as u64) * (perf.PageSize as u64)
        );
        assert!(
            s[0].free()
                .abs_diff(perf.PhysicalAvailable as u64 * perf.PageSize as u64)
                < 256 << 20
        );
        assert!(s[2].total > 0);
        for r in s {
            assert!(r.used <= r.total && r.level() <= 100);
        }
        assert_eq!(Reading::default().percent(), None);
        assert_eq!(Reading::new(10, 4).free(), 0);
        println!("{s:?}");
    }
    #[test]
    fn old_systems_and_masks() {
        assert_eq!(supported((6, 1)), 159);
        assert_eq!(supported((6, 2)), 159);
        assert_eq!(supported((6, 3)), 223);
        assert_eq!(supported((10, 0)), 255);
        assert_eq!(plan(511, 255, false, false), 251);
        assert_eq!(plan(255, 255, true, false), 231);
        assert_eq!(plan(24, 255, true, false), 0);
        for mask in 0..256 {
            let p = plan(mask, 255, true, true);
            assert_ne!(p & 12, 12);
            assert_eq!(p & !mask, 0);
        }
    }
    #[test]
    fn failure_and_stop() {
        let stop = AtomicBool::new(false);
        let mut stage = 0;
        let mut sample = 150;
        let r = execute(
            7,
            &stop,
            |n, _| stage = n,
            |b| {
                if b == 2 {
                    stop.store(true, Ordering::Release);
                    5
                } else {
                    0
                }
            },
            || {
                sample -= 10;
                Some(sample)
            },
        );
        assert_eq!(
            (r.ok, stage, r.gain, r.exit()),
            (1, 2, Some(0), ERROR_PARTIAL_COPY)
        );
        let r = execute(7, &AtomicBool::new(false), |_, _| {}, |_| 5, || None);
        assert_eq!((r.exit(), r.gain), (ERROR_GEN_FAILURE, None));
    }
    #[test]
    fn only_trim_this_test_process() {
        let data = vec![0x55u8; 16 * 1024 * 1024];
        unsafe {
            let size = || {
                let mut c: PROCESS_MEMORY_COUNTERS = zeroed();
                assert_ne!(
                    GetProcessMemoryInfo(
                        GetCurrentProcess(),
                        &mut c,
                        size_of::<PROCESS_MEMORY_COUNTERS>() as u32
                    ),
                    0
                );
                c.WorkingSetSize
            };
            let before = size();
            assert_ne!(EmptyWorkingSet(GetCurrentProcess()), 0);
            let after = size();
            println!("test working set {before} -> {after}");
            assert!(after < before);
        }
        std::hint::black_box(data);
    }
    #[test]
    fn cooldown() {
        let dir = std::env::temp_dir().join(format!("mrf-clock-{}-{}", std::process::id(), now()));
        std::fs::create_dir(&dir).unwrap();
        let p = Profile::open(&dir, true);
        assert!(!due(&p, Some(100), 250, 60));
        assert!(p.set("AutoreductEnable", true) && p.set("StatisticLastReduct", 100));
        assert!(!due(&p, Some(90), 159, 80));
        assert!(!due(&p, Some(90), 160, 59));
        assert!(due(&p, Some(90), 160, 60));
        assert!(!due(&p, None, 160, 60));
        assert!(p.set("AutoreductIntervalEnable", true));
        assert!(due(&p, None, 1900, 60));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
