// Mem Reduct Fast (c) 2026 Ryydflw. GPL-3.0-only.
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn languages(out: &Path) {
    let mut ids = BTreeMap::new();
    let mut en = BTreeMap::new();
    let mut ru = BTreeMap::new();
    let mut code = String::new();
    for row in include_str!("src/strings.txt")
        .lines()
        .filter(|s| !s.starts_with(';'))
    {
        let (k, v) = row.split_once('=').unwrap();
        let (n, key) = k.split_once(' ').unwrap();
        let n = n.parse::<usize>().unwrap();
        assert!(ids.insert(key, n).is_none() && en.insert(n, v).is_none());
        code.push_str(&format!("pub const {}:usize={n};\n", &key[4..]));
    }
    let mut files: Vec<_> = fs::read_dir("bin/i18n")
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "ini"))
        .collect();
    files.sort_by_key(|p| (p.file_stem().unwrap() != "Russian", p.clone()));
    let mut pack = String::from("; Mem Reduct Fast. Henry++ and contributors. GPL-3.0-only.\r\n");
    for path in files {
        let b = fs::read(&path).unwrap();
        assert!(b.starts_with(&[255, 254]) && b.len() % 2 == 0);
        let text = String::from_utf16(
            &b[2..]
                .chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let mut seen = BTreeSet::new();
        let mut section = false;
        let lang = path.file_stem().unwrap().to_str().unwrap();
        pack.push_str("\r\n");
        for line in text.lines() {
            if line.starts_with('[') {
                assert!(!section && line == format!("[{lang}]"));
                section = true;
                pack.push_str(&format!("{line}\r\n"));
                if lang == "Russian" {
                    pack.push_str("000=1798502400\r\n");
                }
            } else if line.starts_with(';') {
                pack.push_str(&format!("{line}\r\n"));
            } else if let Some((key, value)) = line.split_once('=') {
                let n = ids[key];
                assert!(section && seen.insert(n), "{lang} {key}");
                if key == "IDS_STATUS_CLEANED" {
                    assert_eq!(value.matches("%s").count(), 1);
                }
                if lang == "Russian" {
                    ru.insert(n, value.to_string());
                }
                if !value.is_empty() && value != en[&n] {
                    pack.push_str(&format!("{n:03}={value}\r\n"));
                }
            }
        }
        assert!(section);
    }
    for (i, v) in &en {
        if !v.is_empty() {
            assert!(
                ru.get(i).is_some_and(|s| !s.is_empty()),
                "Missing Russian string {i}"
            );
        }
    }
    let max = *en.keys().max().unwrap();
    let english: Vec<_> = (0..=max)
        .map(|n| en.get(&n).copied().unwrap_or(""))
        .collect();
    let russian: Vec<_> = (0..=max)
        .map(|n| ru.get(&n).map(String::as_str).unwrap_or(""))
        .collect();
    code.push_str(&format!(
        "pub static EN:&[&str]=&{english:?};\npub static RU:&[&str]=&{russian:?};\n"
    ));
    fs::write(out.join("strings.rs"), code).unwrap();
    let bytes: Vec<u8> = std::iter::once(0xfeffu16)
        .chain(pack.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    fs::write(out.join("memreduct-fast.lng"), bytes).unwrap();
}

fn main() {
    for name in [
        "VERSION",
        "src/strings.txt",
        "src/res",
        "bin/i18n",
        "build.rs",
    ] {
        println!("cargo:rerun-if-changed={name}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    languages(&out);
    let v = include_str!("VERSION").trim();
    assert_eq!(v, env!("CARGO_PKG_VERSION").replace('-', "."));
    println!("cargo:rustc-env=VERSION={v}");
    let resource = out.join("app.res");
    let sdk = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap()).join("Windows Kits/10");
    let mut versions: Vec<_> = fs::read_dir(sdk.join("Include"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .filter(|v| sdk.join("bin").join(v).join("x64/rc.exe").exists())
        .collect();
    versions.sort();
    let version = versions.last().expect("Install Windows SDK with rc.exe");
    let inc = sdk.join("Include").join(version);
    let ok = Command::new(sdk.join("bin").join(version).join("x64/rc.exe"))
        .current_dir("src/res")
        .args(["/nologo", "/i"])
        .arg(inc.join("um"))
        .arg("/i")
        .arg(inc.join("shared"))
        .arg("/i")
        .arg(inc.join("ucrt"))
        .arg(format!("/dAPP_VERSION=\"{v}\""))
        .arg(format!("/dAPP_VERSION_RES={}", v.replace('.', ",")))
        .arg("/fo")
        .arg(&resource)
        .arg("app.rc")
        .status()
        .unwrap();
    assert!(ok.success(), "Windows resource compilation failed");
    println!("cargo:rustc-link-arg={}", resource.display());
    println!("cargo:rustc-link-arg=/MANIFEST:NO");
}
