// SPDX-License-Identifier: GPL-3.0-only
// Existing Mem Reduct Fast profile layout. Writes are limited to changed keys.
use super::*;
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
use windows_sys::Win32::System::WindowsProgramming::{
    GetPrivateProfileSectionNamesW, GetPrivateProfileSectionW, WritePrivateProfileStringW,
};

const SECTION: &str = "memreduct-fast";
const WINDOW: &str = "memreduct-fast\\window";
pub const AUTO: &str = "CheckForUpdatesOnLaunch";

fn profile_strings(file: &Path, section: Option<&str>) -> Vec<String> {
    let mut b = vec![0u16; 32768];
    let p = wide(&file.to_string_lossy());
    let n = unsafe {
        match section {
            None => GetPrivateProfileSectionNamesW(b.as_mut_ptr(), b.len() as u32, p.as_ptr()),
            Some(s) => GetPrivateProfileSectionW(
                wide(s).as_ptr(),
                b.as_mut_ptr(),
                b.len() as u32,
                p.as_ptr(),
            ),
        }
    } as usize;
    b[..n]
        .split(|&c| c == 0)
        .filter(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn read_section(file: &Path, section: &str) -> BTreeMap<String, String> {
    profile_strings(file, Some(section))
        .iter()
        .filter_map(|s| s.split_once('='))
        .map(|(k, v)| {
            (
                k.trim().to_ascii_lowercase(),
                v.trim().trim_matches('"').to_string(),
            )
        })
        .collect()
}

pub struct Profile {
    pub file: PathBuf,
    pub portable: bool,
    keys: RefCell<BTreeMap<String, String>>,
}
impl Profile {
    pub fn open(dir: &Path, explicit: bool) -> Self {
        let portable = explicit
            || dir.join("portable.dat").is_file()
            || dir.join("memreduct-fast.ini").is_file();
        let base = if portable {
            dir.to_owned()
        } else {
            std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| dir.to_owned())
                .join("Ryydflw")
                .join(APP)
        };
        let file = base.join("memreduct-fast.ini");
        let keys = RefCell::new(read_section(&file, SECTION));
        Self {
            file,
            keys,
            portable,
        }
    }
    pub fn string(&self, k: &str, default: &str) -> String {
        self.keys
            .borrow()
            .get(&k.to_ascii_lowercase())
            .cloned()
            .unwrap_or_else(|| default.into())
    }
    pub fn flag(&self, k: &str, default: bool) -> bool {
        match self.string(k, "").to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => true,
            "false" | "0" | "no" => false,
            _ => default,
        }
    }
    pub fn num(&self, k: &str, d: u32) -> u32 {
        self.string(k, "").parse().unwrap_or(d)
    }
    pub fn limit(&self) -> u32 {
        self.num("AutoreductValue", 90).clamp(1, 99)
    }
    pub fn interval(&self) -> u32 {
        self.num("AutoreductIntervalValue", 30).clamp(1, 1440)
    }
    pub fn mask(&self) -> u32 {
        self.num("ReductMask2", 7) & 255
    }
    pub fn position(&self) -> Option<(i32, i32)> {
        let section = read_section(&self.file, WINDOW);
        let (x, y) = section.get("position")?.split_once(',')?;
        Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
    }
    pub fn save_position(&self, x: i32, y: i32) -> bool {
        self.position() == Some((x, y)) || self.write(WINDOW, "Position", &format!("{x},{y}"))
    }
    fn write(&self, section: &str, key: &str, value: &str) -> bool {
        if value.contains(['\0', '\r', '\n']) {
            return false;
        }
        if !self.file.exists() {
            if fs::create_dir_all(self.file.parent().unwrap()).is_err() {
                return false;
            }
            if let Ok(mut f) = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&self.file)
            {
                if f.write_all(&[0xff, 0xfe]).is_err() {
                    return false;
                }
            }
        }
        unsafe {
            WritePrivateProfileStringW(
                wide(section).as_ptr(),
                wide(key).as_ptr(),
                wide(value).as_ptr(),
                wide(&self.file.to_string_lossy()).as_ptr(),
            ) != 0
        }
    }
    pub fn set(&self, k: &str, value: impl ToString) -> bool {
        let s = value.to_string();
        if self.string(k, "\0") == s {
            return true;
        }
        if !self.write(SECTION, k, &s) {
            return false;
        }
        self.keys.borrow_mut().insert(k.to_ascii_lowercase(), s);
        true
    }
    pub fn reset(&self) -> bool {
        if self.file.exists() {
            let mut backup = self.file.clone();
            backup.set_extension(format!("ini.{}.bak", now()));
            if backup.exists() || fs::rename(&self.file, backup).is_err() {
                return false;
            }
        }
        self.keys.borrow_mut().clear();
        true
    }
    pub fn log(&self, text: &str) {
        let file = self.file.with_file_name("memreduct-fast_debug.log");
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(file) {
            let line = format!("{}  {}\r\n", now(), text.replace(['\n', '\r'], " "));
            if f.metadata().is_ok_and(|m| m.len() == 0) {
                let _ = f.write_all(&[255, 254]);
            }
            let _ = f.write_all(
                &line
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes)
                    .collect::<Vec<_>>(),
            );
        }
    }
}

pub struct Languages {
    path: PathBuf,
    pub names: Vec<String>,
    pub index: Cell<usize>,
    external: RefCell<BTreeMap<usize, String>>,
}
impl Languages {
    pub fn new(dir: &Path, name: &str) -> Self {
        let path = dir.join("memreduct-fast.lng");
        let mut names = vec!["Russian".to_string(), "English".to_string()];
        if path.is_file() {
            for s in profile_strings(&path, None) {
                if !names.iter().any(|v| v.eq_ignore_ascii_case(&s))
                    && s.len() < 64
                    && names.len() < 100
                {
                    names.push(s);
                }
            }
        }
        let index = names
            .iter()
            .position(|n| n.eq_ignore_ascii_case(name))
            .unwrap_or(0);
        let this = Self {
            path,
            names,
            index: Cell::new(0),
            external: RefCell::default(),
        };
        this.select(index);
        this
    }
    pub fn label(&self, index: usize) -> &str {
        if index == 0 {
            "Русский"
        } else {
            &self.names[index]
        }
    }
    pub fn select(&self, index: usize) {
        if index >= self.names.len() {
            return;
        }
        let mut m = self.external.borrow_mut();
        m.clear();
        if index > 1 {
            for (k, v) in read_section(&self.path, &self.names[index]) {
                if let Ok(n) = k.parse::<usize>() {
                    if !v.is_empty() && v.len() < 1500 && n < EN.len() {
                        m.insert(n, v);
                    }
                }
            }
        }
        self.index.set(index);
    }
    pub fn text(&self, n: usize) -> String {
        if self.index.get() == 0 {
            return RU[n].into();
        }
        if self.index.get() > 1 {
            if let Some(value) = self.external.borrow().get(&n) {
                return value.clone();
            }
        }
        EN[n].into()
    }
    pub fn bytes(&self, n: u64) -> String {
        let units = if self.index.get() == 0 {
            ["Б", "КБ", "МБ", "ГБ", "ТБ"]
        } else {
            ["B", "KB", "MB", "GB", "TB"]
        };
        let mut size = n as f64;
        let mut i = 0;
        while size >= 1024. && i < 4 {
            size /= 1024.;
            i += 1;
        }
        let unit = units[i];
        let s = if i == 0 || size >= 100. {
            format!("{size:.0} {unit}")
        } else {
            format!("{size:.2} {unit}")
        };
        self.decimal(s)
    }
    pub fn decimal(&self, s: String) -> String {
        if self.index.get() == 0 {
            s.replace('.', ",")
        } else {
            s
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_profile_and_all_translations() {
        let d = std::env::temp_dir().join(format!("mrf-profile-{}-{}", std::process::id(), now()));
        fs::create_dir(&d).unwrap();
        let ini = d.join("memreduct-fast.ini");
        let txt="\u{feff}[memreduct-fast]\r\nLanguage=English\r\nAlwaysOnTop=true\r\nReductMask2=209\r\nAutoreductValue=0\r\nAutoreductIntervalValue=9999\r\nTrayFont=Arial;8;700\r\n[other]\r\nkey=сохранить\r\n[memreduct-fast\\window]\r\nPosition=-72,118\r\n";
        fs::write(
            &ini,
            txt.encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let a = Profile::open(&d, false);
        assert!(a.portable && a.flag("AlwaysOnTop", false) && !a.flag("AutoreductEnable", false));
        assert_eq!((a.mask(), a.limit(), a.interval()), (209, 1, 1440));
        assert_eq!(a.position(), Some((-72, 118)));
        assert_eq!(a.string("TrayFont", ""), "Arial;8;700");
        assert_eq!(a.string("Language", ""), "English");
        assert!(a.set("Language", "Russian"));
        assert_eq!(Profile::open(&d, false).string("Language", ""), "Russian");
        assert_eq!(read_section(&ini, "other")["key"], "сохранить");
        let l = Languages::new(&d, "Russian");
        assert_eq!(l.names.len(), 2);
        assert_eq!(l.text(CLEAN), "Очистить память");
        fs::write(
            d.join("memreduct-fast.lng"),
            include_bytes!(concat!(env!("OUT_DIR"), "/memreduct-fast.lng")),
        )
        .unwrap();
        let l = Languages::new(&d, "English");
        assert_eq!(l.names.len(), 30);
        for i in 0..l.names.len() {
            l.select(i);
            assert!(!l.text(CLEAN).is_empty());
            if i > 1 {
                assert!(l.external.borrow().len() > 10, "{}", l.names[i]);
            }
        }
        l.select(0);
        assert!(l.external.borrow().is_empty());
        for (i, v) in EN.iter().enumerate() {
            if !v.is_empty() {
                assert_ne!(l.text(i), *v, "untranslated {i}");
                assert!(!l.text(i).contains('\u{fffd}'));
            }
        }
        assert!(a.reset());
        assert_eq!(a.mask(), 7);
        fs::remove_dir_all(d).unwrap();
    }
}
