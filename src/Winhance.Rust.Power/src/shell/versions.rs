//! Looks for a newer version, only when the person asks. The installers are files
//! of the public repository, so the list of that folder is all that is read.
//! Nothing about the PC or the person is sent.
use serde::Deserialize;
use std::ptr::null;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{GetLastError, HWND};
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows_sys::core::w;

pub const MESSAGE: u32 = WM_APP + 25;
const START: &str = "Instalar_Winhance_Rust_Fase";
/// Far more than the list needs. Anything longer is not the list.
const MOST: usize = 512 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Newest,
    Newer { version: String, page: String },
}
static ANSWER: Mutex<Option<Result<Answer, String>>> = Mutex::new(None);
pub fn take() -> Option<Result<Answer, String>> {
    ANSWER.lock().ok()?.take()
}
/// Asks on another thread. `MESSAGE` says that the answer is there.
pub fn ask(window: HWND) -> Result<(), String> {
    let window = window as usize;
    let thread = std::thread::Builder::new().spawn(move || {
        let answer = download()
            .map_err(|code| {
                format!("Não foi possível ver as versões no GitHub. Confirme a ligação à Internet e tente de novo · Windows {code}")
            })
            .and_then(|list| compare(&list, super::options::VERSION));
        if let Ok(mut slot) = ANSWER.lock() {
            *slot = Some(answer);
        }
        unsafe { PostMessageW(window as HWND, MESSAGE, 0, 0) };
    });
    thread.map(|_| ()).map_err(|e| e.to_string())
}

#[derive(Deserialize)]
struct File {
    name: String,
}
/// Such as [27, 13] for 27.13. Only digits and dots, so that a name can go in an address.
fn stage(text: &str) -> Option<Vec<u32>> {
    let plain = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    text.split('.')
        .map(|part| plain(part).then(|| part.parse().ok()).flatten())
        .collect()
}
/// The stage is what follows the date in the version, "27.13" in 26.06.12.27.13.
fn compare(list: &[u8], own: &str) -> Result<Answer, String> {
    let strange = || "O GitHub respondeu com algo inesperado. Tente mais tarde.".to_owned();
    let files: Vec<File> = serde_json::from_slice(list).map_err(|_| strange())?;
    let own = own
        .splitn(4, '.')
        .nth(3)
        .and_then(stage)
        .ok_or_else(strange)?;
    let found = files.iter().filter_map(|file| {
        let version = file.name.strip_prefix(START)?.strip_suffix(".exe")?;
        Some((stage(version)?, version))
    });
    let (newest, version) = found.max().ok_or_else(strange)?;
    if newest <= own {
        return Ok(Answer::Newest);
    }
    Ok(Answer::Newer {
        version: version.into(),
        page: format!(
            "https://github.com/renafcampos27/Winhance/blob/main/instaladores/{START}{version}.exe"
        ),
    })
}

struct Handle(*mut core::ffi::c_void);
impl Handle {
    fn new(handle: *mut core::ffi::c_void) -> Result<Self, u32> {
        if handle.is_null() {
            return Err(unsafe { GetLastError() });
        }
        Ok(Self(handle))
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}
fn download() -> Result<Vec<u8>, u32> {
    let done = |ok: i32| match ok {
        0 => Err(unsafe { GetLastError() }),
        _ => Ok(()),
    };
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("Winhance"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        done(WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 8000))?;
        let host = w!("api.github.com");
        let port = INTERNET_DEFAULT_HTTPS_PORT;
        let server = Handle::new(WinHttpConnect(session.0, host, port, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            server.0,
            w!("GET"),
            w!("/repos/renafcampos27/Winhance/contents/instaladores?ref=main"),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        done(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
        done(WinHttpReceiveResponse(request.0, std::ptr::null_mut()))?;
        let (mut status, mut size) = (0u32, 4u32);
        done(WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut size,
            std::ptr::null_mut(),
        ))?;
        if status != 200 {
            return Err(status);
        }
        let mut body = Vec::new();
        let mut part = [0u8; 16 * 1024];
        loop {
            let mut read = 0;
            done(WinHttpReadData(
                request.0,
                part.as_mut_ptr().cast(),
                part.len() as u32,
                &mut read,
            ))?;
            if read == 0 {
                return Ok(body);
            }
            body.extend_from_slice(&part[..read as usize]);
            if body.len() > MOST {
                return Err(ERROR_WINHTTP_INVALID_SERVER_RESPONSE);
            }
        }
    }
}

#[test]
fn the_newest_installer_is_found_by_its_numbers() {
    let list = |names: &[&str]| {
        let files: Vec<_> = names
            .iter()
            .map(|name| serde_json::json!({"name": name, "size": 1}))
            .collect();
        serde_json::to_vec(&files).unwrap()
    };
    let own = "26.06.12.27.13";
    let file = |version: &str| format!("{START}{version}.exe");
    let same = [file("27.13")];
    let same: Vec<&str> = same.iter().map(String::as_str).collect();
    assert_eq!(compare(&list(&same), own), Ok(Answer::Newest));
    // 27.9 is older than 27.13, though its text comes later.
    assert_eq!(
        compare(&list(&[&file("27.9"), "LEIAME.md"]), own),
        Ok(Answer::Newest)
    );
    for newer in ["27.14", "28", "27.13.1", "100.2"] {
        let names = [file("27.9"), file(newer)];
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let Ok(Answer::Newer { version, page }) = compare(&list(&names), own) else {
            panic!("{newer}");
        };
        assert_eq!(version, newer);
        assert!(page.ends_with(&format!("/instaladores/{}", file(newer))));
    }
    // Nothing from outside gets into the address, and nonsense is not "newest".
    for name in [
        "28/../../x",
        "28?x=1",
        "28 ",
        "",
        "+28",
        "28..1",
        "99999999999999",
    ] {
        assert!(compare(&list(&[&file(name)]), own).is_err(), "{name:?}");
    }
    assert!(compare(b"[]", own).is_err() && compare(b"{\"message\":\"x\"}", own).is_err());
}
/// With the real answer of GitHub, so only by hand.
#[test]
#[ignore = "needs the Internet"]
fn github_answers_with_the_installers() {
    let list = download().unwrap();
    println!("LIST {:?}", compare(&list, super::options::VERSION));
    let older = compare(&list, "26.06.12.27.9");
    println!("OLD {older:?}");
    assert!(matches!(older, Ok(Answer::Newer { .. })));
}
