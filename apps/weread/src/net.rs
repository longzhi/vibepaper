//! 联网。qapp 的 `host::http` 不给响应头，登录和续期要读 Set-Cookie，所以这里直接用运行时的导入函数。
//! 开发机上（测试里）走 qapp 的测试替身（`host::test::set_http`、`host::test::pump`）。
//! 替身的回复不带响应头，所以这里另记一份，按请求的编号对回去。

use anyhow::{bail, Result};
#[allow(unused_imports)]
use serde_json::{json, Value};

#[derive(Debug, Clone, Default)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
    /// 这次回复里设的 cookie：名字和值。
    pub fn cookies(&self) -> Vec<(String, String)> {
        self.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
            .filter_map(|(_, v)| {
                let (name, value) = v.split(';').next()?.split_once('=')?;
                Some((name.trim().to_string(), value.trim().to_string()))
            })
            .collect()
    }
    /// 运行时给的 `{status, headers, body_b64}` 或 `{error}`。
    pub fn parse(v: &Value) -> Result<Reply> {
        if let Some(e) = v["error"].as_str() {
            bail!("{e}");
        }
        #[allow(unused_mut)]
        let mut headers: Vec<(String, String)> = v["headers"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|h| Some((h[0].as_str()?.to_string(), h[1].as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        #[cfg(not(target_arch = "wasm32"))]
        if headers.is_empty() {
            headers = test::headers_of(v["id"].as_u64().unwrap_or(0));
        }
        Ok(Reply {
            status: v["status"].as_u64().unwrap_or(0) as u16,
            headers,
            body: v["body_b64"]
                .as_str()
                .and_then(qtypes::card::base64_decode)
                .unwrap_or_default(),
        })
    }
}

#[cfg(target_arch = "wasm32")]
fn request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    tag: Option<&str>,
) -> Value {
    json!({
        "method": method,
        "url": url,
        "headers": headers.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
        "body_b64": body.map(qtypes::card::base64_encode),
        "tag": tag,
    })
}

#[cfg(target_arch = "wasm32")]
mod ffi {
    #[link(wasm_import_module = "qing")]
    extern "C" {
        pub fn http(ptr: u32, len: u32) -> u64;
        pub fn http_start(ptr: u32, len: u32) -> u64;
    }
}

/// 同步联网：等到回来。最多二十秒。
pub fn http(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> Result<Reply> {
    #[cfg(target_arch = "wasm32")]
    {
        let req = request(method, url, headers, body, None);
        let s = serde_json::to_vec(&req)?;
        let packed = unsafe { ffi::http(s.as_ptr() as u32, s.len() as u32) };
        if packed == 0 {
            bail!("运行时没回");
        }
        let (p, n) = ((packed >> 32) as u32, (packed & 0xffff_ffff) as u32);
        let bytes = unsafe { Vec::from_raw_parts(p as *mut u8, n as usize, n as usize) };
        Reply::parse(&serde_json::from_slice(&bytes)?)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        test::clear_last();
        let r = qapp::host::http(method, url, headers, body)?;
        Ok(Reply {
            status: r.status,
            headers: test::take_last(),
            body: r.body,
        })
    }
}

/// 异步联网：马上回，做完来一个 `{kind: "http", tag, …}` 的事件。回 false 是没发出去。
pub fn http_start(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    tag: &str,
) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let req = request(method, url, headers, body, Some(tag));
        let s = serde_json::to_vec(&req).unwrap_or_default();
        unsafe { ffi::http_start(s.as_ptr() as u32, s.len() as u32) != 0 }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        test::clear_last();
        let id = qapp::host::http_start(method, url, headers, body, tag);
        if id == 0 {
            return false;
        }
        test::keep(id);
        true
    }
}

/// 开发机上的假联网：包着 qapp 的测试替身，多记响应头和发过的请求。
#[allow(dead_code)]
#[cfg(not(target_arch = "wasm32"))]
pub mod test {
    use super::*;
    use std::sync::Mutex;

    type Headers = Vec<(String, String)>;
    /// 最近一次回复的响应头。
    static LAST: Mutex<Headers> = Mutex::new(Vec::new());
    /// 异步请求的响应头：按请求的编号记。
    static BY_ID: Mutex<Vec<(u64, Headers)>> = Mutex::new(Vec::new());
    static LOG: Mutex<Vec<Value>> = Mutex::new(Vec::new());

    /// 装一个假的服务端：收到请求 `{method, url, headers, body_b64}`，回一个 [`Reply`]。
    /// 之后异步请求的结果用 `host::test::pump` 送进 app。
    pub fn set(f: impl Fn(&Value) -> Result<Reply> + Send + 'static) {
        LOG.lock().unwrap().clear();
        BY_ID.lock().unwrap().clear();
        qapp::host::test::set_http(move |req| {
            LOG.lock().unwrap().push(req.clone());
            let r = f(req)?;
            *LAST.lock().unwrap() = r.headers.clone();
            Ok(qapp::host::Response {
                status: r.status,
                body: r.body,
            })
        });
    }

    pub(super) fn clear_last() {
        LAST.lock().unwrap().clear();
    }

    pub(super) fn take_last() -> Headers {
        std::mem::take(&mut *LAST.lock().unwrap())
    }

    pub(super) fn keep(id: u64) {
        let h = take_last();
        BY_ID.lock().unwrap().push((id, h));
    }

    pub(super) fn headers_of(id: u64) -> Headers {
        let mut m = BY_ID.lock().unwrap();
        match m.iter().position(|(i, _)| *i == id) {
            Some(i) => m.remove(i).1,
            None => Vec::new(),
        }
    }

    /// 发过的请求。
    pub fn log() -> Vec<Value> {
        LOG.lock().unwrap().clone()
    }

    pub fn json_reply(v: Value) -> Reply {
        Reply {
            status: 200,
            headers: vec![],
            body: serde_json::to_vec(&v).unwrap(),
        }
    }
}
