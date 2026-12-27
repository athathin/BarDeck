//! Fetching documents.
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Handle> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Handle(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

const LIMIT: usize = 8 << 20;

pub fn get(url: &str) -> Result<String> {
    fetch(url).map(|b| String::from_utf8_lossy(&b).into_owned())
}
fn status(code: u32) -> HRESULT {
    HRESULT(0x8019_0000u32 as i32 | code as i32)
}

/// What the server answered instead of the document, such as 404. `None`: it did not answer.
pub fn refused(e: &Error) -> Option<u32> {
    let code = e.code().0 as u32;
    (code & 0xFFFF_0000 == 0x8019_0000).then_some(code & 0xFFFF)
}

/// Not more than about `LIMIT` bytes.
pub fn fetch(url: &str) -> Result<Vec<u8>> {
    fetch_up_to(url, LIMIT, |_| {})
}
/// Not more than about `limit` bytes. `so_far` hears how many there are.
pub fn fetch_up_to(url: &str, limit: usize, mut so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    ask(url, true, |r| unsafe {
        let mut out = vec![];
        let mut b = [0u8; 16384];
        loop {
            let mut n = 0;
            WinHttpReadData(r, b.as_mut_ptr() as _, b.len() as u32, &mut n)?;
            if n == 0 || out.len() > limit {
                break;
            }
            out.extend_from_slice(&b[..n as usize]);
            so_far(out.len());
        }
        Ok(out)
    })
}
/// The address another one leads to, without going there.
pub fn leads_to(url: &str) -> Result<String> {
    ask(url, false, |r| unsafe {
        let mut b = [0u16; 2048];
        let mut n = size_of_val(&b) as u32;
        WinHttpQueryHeaders(r, WINHTTP_QUERY_LOCATION, None, Some(b.as_mut_ptr() as _), &mut n, std::ptr::null_mut())?;
        Ok(String::from_utf16_lossy(&b[..n as usize / 2]))
    })
}

/// `on`: go where the address leads; otherwise leading somewhere is the answer.
fn ask<T>(url: &str, on: bool, read: impl FnOnce(*mut c_void) -> Result<T>) -> Result<T> {
    unsafe {
        let wide: Vec<u16> = url.encode_utf16().collect();
        let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
        WinHttpCrackUrl(&wide, 0, &mut u)?;
        // Nothing the shell fetches has a reason to travel unencrypted.
        if u.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS {
            return Err(E_INVALIDARG.into());
        }
        let host = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize));
        let path = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszUrlPath.0, wide.as_ptr_range().end.offset_from(u.lpszUrlPath.0) as usize));
        let agent = HSTRING::from(concat!("BarDeck/", env!("CARGO_PKG_VERSION")));
        let s = Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, 5000, 5000, 5000, 10000)?;
        // No compression: with it, reading fails on some machines, and the documents are small.
        let c = Handle::new(WinHttpConnect(s.0, &host, u.nPort, 0))?;
        let r = Handle::new(WinHttpOpenRequest(c.0, w!("GET"), &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        if !on {
            WinHttpSetOption(Some(r.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&WINHTTP_DISABLE_REDIRECTS.to_le_bytes()))?;
        }
        WinHttpSendRequest(r.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
        if if on { code != 200 } else { !(300..400).contains(&code) } {
            return Err(Error::new(status(code), format!("HTTP {code}")));
        }
        read(r.0)
    }
}
