// SPDX-License-Identifier: GPL-3.0-only
// Stable releases only. No credentials, cookies, downloaded code or shell URLs
// from the response. Failure to verify a policy never locks out offline users.
use super::*;
use std::ffi::c_void;
use windows_sys::Win32::Networking::WinHttp::*;
pub const LATEST: &str = "https://github.com/Ryydflw/memreduct-fast/releases/latest";
const PREFIX: &str = "/Ryydflw/memreduct-fast/releases/tag/v";
type Version = [u16; 4];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    Offline,
    Current,
    Optional(Version),
    Required(Version),
}
fn parse(s: &str) -> Option<Version> {
    let mut v = [0; 4];
    let parts: Vec<_> = s.split('.').collect();
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    for (i, p) in parts.iter().enumerate() {
        if p.len() > 5
            || !p.bytes().all(|c| c.is_ascii_digit())
            || (p.len() > 1 && p.starts_with('0'))
        {
            return None;
        }
        v[i] = p.parse().ok()?;
    }
    Some(v)
}
pub fn version(v: Version) -> String {
    format!("{}.{}.{}.{}", v[0], v[1], v[2], v[3])
}
fn location(s: &str) -> Option<&str> {
    let tag = s
        .strip_prefix("https://github.com")
        .unwrap_or(s)
        .strip_prefix(PREFIX)?;
    parse(tag)?;
    Some(tag)
}
fn floor(text: &str, tag: &str) -> Option<Version> {
    let mut lines = text.lines();
    if lines.next()? != "Ryydflw/memreduct-fast" || lines.next()?.strip_prefix("release=")? != tag {
        return None;
    }
    let floor = parse(lines.next()?.strip_prefix("minimum=")?)?;
    (floor <= parse(tag)? && lines.next().is_none()).then_some(floor)
}
fn classify(local: Version, tag: &str, policy: Option<&str>) -> Offer {
    let Some(new) = parse(tag) else {
        return Offer::Offline;
    };
    if new <= local {
        Offer::Current
    } else if policy
        .and_then(|p| floor(p, tag))
        .is_some_and(|n| local < n)
    {
        Offer::Required(new)
    } else {
        Offer::Optional(new)
    }
}

struct Internet(*mut c_void);
impl Drop for Internet {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
impl Internet {
    fn new(h: *mut c_void) -> Option<Self> {
        if h.is_null() {
            None
        } else {
            Some(Self(h))
        }
    }
    unsafe fn option(&self, k: u32, v: u32) -> bool {
        WinHttpSetOption(self.0, k, &v as *const _ as _, 4) != 0
    }
}
unsafe fn request(host: &str, path: &str, head: bool) -> Option<String> {
    let s = Internet::new(WinHttpOpen(
        wide(APP).as_ptr(),
        WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
        null(),
        null(),
        0,
    ))?;
    if WinHttpSetTimeouts(s.0, 2500, 2500, 2500, 3000) == 0 {
        return None;
    }
    if memory::os() < (6, 3) {
        s.option(
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
        );
    }
    let c = Internet::new(WinHttpConnect(s.0, wide(host).as_ptr(), 443, 0))?;
    let method = wide(if head { "HEAD" } else { "GET" });
    let r = Internet::new(WinHttpOpenRequest(
        c.0,
        method.as_ptr(),
        wide(path).as_ptr(),
        null(),
        null(),
        null(),
        WINHTTP_FLAG_SECURE,
    ))?;
    if !r.option(
        WINHTTP_OPTION_DISABLE_FEATURE,
        WINHTTP_DISABLE_REDIRECTS
            | WINHTTP_DISABLE_AUTHENTICATION
            | WINHTTP_DISABLE_COOKIES
            | WINHTTP_DISABLE_KEEP_ALIVE,
    ) || !r.option(WINHTTP_OPTION_MAX_RESPONSE_HEADER_SIZE, 16384)
        || WinHttpSendRequest(r.0, null(), 0, null(), 0, 0, 0) == 0
        || WinHttpReceiveResponse(r.0, null_mut()) == 0
    {
        return None;
    }
    let mut status = 0u32;
    if WinHttpQueryHeaders(
        r.0,
        WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
        null(),
        ptr(&mut status),
        &mut 4,
        null_mut(),
    ) == 0
    {
        return None;
    }
    if head {
        if !matches!(status, 301 | 302 | 307 | 308) {
            return None;
        }
        let mut buf = [0u16; 192];
        let mut length = 384;
        if WinHttpQueryHeaders(
            r.0,
            WINHTTP_QUERY_LOCATION,
            null(),
            ptr(&mut buf),
            &mut length,
            null_mut(),
        ) == 0
        {
            return None;
        }
        String::from_utf16(buf.get(..length as usize / 2)?).ok()
    } else {
        if status != 200 {
            return None;
        }
        let mut b = [0u8; 257];
        let mut n = 0;
        loop {
            let mut len = 0;
            if n == b.len()
                || WinHttpReadData(
                    r.0,
                    b[n..].as_mut_ptr().cast(),
                    (b.len() - n) as u32,
                    &mut len,
                ) == 0
            {
                return None;
            }
            if len == 0 {
                break;
            }
            n += len as usize;
        }
        std::str::from_utf8(&b[..n]).ok().map(str::to_owned)
    }
}
fn check_version(current: Version) -> Option<Offer> {
    let url = unsafe {
        request(
            "github.com",
            "/Ryydflw/memreduct-fast/releases/latest",
            true,
        )
    }?;
    let tag = location(&url)?;
    if parse(tag)? <= current {
        return Some(Offer::Current);
    }
    let policy = unsafe {
        request(
            "raw.githubusercontent.com",
            &format!("/Ryydflw/memreduct-fast/v{tag}/release-policy.txt"),
            false,
        )
    };
    Some(classify(current, tag, policy.as_deref()))
}
pub fn check() -> Offer {
    check_version(parse(VERSION).unwrap()).unwrap_or(Offer::Offline)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn policy_requires_both_sources() {
        let current = parse(VERSION).unwrap();
        let before = [3, 5, 2, 3];
        let policy = Some(include_str!("../release-policy.txt"));
        assert_eq!(classify(before, VERSION, policy), Offer::Required(current));
        assert_eq!(classify(current, VERSION, policy), Offer::Current);
        assert_eq!(classify(before, VERSION, None), Offer::Optional(current));
        assert_eq!(
            classify(before, VERSION, Some("broken")),
            Offer::Optional(current)
        );
        for other in ["3.5.2.5", "3.6.0", "4.0.0.0"] {
            assert!(matches!(
                classify(before, other, policy),
                Offer::Optional(_)
            ));
        }
        assert_eq!(
            location(&format!("https://github.com{PREFIX}{VERSION}")),
            Some(VERSION)
        );
        for s in [
            "https://example.org",
            "https://github.com.evil",
            "http://github.com",
        ] {
            assert!(location(&format!("{s}{PREFIX}{VERSION}")).is_none());
        }
        for s in [
            "1.2",
            "3..5.4",
            "3.6.5x",
            "0.0.65536",
            "-1.0.2",
            "1.2.3.4.5",
            "4.0.0?x",
            "3.4.5/xx",
            "01.2.3",
            "3.5.2.4-rc1",
        ] {
            assert!(parse(s).is_none());
        }
    }
    #[test]
    #[ignore = "Requires GitHub network access"]
    fn live() {
        let old = check_version([3, 5, 2, 3]);
        println!("3.5.2.3 -> {old:?}");
        assert!(!matches!(old, Some(Offer::Offline) | None));
    }
}
