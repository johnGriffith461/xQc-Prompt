// Minimal WinHTTP client for OpenAI-compatible and Anthropic APIs. No background traffic.
use crate::config as core;
use serde_json::{json, Value};
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

type Handle = *mut c_void;
const MAX_BODY: usize = 4 * 1024 * 1024;
pub const USER_AGENT: &str = concat!("xQcPrompt/", env!("CARGO_PKG_VERSION"));

#[link(name = "winhttp")]
extern "system" {
    fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> Handle;
    fn WinHttpConnect(session: Handle, host: *const u16, port: u16, reserved: u32) -> Handle;
    fn WinHttpOpenRequest(connect: Handle, verb: *const u16, object: *const u16, version: *const u16, referrer: *const u16, accept: *const *const u16, flags: u32) -> Handle;
    fn WinHttpSetTimeouts(h: Handle, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
    fn WinHttpSetOption(h: Handle, option: u32, buffer: *const c_void, len: u32) -> i32;
    fn WinHttpAddRequestHeaders(h: Handle, headers: *const u16, len: u32, modifiers: u32) -> i32;
    fn WinHttpSendRequest(h: Handle, headers: *const u16, headers_len: u32, optional: *const c_void, optional_len: u32, total_len: u32, context: usize) -> i32;
    fn WinHttpReceiveResponse(h: Handle, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(h: Handle, info_level: u32, name: *const u16, buffer: *mut c_void, len: *mut u32, index: *mut u32) -> i32;
    fn WinHttpQueryDataAvailable(h: Handle, available: *mut u32) -> i32;
    fn WinHttpReadData(h: Handle, buffer: *mut c_void, to_read: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(h: Handle) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetLastError() -> u32;
}

const ACCESS_NO_PROXY: u32 = 1;
const ACCESS_AUTOMATIC_PROXY: u32 = 4;
const FLAG_SECURE: u32 = 0x0080_0000;
const OPTION_DISABLE_FEATURE: u32 = 18;
const DISABLE_REDIRECTS: u32 = 2;
const QUERY_STATUS_CODE: u32 = 19 | 0x2000_0000;
const QUERY_LOCATION: u32 = 33;
const ADDREQ_FLAG_ADD_REPLACE: u32 = 0xA000_0000;

struct HandleGuard(Handle);
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

/// Cancellation handle for one request. Clone it and keep it next to the request state; call
/// `cancel()` from another thread to abort the request.
///
/// WinHTTP does not support closing a synchronous request handle from another thread while the
/// request is in flight (the call would race with the handle being freed), so the request handle
/// is only ever closed by the thread that created it. The cancellation is therefore applied
/// cooperatively between I/O operations:
///
/// * before the request is sent,
/// * between the chunks of a streamed response (this is the long-running case, a model streams
///   its answer in many small chunks, so a cancellation lands within one chunk),
/// * before a redirect is followed.
///
/// While the request is blocked inside a single WinHTTP call - most importantly while waiting for
/// the response headers of a server that has not answered yet - the cancellation is not observed
/// until that call returns. The caller should treat the request as "stopping" rather than as
/// instantly aborted.
#[derive(Clone)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self { flag: Arc::new(AtomicBool::new(false)) }
    }
    /// Ask the request to stop. The request stops at the next I/O boundary and no further bytes
    /// are read.
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

/// Error text used when a request was aborted by the user.
pub const CANCELLED_MSG: &str = "已取消";

fn cancelled(cancel: Option<&CancelToken>) -> bool {
    cancel.map(|c| c.is_cancelled()).unwrap_or(false)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
fn win_err(code: u32) -> &'static str {
    match code {
        12002 | 12030 | 12031 | 12152 | 12156 => "请求超时或被中断",
        12007 | 12006 => "无法解析域名/地址",
        12029 => "无法连接服务器（服务未启动或端口不对）",
        12005 => "API 地址无效",
        12004 => "连接数超限",
        _ => "网络错误",
    }
}
fn fail(what: &str) -> String {
    let e = unsafe { GetLastError() };
    format!("{what}：{}（{e}）", win_err(e))
}

struct RawResponse {
    status: u32,
    body: Vec<u8>,
    location: Option<String>,
}

fn send_raw(url: &str, method: &str, headers_extra: &str, body: Option<&[u8]>, timeout_s: f64, cancel: Option<&CancelToken>, on_data: &mut dyn FnMut(&[u8])) -> Result<RawResponse, String> {
    let (scheme, host, port, pathq) = core::url_parts(url).ok_or_else(|| format!("API 地址无效：{url}"))?;
    let https = scheme == "https";
    let access = if core::is_local_url(url) { ACCESS_NO_PROXY } else { ACCESS_AUTOMATIC_PROXY };
    let agent = wide(&format!("{USER_AGENT}/WinHTTP"));
    let session = unsafe { WinHttpOpen(agent.as_ptr(), access, ptr::null(), ptr::null(), 0) };
    if session.is_null() {
        return Err(fail("HTTP 初始化失败"));
    }
    let _sess = HandleGuard(session);
    let timeout_ms = (timeout_s * 1000.0).clamp(1000.0, 600_000.0) as i32;
    unsafe { WinHttpSetTimeouts(session, timeout_ms.min(30_000), timeout_ms, timeout_ms, timeout_ms) };
    let whost = wide(&host.to_ascii_lowercase());
    let connect = unsafe { WinHttpConnect(session, whost.as_ptr(), port, 0) };
    if connect.is_null() {
        return Err(fail(&format!("无法连接 {host}")));
    }
    let _conn = HandleGuard(connect);
    let (verb, object) = (wide(method), wide(&pathq));
    let flags = if https { FLAG_SECURE } else { 0 };
    let req = unsafe { WinHttpOpenRequest(connect, verb.as_ptr(), object.as_ptr(), ptr::null(), ptr::null(), ptr::null(), flags) };
    if req.is_null() {
        return Err(fail("HTTP 请求创建失败"));
    }
    // The request handle stays owned by this thread for the whole call: WinHTTP forbids closing a
    // synchronous request handle from another thread while the request is in flight, so a
    // cancellation is applied between operations instead of by closing the handle.
    let _req = HandleGuard(req);
    if cancelled(cancel) {
        return Err(CANCELLED_MSG.into());
    }
    unsafe { WinHttpSetOption(req, OPTION_DISABLE_FEATURE, &DISABLE_REDIRECTS as *const u32 as *const c_void, 4) };
    if !headers_extra.is_empty() {
        let wh = wide(headers_extra);
        unsafe { WinHttpAddRequestHeaders(req, wh.as_ptr(), (wh.len() - 1) as u32, ADDREQ_FLAG_ADD_REPLACE) };
    }
    let (ptr_body, len_body) = match body {
        Some(b) => (b.as_ptr() as *const c_void, b.len() as u32),
        None => (ptr::null(), 0),
    };
    if unsafe { WinHttpSendRequest(req, ptr::null(), 0, ptr_body, len_body, len_body, 0) } == 0 {
        if cancelled(cancel) {
            return Err(CANCELLED_MSG.into());
        }
        return Err(fail("发送请求失败"));
    }
    if unsafe { WinHttpReceiveResponse(req, ptr::null_mut()) } == 0 {
        if cancelled(cancel) {
            return Err(CANCELLED_MSG.into());
        }
        return Err(fail("等待响应失败"));
    }
    let mut status: u32 = 0;
    let mut slen = 4u32;
    if unsafe { WinHttpQueryHeaders(req, QUERY_STATUS_CODE, ptr::null(), &mut status as *mut u32 as *mut c_void, &mut slen, ptr::null_mut()) } == 0 {
        if cancelled(cancel) {
            return Err(CANCELLED_MSG.into());
        }
        return Err(fail("读取状态码失败"));
    }
    let mut location = None;
    if (300..400).contains(&status) {
        let mut buf = vec![0u16; 2048];
        let mut blen = (buf.len() * 2) as u32;
        if unsafe { WinHttpQueryHeaders(req, QUERY_LOCATION, ptr::null(), buf.as_mut_ptr() as *mut c_void, &mut blen, ptr::null_mut()) } != 0 {
            let n = (blen as usize / 2).min(buf.len());
            let end = buf[..n].iter().position(|&c| c == 0).unwrap_or(n);
            location = Some(String::from_utf16_lossy(&buf[..end]));
        }
    }
    let mut out = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        if cancelled(cancel) {
            return Err(CANCELLED_MSG.into());
        }
        let mut avail: u32 = 0;
        if unsafe { WinHttpQueryDataAvailable(req, &mut avail) } == 0 {
            if cancelled(cancel) {
                return Err(CANCELLED_MSG.into());
            }
            return Err(fail("读取响应失败"));
        }
        if avail == 0 {
            break;
        }
        let mut got: u32 = 0;
        let want = avail.min(chunk.len() as u32);
        if unsafe { WinHttpReadData(req, chunk.as_mut_ptr() as *mut c_void, want, &mut got) } == 0 {
            if cancelled(cancel) {
                return Err(CANCELLED_MSG.into());
            }
            return Err(fail("读取响应失败"));
        }
        if got == 0 {
            break;
        }
        let data = &chunk[..got as usize];
        if out.len() + data.len() > MAX_BODY {
            return Err("接口响应过大（超过 4 MB），已中止".into());
        }
        out.extend_from_slice(data);
        on_data(data);
    }
    Ok(RawResponse { status, body: out, location })
}

/// Resolve a Location header against the request URL. Returns None for unusable values.
fn resolve_location(base: &str, loc: &str) -> Option<String> {
    let loc = loc.trim();
    if loc.starts_with("http://") || loc.starts_with("https://") {
        return Some(loc.to_string());
    }
    let (scheme, host, port, pathq) = core::url_parts(base)?;
    let default = if scheme == "https" { 443 } else { 80 };
    let auth = if port == default { host } else { format!("{host}:{port}") };
    let path = pathq.split('?').next().unwrap_or("/");
    if let Some(rest) = loc.strip_prefix("//") {
        Some(format!("{scheme}://{rest}"))
    } else if loc.starts_with('/') {
        Some(format!("{scheme}://{auth}{loc}"))
    } else if loc.starts_with('?') {
        Some(format!("{scheme}://{auth}{path}{loc}"))
    } else if loc.is_empty() {
        None
    } else {
        let dir = path.rfind('/').map(|i| &path[..=i]).unwrap_or("/");
        Some(format!("{scheme}://{auth}{dir}{loc}"))
    }
}

/// HTTP request with conservative redirects: only same-host, same-port 307/308, never https -> http.
fn http_request_stream(url: &str, method: &str, headers_extra: &str, body: Option<&[u8]>, timeout_s: f64, cancel: Option<&CancelToken>, on_data: &mut dyn FnMut(&[u8])) -> Result<RawResponse, String> {
    let mut current = url.to_string();
    for _ in 0..3 {
        let resp = send_raw(&current, method, headers_extra, body, timeout_s, cancel, &mut *on_data)?;
        if !matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
            return Ok(resp);
        }
        let next = resolve_location(&current, resp.location.as_deref().unwrap_or(""));
        let allowed = match (core::url_parts(&current), next.as_deref().and_then(core::url_parts)) {
            (Some((sa, ha, pa, _)), Some((sb, hb, pb, _))) => {
                ha.eq_ignore_ascii_case(&hb) && pa == pb && (resp.status == 307 || resp.status == 308) && !(sa == "https" && sb != "https")
            }
            _ => false,
        };
        match (allowed, next) {
            (true, Some(n)) => current = n,
            _ => return Err(format!("HTTP {}：接口返回了被拒绝的重定向，请把 API 地址改成最终地址", resp.status)),
        }
    }
    Err("重定向次数过多，已中止".into())
}

fn http_request(url: &str, method: &str, headers_extra: &str, body: Option<&[u8]>, timeout_s: f64, cancel: Option<&CancelToken>) -> Result<RawResponse, String> {
    let mut noop = |_: &[u8]| {};
    http_request_stream(url, method, headers_extra, body, timeout_s, cancel, &mut noop)
}

pub fn extract_error(body: &str) -> String {
    let squash = |s: &str, n: usize| s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(n).collect::<String>();
    let Ok(obj) = serde_json::from_str::<Value>(body) else { return squash(body, 300) };
    if let Some(err) = obj.get("error") {
        if let Some(s) = err.as_str() {
            return s.chars().take(300).collect();
        }
        if err.is_object() {
            let msg = err.get("message").or_else(|| err.get("msg")).or_else(|| err.get("type")).and_then(Value::as_str).unwrap_or("");
            let code = err.get("code").or_else(|| err.get("type")).and_then(|v| v.as_str().map(str::to_string).or_else(|| v.as_i64().map(|n| n.to_string()))).unwrap_or_default();
            let text = match (msg.is_empty(), code.is_empty() || msg.contains(&code)) {
                (false, false) => format!("{msg}（{code}）"),
                (false, true) => msg.to_string(),
                (true, false) => code,
                (true, true) => err.to_string(),
            };
            return text.chars().take(400).collect();
        }
    }
    for key in ["message", "msg", "detail"] {
        if let Some(s) = obj.get(key).and_then(Value::as_str) {
            return s.chars().take(300).collect();
        }
    }
    body.chars().take(300).collect()
}

fn check_status(status: u32, body: &str, url: &str) -> Result<(), String> {
    if (200..300).contains(&status) {
        return Ok(());
    }
    let msg = extract_error(body);
    let msg = if msg.trim().is_empty() { "请求被拒绝".to_string() } else { msg };
    Err(match status {
        401 | 403 => format!("HTTP {status}：API Key 无效或没有权限（{msg}）"),
        404 => format!("HTTP 404：接口地址或模型名不对（{msg}）；当前请求地址 {url}"),
        429 => format!("HTTP 429：请求太频繁或额度不足（{msg}）"),
        _ => format!("HTTP {status}：{msg}"),
    })
}

/// Extract the assistant text from an OpenAI-compatible or Anthropic JSON response.
fn parse_content(protocol: &str, obj: &Value) -> Result<String, String> {
    if protocol == "anthropic" {
        return match obj.get("content") {
            Some(Value::Array(items)) => Ok(items
                .iter()
                .filter(|it| it.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|it| it.get("text").and_then(Value::as_str))
                .collect()),
            Some(Value::String(s)) => Ok(s.clone()),
            _ => Err("响应格式异常：没有 content".into()),
        };
    }
    let choice = obj.get("choices").and_then(|v| v.get(0)).ok_or("响应格式异常：没有 choices")?;
    Ok(match choice.get("message").and_then(|m| m.get("content")) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .filter(|p| matches!(p.get("type").and_then(Value::as_str), None | Some("text") | Some("output_text")))
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect(),
        _ => choice.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
    })
}

fn headers_for(protocol: &str, key: &str, json_body: bool, stream: bool) -> String {
    let mut h = String::from(if stream { "Accept: text/event-stream\r\n" } else { "Accept: application/json\r\n" });
    h.push_str(&format!("User-Agent: {USER_AGENT}\r\n"));
    if json_body {
        h.insert_str(0, "Content-Type: application/json\r\n");
    }
    if protocol == "anthropic" {
        h.push_str("anthropic-version: 2023-06-01\r\n");
        if !key.is_empty() {
            h.push_str(&format!("x-api-key: {key}\r\n"));
        }
    } else if !key.is_empty() {
        h.push_str(&format!("Authorization: Bearer {key}\r\n"));
    }
    h
}

pub struct RewriteArgs {
    pub protocol: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub temperature: Option<f64>,
    pub max_tokens: i64,
    /// OpenAI-compatible `reasoning_effort`: "low"/"medium"/"high", or empty to omit the field.
    pub reasoning_effort: String,
    pub timeout: f64,
    pub system_prompt: String,
    pub user_text: String,
}

fn build_payload(protocol: &str, a: &RewriteArgs, effort: &str, stream: bool) -> Value {
    let mut p = if protocol == "anthropic" {
        let mut p = json!({
            "model": a.model.trim(),
            "max_tokens": if a.max_tokens > 0 { a.max_tokens } else { 2000 },
            "messages": [{"role": "user", "content": a.user_text}],
        });
        if !a.system_prompt.is_empty() {
            p["system"] = json!(a.system_prompt);
        }
        p
    } else {
        let mut p = json!({
            "model": a.model.trim(),
            "stream": stream,
            "messages": [
                {"role": "system", "content": a.system_prompt},
                {"role": "user", "content": a.user_text},
            ],
        });
        if a.max_tokens > 0 {
            p["max_tokens"] = json!(a.max_tokens);
        }
        // Provider default effort can burn 10k+ hidden reasoning tokens (67s for one rewrite);
        // low keeps the same quality in ~10% of the time. Anthropic has no such field.
        if !effort.is_empty() {
            p["reasoning_effort"] = json!(effort);
        }
        p
    };
    if let Some(t) = a.temperature {
        p["temperature"] = json!(t);
    }
    p
}

/// Append OpenAI string/part deltas or Anthropic text without an intermediate String.
fn push_delta(text: &mut String, v: &Value) -> bool {
    let before = text.len();
    match v.pointer("/choices/0/delta/content") {
        Some(Value::String(s)) => text.push_str(s),
        Some(Value::Array(items)) => {
            for part in items {
                if let Some(t) = part.get("text").and_then(Value::as_str) {
                    text.push_str(t);
                }
            }
        }
        _ => {}
    }
    if text.len() == before {
        if let Some(t) = v.pointer("/delta/text").and_then(Value::as_str) {
            text.push_str(t);
        }
    }
    text.len() != before
}

/// Incremental SSE parser. Tolerates arbitrary chunk boundaries and non-SSE bodies (a plain JSON
/// response leaves `saw_event == false` so the caller can parse it the normal way).
#[derive(Default)]
struct SseAcc {
    /// Bytes of a line that was cut off by a chunk boundary.
    pending: Vec<u8>,
    text: String,
    saw_event: bool,
    done: bool,
    error: Option<String>,
}

impl SseAcc {
    fn feed(&mut self, chunk: &[u8], on_text: &mut dyn FnMut(&str)) {
        for part in chunk.split_inclusive(|&b| b == b'\n') {
            if self.done { break; }
            if !part.ends_with(b"\n") {
                self.pending.extend_from_slice(part);
            } else if self.pending.is_empty() {
                self.handle_line(part, on_text);
            } else {
                let mut line = std::mem::take(&mut self.pending);
                line.extend_from_slice(part);
                self.handle_line(&line, on_text);
                line.clear();
                self.pending = line;
            }
        }
    }

    fn handle_line(&mut self, raw: &[u8], on_text: &mut dyn FnMut(&str)) {
        if self.done {
            return;
        }
        let line = String::from_utf8_lossy(raw);
        let Some(data) = line.trim().strip_prefix("data:") else { return };
        let data = data.trim();
        if data.is_empty() {
            return;
        }
        if data == "[DONE]" {
            self.done = true;
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else { return };
        self.saw_event = true;
        if v.get("error").map(|e| !e.is_null()).unwrap_or(false) {
            self.error = Some(extract_error(data));
            self.done = true;
            return;
        }
        if push_delta(&mut self.text, &v) {
            on_text(&self.text);
        }
    }

    /// Flush a trailing line that arrived without a final newline.
    fn finish(&mut self, on_text: &mut dyn FnMut(&str)) {
        if !self.pending.is_empty() && !self.done {
            let rest = std::mem::take(&mut self.pending);
            self.handle_line(&rest, on_text);
        }
    }
}

fn parse_response(protocol: &str, raw: &str) -> Result<String, String> {
    let obj: Value = serde_json::from_str(raw).map_err(|_| {
        let snip: String = raw.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
        format!("接口返回的不是 JSON：{}", if snip.is_empty() { "（空响应）" } else { &snip })
    })?;
    if obj.get("error").map(|e| !e.is_null()).unwrap_or(false) {
        return Err(extract_error(raw));
    }
    let out = core::clean_output(&parse_content(protocol, &obj)?);
    if out.is_empty() {
        return Err("模型返回了空内容，可换个模型或再试一次".into());
    }
    Ok(out)
}

fn request_rewrite(a: &RewriteArgs, stream: bool, cancel: Option<&CancelToken>, on_text: &mut dyn FnMut(&str)) -> Result<String, String> {
    if a.model.trim().is_empty() {
        return Err("还没有在设置里填写模型名称".into());
    }
    if a.user_text.trim().is_empty() {
        return Err("没有可改写的文本".into());
    }
    let protocol = if a.protocol == "anthropic" { "anthropic" } else { "openai" };
    // SSE is wired for the OpenAI-compatible shape; Anthropic keeps the plain JSON path.
    let use_stream = stream && protocol == "openai";
    let key = core::clean_key(&a.api_key);
    let url = core::build_url(protocol, &a.base_url)?;
    if !core::is_local_url(&url) && key.is_empty() {
        return Err("远程 API 需要填写 API Key".into());
    }
    let headers = headers_for(protocol, &key, true, use_stream);
    let mut effort = core::clean_effort(&a.reasoning_effort).unwrap_or_default();
    loop {
        if cancelled(cancel) {
            return Err(CANCELLED_MSG.into());
        }
        let body = serde_json::to_vec(&build_payload(protocol, a, &effort, use_stream)).map_err(|e| format!("参数错误：{e}"))?;
        let mut acc = SseAcc::default();
        let resp = if use_stream {
            http_request_stream(&url, "POST", &headers, Some(&body), a.timeout, cancel, &mut |chunk| acc.feed(chunk, on_text))?
        } else {
            http_request(&url, "POST", &headers, Some(&body), a.timeout, cancel)?
        };
        let raw = String::from_utf8_lossy(&resp.body);
        let raw = raw.trim_start_matches('\u{feff}');
        // Some gateways reject unknown fields with 400/422. Drop the field and retry once.
        if !(200..300).contains(&resp.status) {
            if !effort.is_empty() && matches!(resp.status, 400 | 422) && raw.to_ascii_lowercase().contains("reasoning") {
                crate::log_line(&format!("REQ rewrite reasoning_effort rejected (HTTP {}), retrying without it", resp.status));
                effort.clear();
                continue;
            }
            check_status(resp.status, raw, &url)?;
        }
        if use_stream {
            acc.finish(on_text);
            if let Some(e) = &acc.error {
                return Err(e.clone());
            }
            if acc.saw_event {
                let out = core::clean_output(&acc.text);
                if out.is_empty() {
                    return Err("模型返回了空内容，可换个模型或再试一次".into());
                }
                return Ok(out);
            }
        }
        return parse_response(protocol, raw);
    }
}

pub fn rewrite(a: &RewriteArgs) -> Result<String, String> {
    request_rewrite(a, false, None, &mut |_| {})
}

/// Streaming rewrite: `on_text` receives the accumulated text as it arrives, so the UI can show
/// the first characters seconds before the model finishes. Returns the final full text.
pub fn rewrite_streaming(a: &RewriteArgs, on_text: &mut dyn FnMut(&str)) -> Result<String, String> {
    request_rewrite(a, true, None, on_text)
}

/// Streaming rewrite that can be aborted with `cancel`.
/// `on_text` receives the accumulated text as it arrives. When the request is cancelled the error
/// is [`CANCELLED_MSG`]. The cancellation is observed between streamed chunks, so a streaming
/// answer stops promptly; a request that is still waiting for the response headers of a silent
/// server only stops once that wait ends.
pub fn rewrite_streaming_cancelable(a: &RewriteArgs, cancel: &CancelToken, on_text: &mut dyn FnMut(&str)) -> Result<String, String> {
    request_rewrite(a, true, Some(cancel), on_text)
}

/// True when the error is the result of a user cancellation rather than a real failure.
#[cfg(test)]
pub fn is_cancelled(err: &str) -> bool {
    err == CANCELLED_MSG
}

pub fn list_models(protocol: &str, base_url: &str, api_key: &str, timeout: f64) -> Result<Vec<String>, String> {
    let protocol = if protocol == "anthropic" { "anthropic" } else { "openai" };
    let url = core::models_url(protocol, base_url)?;
    let resp = http_request(&url, "GET", &headers_for(protocol, &core::clean_key(api_key), false, false), None, timeout, None)?;
    let raw = String::from_utf8_lossy(&resp.body);
    check_status(resp.status, &raw, &url)?;
    let obj: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|_| "模型列表响应不是 JSON".to_string())?;
    let arr = obj.get("data").and_then(Value::as_array).or_else(|| obj.get("models").and_then(Value::as_array)).cloned().unwrap_or_default();
    let mut out: Vec<String> = arr
        .iter()
        .filter_map(|it| it.get("id").or_else(|| it.get("name")).and_then(Value::as_str))
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect();
    out.sort();
    out.dedup();
    if out.is_empty() {
        return Err("接口没有返回可用模型".into());
    }
    Ok(out)
}

/// Minimal connectivity test used by settings (no max_tokens sent).
pub fn test_connection(protocol: &str, base_url: &str, api_key: &str, model: &str, effort: &str, timeout: f64) -> Result<(String, f64), String> {
    let started = std::time::Instant::now();
    let out = rewrite(&RewriteArgs {
        protocol: protocol.to_string(),
        base_url: base_url.to_string(),
        api_key: api_key.to_string(),
        model: model.to_string(),
        temperature: None,
        max_tokens: 0,
        reasoning_effort: effort.to_string(),
        timeout,
        system_prompt: "You are a connectivity test. Reply with exactly: OK".into(),
        user_text: "ping".into(),
    })?;
    Ok((out, started.elapsed().as_secs_f64()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_openai_and_anthropic_shapes() {
        assert_eq!(parse_content("openai", &json!({"choices":[{"message":{"content":"hi"}}]})).unwrap(), "hi");
        assert_eq!(parse_content("openai", &json!({"choices":[{"message":{"content":[{"type":"text","text":"a"},{"type":"image","x":1},{"text":"b"}]}}]})).unwrap(), "ab");
        assert_eq!(parse_content("openai", &json!({"choices":[{"text":"legacy"}]})).unwrap(), "legacy");
        assert!(parse_content("openai", &json!({"choices":[]})).is_err());
        assert_eq!(parse_content("anthropic", &json!({"content":[{"type":"text","text":"x"},{"type":"tool_use","text":"y"}]})).unwrap(), "x");
        assert!(parse_content("anthropic", &json!({"nope":1})).is_err());
    }

    #[test]
    fn extracts_readable_errors() {
        assert_eq!(extract_error(r#"{"error":{"message":"bad key","code":"invalid_api_key"}}"#), "bad key（invalid_api_key）");
        assert_eq!(extract_error(r#"{"error":"boom"}"#), "boom");
        assert_eq!(extract_error(r#"{"detail":"nope"}"#), "nope");
        assert_eq!(extract_error("  plain\n  text  "), "plain text");
        assert_eq!(check_status(429, r#"{"error":{"message":"slow down"}}"#, "u").unwrap_err(), "HTTP 429：请求太频繁或额度不足（slow down）");
        assert!(check_status(200, "", "u").is_ok());
    }

    #[test]
    fn redirect_resolution_and_policy() {
        assert_eq!(resolve_location("https://a.com/v1/chat/completions", "/v2/x").unwrap(), "https://a.com/v2/x");
        assert_eq!(resolve_location("https://a.com/v1/x", "next").unwrap(), "https://a.com/v1/next");
        assert_eq!(resolve_location("https://a.com/v1/chat/completions", "next").unwrap(), "https://a.com/v1/chat/next");
        assert_eq!(resolve_location("http://a.com:8080/v1/x", "https://b.com/y").unwrap(), "https://b.com/y");
        assert_eq!(resolve_location("https://a.com/v1/x?q=1", "?q=2").unwrap(), "https://a.com/v1/x?q=2");
        assert!(resolve_location("https://a.com/v1/x", "").is_none());
    }

    #[test]
    fn payload_carries_effort_only_for_openai() {
        let args = RewriteArgs {
            protocol: "openai".into(), base_url: "http://127.0.0.1:1/v1".into(), api_key: String::new(),
            model: " m ".into(), temperature: Some(0.6), max_tokens: 0, reasoning_effort: "low".into(),
            timeout: 5.0, system_prompt: "s".into(), user_text: "u".into(),
        };
        let openai = build_payload("openai", &args, "low", true);
        assert_eq!(openai["model"], "m");
        assert_eq!(openai["reasoning_effort"], "low");
        assert_eq!(openai["stream"], true);
        assert!(openai.get("max_tokens").is_none());
        assert!(build_payload("openai", &args, "", false).get("reasoning_effort").is_none());
        let anthropic = build_payload("anthropic", &RewriteArgs { protocol: "anthropic".into(), ..args }, "low", false);
        assert!(anthropic.get("reasoning_effort").is_none());
        assert_eq!(anthropic["max_tokens"], 2000);
    }

    #[test]
    fn sse_accumulator_handles_split_chunks_and_plain_json() {
        // OpenAI-style chunks split mid-line and mid-UTF-8: must reassemble losslessly.
        let mut acc = SseAcc::default();
        let mut seen: Vec<usize> = Vec::new();
        {
            let mut on = |t: &str| seen.push(t.chars().count());
            let sse = "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n\
                       data: {\"choices\":[{\"delta\":{\"content\":\"YO \"}}]}\n\n\
                       data: {\"choices\":[{\"delta\":{\"content\":\"CHAT!\"}}]}\n\n\
                       data: [DONE]\n\n";
            let bytes = sse.as_bytes();
            for i in 0..bytes.len() {
                acc.feed(&bytes[i..i + 1], &mut on);
            }
            acc.finish(&mut on);
        }
        assert_eq!(acc.text, "YO CHAT!");
        assert!(acc.saw_event && acc.done && acc.error.is_none());
        assert_eq!(seen, vec![3, 8]);
        // Anthropic-style delta and a plain JSON body (not SSE) must both behave.
        let mut ant = SseAcc::default();
        ant.feed(b"data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"hi\"}}\n\n", &mut |_| {});
        assert_eq!(ant.text, "hi");
        let mut plain = SseAcc::default();
        plain.feed(b"{\"choices\":[{\"message\":{\"content\":\"whole\"}}]}", &mut |_| {});
        plain.finish(&mut |_| {});
        assert!(!plain.saw_event, "plain JSON must fall through to parse_response");
        assert_eq!(parse_response("openai", "{\"choices\":[{\"message\":{\"content\":\"whole\"}}]}").unwrap(), "whole");
        // In-stream error object is surfaced.
        let mut err = SseAcc::default();
        err.feed(b"data: {\"error\":{\"message\":\"quota gone\"}}\n\n", &mut |_| {});
        err.finish(&mut |_| {});
        assert_eq!(err.error.as_deref(), Some("quota gone"));
    }

    #[test]
    fn cancel_token_stops_a_streamed_request_between_chunks() {
        // A local server that streams one SSE event every 300 ms; the cancellation has to land
        // between two chunks and end the request early instead of reading the whole stream.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().expect("accept");
            use std::io::{Read, Write};
            let mut buf = [0u8; 4096];
            let _ = sock.read(&mut buf);
            let head = b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";
            sock.write_all(head).expect("head");
            for i in 0..40 {
                let payload = format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"tok{i} \"}}}}]}}\n\n");
                let chunk = format!("{:x}\r\n{payload}\r\n", payload.len());
                if sock.write_all(chunk.as_bytes()).is_err() {
                    break;
                }
                let _ = sock.flush();
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
        });
        let args = RewriteArgs {
            protocol: "openai".into(),
            base_url: format!("http://127.0.0.1:{port}/v1"),
            api_key: String::new(),
            model: "test".into(),
            temperature: None,
            max_tokens: 100,
            reasoning_effort: String::new(),
            timeout: 30.0,
            system_prompt: "s".into(),
            user_text: "u".into(),
        };
        let cancel = CancelToken::new();
        let token = cancel.clone();
        let started = std::time::Instant::now();
        let worker = std::thread::spawn(move || rewrite_streaming_cancelable(&args, &token, &mut |_| {}));
        std::thread::sleep(std::time::Duration::from_millis(700));
        cancel.cancel();
        let res = worker.join().expect("join");
        let elapsed = started.elapsed();
        assert!(res.is_err(), "a cancelled request must not return a result");
        assert!(is_cancelled(res.as_ref().unwrap_err()), "the error must be the cancellation marker");
        // The stream would take ~4.8 s; the cancellation has to end it much earlier.
        assert!(elapsed < std::time::Duration::from_secs(3), "cancellation took too long: {elapsed:?}");
        drop(server);
    }
}
