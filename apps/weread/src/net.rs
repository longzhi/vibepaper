//! 联网。qapp 的 `host::http` 不给响应头，登录和续期要读 Set-Cookie，所以这里直接用运行时的导入函数。
//! 开发机上（测试里）走一个假的。

use anyhow::{bail, Result};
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
        Ok(Reply {
            status: v["status"].as_u64().unwrap_or(0) as u16,
            headers: v["headers"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|h| {
                            Some((h[0].as_str()?.to_string(), h[1].as_str()?.to_string()))
                        })
                        .collect()
                })
                .unwrap_or_default(),
            body: v["body_b64"]
                .as_str()
                .and_then(qtypes::card::base64_decode)
                .unwrap_or_default(),
        })
    }
}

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
    let req = request(method, url, headers, body, None);
    #[cfg(target_arch = "wasm32")]
    {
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
        test::call(&req)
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
    let req = request(method, url, headers, body, Some(tag));
    #[cfg(target_arch = "wasm32")]
    {
        let s = serde_json::to_vec(&req).unwrap_or_default();
        unsafe { ffi::http_start(s.as_ptr() as u32, s.len() as u32) != 0 }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        test::start(&req, tag)
    }
}

/// 开发机上的假联网。
#[allow(dead_code)]
#[cfg(not(target_arch = "wasm32"))]
pub mod test {
    use super::*;
    use std::sync::Mutex;

    type Fake = Box<dyn Fn(&Value) -> Result<Reply> + Send>;
    static FAKE: Mutex<Option<Fake>> = Mutex::new(None);
    static EVENTS: Mutex<Vec<Value>> = Mutex::new(Vec::new());
    static LOG: Mutex<Vec<Value>> = Mutex::new(Vec::new());

    /// 装一个假的服务端：收到请求 `{method, url, headers, body_b64}`，回一个 [`Reply`]。
    pub fn set(f: impl Fn(&Value) -> Result<Reply> + Send + 'static) {
        *FAKE.lock().unwrap() = Some(Box::new(f));
        EVENTS.lock().unwrap().clear();
        LOG.lock().unwrap().clear();
    }

    pub(super) fn call(req: &Value) -> Result<Reply> {
        LOG.lock().unwrap().push(req.clone());
        match FAKE.lock().unwrap().as_ref() {
            Some(f) => f(req),
            None => bail!("测试里没装假的联网"),
        }
    }

    pub(super) fn start(req: &Value, tag: &str) -> bool {
        let mut ev = match call(req) {
            Ok(r) => json!({
                "status": r.status,
                "headers": r.headers.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
                "body_b64": qtypes::card::base64_encode(&r.body),
            }),
            Err(e) => json!({ "error": e.to_string() }),
        };
        ev["kind"] = json!("http");
        ev["tag"] = json!(tag);
        EVENTS.lock().unwrap().push(ev);
        true
    }

    /// 异步请求攒下的结果。取走以后由测试送进 app。
    pub fn take_events() -> Vec<Value> {
        std::mem::take(&mut *EVENTS.lock().unwrap())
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
