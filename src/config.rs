// Configuration, persistence, URL helpers and output cleanup.
use crate::prompts;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

pub const POS_V: i32 = 3;
/// Bumped when a stored default has to be migrated (v2: timeout 60s -> 120s).
pub const TIMEOUT_V: i32 = 2;
pub const MAX_PROMPT_CHARS: usize = 20_000;

#[derive(Clone, Debug)]
pub struct Config {
    pub protocol: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub temperature: f64,
    pub send_temperature: bool,
    pub max_tokens: i64,
    /// How hard the model is allowed to think. "none" (default) turns hidden reasoning off:
    /// the same rewrite took 3-5s without it vs 67s / 14k reasoning tokens at the provider default.
    pub reasoning_effort: String,
    pub timeout: i64,
    pub style: String,
    /// System prompt per style id, in STYLE_ORDER.
    pub prompts: Vec<(String, String)>,
    pub hotkey: String,
    pub restrict: bool,
    pub allowlist: String,
    pub pos: Option<[i32; 2]>,
    pub follow: bool,
    pub theme: String,
    pub overlay_mode: String,
    pub stream_preview: bool,
    pub writeback: String,
    pub configured: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            protocol: "openai".into(),
            base_url: "https://api.openai.com/v1".into(),
            api_key: String::new(),
            model: String::new(),
            temperature: 0.6,
            send_temperature: true,
            max_tokens: 0,
            reasoning_effort: "none".into(),
            timeout: 120,
            style: "live".into(),
            prompts: prompts::default_styles(),
            hotkey: "ctrl+shift+x".into(),
            restrict: true,
            allowlist: "chatgpt.exe, codex.exe".into(),
            pos: None,
            follow: true,
            theme: "system".into(),
            overlay_mode: "auto".into(),
            stream_preview: true,
            writeback: "auto".into(),
            configured: false,
        }
    }
}

impl Config {
    /// Custom prompt for `sid`, falling back to the built-in default when blank/unknown.
    pub fn style_prompt(&self, sid: &str) -> &str {
        match self.prompts.iter().find(|(id, _)| id == sid).map(|(_, p)| p.trim()).filter(|p| !p.is_empty()) {
            Some(p) => p,
            None => prompts::style_prompt(sid),
        }
    }
    pub fn set_prompt(&mut self, sid: &str, prompt: &str) {
        if let Some((_, p)) = self.prompts.iter_mut().find(|(id, _)| id == sid) {
            *p = prompt.to_string();
        }
    }
    /// Trim and clamp editable fields before saving / using them.
    pub fn cleaned(mut self) -> Self {
        self.base_url = single(&self.base_url);
        self.api_key = clean_key(&self.api_key);
        self.model = single(&self.model);
        self.allowlist = single(&self.allowlist);
        self.temperature = if self.temperature.is_finite() { (self.temperature.clamp(0.0, 2.0) * 100.0).round() / 100.0 } else { 0.6 };
        self.max_tokens = self.max_tokens.clamp(0, 65536);
        self.reasoning_effort = clean_effort(&self.reasoning_effort).unwrap_or_else(|| "none".into());
        self.timeout = self.timeout.clamp(5, 600);
        self
    }
}

pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("xQcPrompt")
}
pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

// ---------------------------------------------------------------- sanitize
fn num(v: Option<&Value>) -> Option<f64> {
    let f = match v? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    f.is_finite().then_some(f)
}
fn int(v: Option<&Value>, default: i64) -> i64 {
    match v {
        Some(Value::Bool(b)) => *b as i64,
        _ => num(v).map(|f| f.clamp(i64::MIN as f64, i64::MAX as f64) as i64).unwrap_or(default),
    }
}
fn boolean(v: Option<&Value>, default: bool) -> bool {
    v.and_then(Value::as_bool).unwrap_or(default)
}
/// Single-line text: drop control characters and surrounding whitespace.
fn single(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string()
}

/// Coerce hand-edited / legacy JSON into a valid config. Never panics, never keeps NaN or absurd values.
pub fn sanitize(raw: &Value) -> Config {
    let mut c = Config::default();
    let Some(o) = raw.as_object() else { return c };
    let s = |k: &str| o.get(k).and_then(Value::as_str);
    if let Some(p) = s("protocol") {
        if p == "openai" || p == "anthropic" {
            c.protocol = p.to_string();
        }
    }
    if let Some(v) = s("base_url") {
        c.base_url = single(v);
    }
    if let Some(v) = s("api_key") {
        c.api_key = clean_key(v);
    }
    if let Some(v) = s("model") {
        c.model = single(v);
    }
    if let Some(v) = s("allowlist") {
        c.allowlist = single(v);
    }
    if let Some(t) = num(o.get("temperature")) {
        c.temperature = (t.clamp(0.0, 2.0) * 100.0).round() / 100.0;
    }
    c.send_temperature = boolean(o.get("send_temperature"), c.send_temperature);
    c.max_tokens = int(o.get("max_tokens"), c.max_tokens).clamp(0, 65536);
    if let Some(v) = s("reasoning_effort") {
        c.reasoning_effort = clean_effort(v).unwrap_or_else(|| "none".into());
    }
    let mut timeout = int(o.get("timeout"), c.timeout).clamp(5, 600);
    // Pre-v2 configs only ever stored the old 60s default; nobody picked 60 on purpose.
    if int(o.get("timeout_v"), 0) < TIMEOUT_V as i64 && timeout == 60 {
        timeout = 120;
    }
    c.timeout = timeout;
    if let Some(h) = s("hotkey") {
        if h == "ctrl+shift+x" || h == "ctrl+shift+f9" || h == "none" {
            c.hotkey = h.to_string();
        }
    }
    c.restrict = boolean(o.get("restrict"), c.restrict);
    if let Some(theme @ ("light" | "dark" | "system")) = s("theme") {
        c.theme = theme.to_owned();
    }
    if let Some(mode @ ("auto" | "expanded" | "compact")) = s("overlay_mode") {
        c.overlay_mode = mode.to_owned();
    }
    if let Some(mode @ ("auto" | "preview" | "copy")) = s("writeback") {
        c.writeback = mode.to_owned();
    }
    c.stream_preview = boolean(o.get("stream_preview"), c.stream_preview);
    c.follow = boolean(o.get("follow"), c.follow);
    if int(o.get("pos_v"), 0) == POS_V as i64 {
        if let Some(a) = o.get("pos").and_then(Value::as_array).filter(|a| a.len() == 2) {
            let x = int(a.first(), 0).clamp(-100_000, 100_000) as i32;
            let y = int(a.get(1), 0).clamp(-100_000, 100_000) as i32;
            c.pos = Some([x, y]);
        }
    }
    c.configured = boolean(o.get("configured"), false);
    let rev = int(o.get("prompts_rev"), 0);
    if (9..=i64::from(prompts::PROMPTS_REV)).contains(&rev) {
        let styles = o.get("styles").and_then(Value::as_object);
        for sid in prompts::STYLE_ORDER {
            let p = styles.and_then(|m| m.get(sid)).and_then(|v| v.get("prompt")).and_then(Value::as_str).map(str::trim);
            if let Some(p) = p.filter(|p| !p.is_empty() && p.chars().count() <= MAX_PROMPT_CHARS) {
                if is_old_default(rev, sid, p) {
                    continue;
                }
                c.set_prompt(sid, p);
            }
        }
    }
    let raw_style = s("style").unwrap_or("live");
    let style = match raw_style {
        "xqc" | "pro" => "live",
        other => other,
    };
    if prompts::STYLE_ORDER.contains(&style) {
        c.style = style.to_string();
    }
    c
}

/// Normalize a reasoning-effort value for OpenAI-compatible APIs. `Some("")` means "leave it to the
/// provider", `Some("none"|"low"|"medium"|"high")` is what gets sent, `None` means the value is unknown.
pub fn clean_effort(value: &str) -> Option<String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "none" | "off" => Some("none".into()),
        "minimal" => Some("low".into()),
        "low" | "medium" | "high" => Some(value.trim().to_ascii_lowercase()),
        "" | "default" | "auto" => Some(String::new()),
        _ => None,
    }
}

/// Keys, prompts and URLs are kept in memory only as cleaned values: no CR/LF header injection.
pub fn clean_key(value: &str) -> String {
    let k: String = value.chars().filter(|c| !c.is_control()).collect();
    let k = k.trim();
    match k.get(..7) {
        Some(head) if head.eq_ignore_ascii_case("bearer ") => k[7..].trim().to_string(),
        _ => k.to_string(),
    }
}

pub fn load_config() -> Config {
    let path = config_path();
    let Ok(text) = fs::read_to_string(&path) else { return Config::default() };
    match serde_json::from_str::<Value>(&text) {
        Ok(v) => sanitize(&v),
        Err(_) => {
            // Keep the corrupt file for the user instead of silently overwriting it later.
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let _ = fs::rename(&path, config_dir().join(format!("config.json.bad-{stamp}")));
            Config::default()
        }
    }
}

pub fn config_to_json(c: &Config) -> Value {
    let mut styles = serde_json::Map::new();
    for sid in prompts::STYLE_ORDER {
        styles.insert(sid.to_string(), json!({"name": prompts::style_name(sid), "prompt": c.style_prompt(sid)}));
    }
    json!({
        "protocol": c.protocol,
        "base_url": c.base_url,
        "api_key": c.api_key,
        "model": c.model,
        "temperature": c.temperature,
        "send_temperature": c.send_temperature,
        "max_tokens": c.max_tokens,
        "reasoning_effort": c.reasoning_effort,
        "timeout": c.timeout,
        "timeout_v": TIMEOUT_V,
        "style": c.style,
        "styles": styles,
        "hotkey": c.hotkey,
        "restrict": c.restrict,
        "allowlist": c.allowlist,
        "pos": c.pos.map(|p| json!([p[0], p[1]])),
        "pos_v": POS_V,
        "follow": c.follow,
        "theme": c.theme,
        "overlay_mode": c.overlay_mode,
        "stream_preview": c.stream_preview,
        "writeback": c.writeback,
        "configured": c.configured,
        "prompts_rev": prompts::PROMPTS_REV,
    })
}

/// Atomic save: write a temp file, then rename over config.json.
pub fn save_config(cfg: &Config) -> std::io::Result<()> {
    let dir = config_dir();
    fs::create_dir_all(&dir)?;
    let path = dir.join("config.json");
    let tmp = dir.join("config.json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(&config_to_json(cfg)).unwrap_or_default())?;
    match fs::rename(&tmp, &path) {
        Ok(_) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

// ---------------------------------------------------------------- URLs
fn host_is_local(host: &str) -> bool {
    let h = host.trim_matches(|c| c == '[' || c == ']').to_ascii_lowercase();
    h == "localhost" || h == "0.0.0.0" || h.parse::<std::net::IpAddr>().map(|ip| ip.is_loopback()).unwrap_or(false)
}

/// Split `scheme://host[:port][/path][?query][#fragment]` into (scheme, host, port, path_and_query).
/// Rejects other schemes, whitespace in the authority and non-numeric/zero ports.
pub fn url_parts(url: &str) -> Option<(String, String, u16, String)> {
    let s = url.trim();
    let (scheme, rest) = s.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (auth, tail) = rest.split_at(end);
    let auth = auth.rsplit('@').next().unwrap_or(auth); // strip userinfo
    if auth.is_empty() || auth.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let default = if scheme == "https" { 443 } else { 80 };
    let port_of = |p: &str| -> Option<u16> {
        if p.is_empty() {
            Some(default)
        } else {
            p.parse::<u16>().ok().filter(|n| *n > 0)
        }
    };
    let (host, port) = if let Some(rest6) = auth.strip_prefix('[') {
        let (h6, after) = rest6.split_once(']')?;
        if h6.is_empty() {
            return None;
        }
        let port = match after.strip_prefix(':') {
            Some(p) => port_of(p)?,
            None if after.is_empty() => default,
            None => return None,
        };
        (format!("[{h6}]"), port)
    } else if let Some((h, p)) = auth.rsplit_once(':') {
        if h.is_empty() {
            return None;
        }
        (h.to_string(), port_of(p)?)
    } else {
        (auth.to_string(), default)
    };
    let mut pq = tail.to_string();
    if let Some(i) = pq.find('#') {
        pq.truncate(i);
    }
    if pq.is_empty() {
        pq.push('/');
    } else if !pq.starts_with('/') {
        pq.insert(0, '/');
    }
    Some((scheme, host, port, pq))
}

/// Give a bare host a scheme: loopback/LAN hosts default to http://, everything else https://.
pub fn normalize_base(base: &str) -> String {
    let b = base.trim();
    let lower = b.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return b.to_string();
    }
    let local = url_parts(&format!("http://{b}")).map(|(_, h, _, _)| host_is_local(&h)).unwrap_or(false);
    if local { format!("http://{b}") } else { format!("https://{b}") }
}

/// True only for genuine loopback / LAN hosts (never "localhost.evil.com"). Accepts scheme-less bases.
pub fn is_local_url(base: &str) -> bool {
    let b = base.trim();
    if b.is_empty() {
        return false;
    }
    url_parts(&normalize_base(b)).map(|(_, h, _, _)| host_is_local(&h)).unwrap_or(false)
}

fn split_query(pathq: &str) -> (String, Option<String>) {
    match pathq.split_once('?') {
        Some((p, q)) => (p.trim_end_matches('/').to_string(), (!q.is_empty()).then(|| q.to_string())),
        None => (pathq.trim_end_matches('/').to_string(), None),
    }
}

fn join_url(scheme: &str, host: &str, port: u16, path: &str, query: Option<&str>) -> String {
    let default = if scheme == "https" { 443 } else { 80 };
    let auth = if port == default { host.to_string() } else { format!("{host}:{port}") };
    match query {
        Some(q) => format!("{scheme}://{auth}{path}?{q}"),
        None => format!("{scheme}://{auth}{path}"),
    }
}

const EMPTY_URL: &str = "API 地址为空，请在设置里填写";

pub fn build_url(protocol: &str, base_url: &str) -> Result<String, String> {
    if base_url.trim().is_empty() {
        return Err(EMPTY_URL.into());
    }
    let (scheme, host, port, pathq) = url_parts(&normalize_base(base_url)).ok_or_else(|| format!("API 地址无效：{}", base_url.trim()))?;
    let (mut path, query) = split_query(&pathq);
    let anthropic = protocol == "anthropic";
    let done = if anthropic { path.ends_with("/messages") } else { path.ends_with("/chat/completions") };
    if !done {
        if anthropic {
            path.push_str(if path.ends_with("/v1") { "/messages" } else { "/v1/messages" });
        } else {
            path.push_str(if path.is_empty() { "/v1/chat/completions" } else { "/chat/completions" });
        }
    }
    Ok(join_url(&scheme, &host, port, &path, query.as_deref()))
}

pub fn models_url(protocol: &str, base_url: &str) -> Result<String, String> {
    if base_url.trim().is_empty() {
        return Err(EMPTY_URL.into());
    }
    let (scheme, host, port, pathq) = url_parts(&normalize_base(base_url)).ok_or_else(|| format!("API 地址无效：{}", base_url.trim()))?;
    let (path0, query) = split_query(&pathq);
    let path = if path0.ends_with("/models") {
        path0
    } else if protocol == "anthropic" && !path0.is_empty() && !path0.ends_with("/v1") {
        format!("{path0}/v1/models")
    } else if path0.is_empty() {
        "/v1/models".to_string()
    } else {
        format!("{path0}/models")
    };
    Ok(join_url(&scheme, &host, port, &path, query.as_deref()))
}

// v9 through v14 saved built-ins and user edits together. Match the two original texts by FNV-1a
// fingerprint so an upgrade preserves edited prompts without embedding the old templates.
fn is_old_default(rev: i64, sid: &str, text: &str) -> bool {
    let expected = match (rev, sid) {
        (9, "live") => 0x8c56b1eff3458c7a,
        (9, "rage") => 0xad10a3990409f942,
        (10, "live") => 0x6c785c94a106c65d,
        (10, "rage") => 0x0f9419add824389c,
        (14, "live") => 0x0398b2745173bb2e,
        (13, "live") => 0x38118b65ad2ad6f7,
        (12, "live") => 0x7aece7f1a6f3c5f6,
        (11, "live") => 0xc7aa99b5a22798e4,
        (14, "rage") => 0x8db4d984999b3045,
        (13, "rage") => 0x05377ee9cb2d6184,
        (12, "rage") => 0x73003fc3845d48b2,
        (11, "rage") => 0x19dff46a5cc5d6df,
        _ => return false,
    };
    let hash = text.replace("\r\n", "\n").bytes().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    hash == expected
}

/// Clean model output: trim, strip a BOM and an outer ``` fence wrapping the whole answer.
pub fn clean_output(text: &str) -> String {
    let mut t = text.trim().trim_start_matches('\u{feff}').trim();
    if t.starts_with("```") && t.ends_with("```") && t.matches("```").count() == 2 {
        let body = &t[3..t.len() - 3];
        t = match body.find('\n') {
            Some(i) => &body[i + 1..],
            None => body,
        };
    }
    t.trim().to_string()
}

pub fn hotkey_label(name: &str) -> &'static str {
    match name {
        "ctrl+shift+x" => "Ctrl + Shift + X",
        "ctrl+shift+f9" => "Ctrl + Shift + F9",
        _ => "未启用",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn legacy_style_and_prompts_migrate() {
        let raw = json!({"style": "pro", "prompts_rev": 2, "styles": {"xqc": {"prompt": "OLD"}, "pro": {"prompt": "OLD2"}}, "configured": true, "pos": [1, 2], "pos_v": 2});
        let c = sanitize(&raw);
        assert_eq!(c.style, "live");
        assert_eq!(c.style_prompt("live"), prompts::style_prompt("live"));
        assert!(c.pos.is_none(), "stale position must be dropped");
        assert_eq!(sanitize(&json!({"style": "nonsense"})).style, "live");
    }

    #[test]
    fn custom_prompts_survive_v9_upgrade() {
        let raw = json!({"prompts_rev": prompts::PROMPTS_REV, "styles": {"live": {"prompt": "MINE"}}});
        assert_eq!(sanitize(&raw).style_prompt("live"), "MINE");
        for rev in [9, 10, 11, 12, 13, 14] {
            let old = json!({"prompts_rev": rev, "styles": {"live": {"prompt": "OLD MINE"}}});
            assert_eq!(sanitize(&old).style_prompt("live"), "OLD MINE");
        }
    }

    #[test]
    fn sanitize_rejects_garbage_numbers_and_control_chars() {
        let raw = json!({"temperature": "NaN", "timeout": "1e999", "max_tokens": -5, "pos": [99999999999999i64, "12"], "pos_v": POS_V,
                         "api_key": "Bearer  sk-ab\r\nX-Evil: 1", "model": " m\n", "style": "rage", "temperature2": 1});
        let c = sanitize(&raw);
        assert_eq!(c.temperature, 0.6);
        assert_eq!(c.timeout, 120, "non-finite timeout falls back to the default");
        assert_eq!(c.reasoning_effort, "none", "missing effort falls back to the fast default");
        assert_eq!(c.max_tokens, 0);
        assert_eq!(c.pos, Some([100_000, 12]));
        assert_eq!(c.api_key, "sk-abX-Evil: 1");
        assert_eq!(c.model, "m");
        assert_eq!(c.style, "rage");
        assert_eq!(sanitize(&json!({"temperature": null, "timeout": null})).timeout, 120);
        assert_eq!(sanitize(&json!({"timeout": 60})).timeout, 120, "old 60s default migrates to 120");
        assert_eq!(sanitize(&json!({"timeout": 60, "timeout_v": TIMEOUT_V})).timeout, 60, "explicit new choice is kept");
        assert_eq!(sanitize(&json!({"timeout": 45})).timeout, 45);
        assert_eq!(sanitize(&json!({"reasoning_effort": "HIGH"})).reasoning_effort, "high");
        assert_eq!(sanitize(&json!({"reasoning_effort": "default"})).reasoning_effort, "");
        assert_eq!(sanitize(&json!({"reasoning_effort": "turbo"})).reasoning_effort, "none");
        assert_eq!(sanitize(&json!({"reasoning_effort": "off"})).reasoning_effort, "none");
        assert_eq!(sanitize(&json!({"reasoning_effort": "minimal"})).reasoning_effort, "low");
        assert_eq!(Config::default().cleaned().reasoning_effort, "none");
        assert!(config_to_json(&c)["temperature"].is_number());
        let _ = sanitize(&json!("not an object"));
        let _ = sanitize(&json!({"temperature": f64::INFINITY}));
    }

    #[test]
    fn clean_key_strips_bearer_and_controls() {
        assert_eq!(clean_key("  Bearer   sk-123 \n"), "sk-123");
        assert_eq!(clean_key("bearer sk-9"), "sk-9");
        assert_eq!(clean_key("sk-1\r\nEvil: x"), "sk-1Evil: x");
        assert_eq!(clean_key("密钥"), "密钥");
        assert_eq!(clean_key(""), "");
    }

    #[test]
    fn local_urls_and_schemes() {
        assert!(is_local_url("http://127.0.0.1:3425/v1"));
        assert!(is_local_url("127.0.0.1:3425/v1"), "scheme-less loopback");
        assert!(is_local_url("localhost:11434/v1"));
        assert!(is_local_url("http://[::1]:3425/v1"));
        assert!(!is_local_url("http://localhost.evil.com/v1"));
        assert!(!is_local_url("https://api.openai.com/v1"));
        assert!(!is_local_url(""));
        assert_eq!(normalize_base("127.0.0.1:3425/v1"), "http://127.0.0.1:3425/v1");
        assert_eq!(normalize_base("api.example.com/v1"), "https://api.example.com/v1");
    }

    #[test]
    fn urls_match_expected_endpoints() {
        assert_eq!(build_url("openai", "http://127.0.0.1:3425/v1").unwrap(), "http://127.0.0.1:3425/v1/chat/completions");
        assert_eq!(build_url("openai", "127.0.0.1:3425/v1").unwrap(), "http://127.0.0.1:3425/v1/chat/completions");
        assert_eq!(build_url("openai", "http://127.0.0.1:3425").unwrap(), "http://127.0.0.1:3425/v1/chat/completions");
        assert_eq!(build_url("openai", "https://api.example.com/v1/chat/completions").unwrap(), "https://api.example.com/v1/chat/completions");
        assert_eq!(build_url("openai", "https://api.example.com/openai/v1/").unwrap(), "https://api.example.com/openai/v1/chat/completions");
        assert_eq!(build_url("anthropic", "https://api.anthropic.com").unwrap(), "https://api.anthropic.com/v1/messages");
        assert_eq!(build_url("anthropic", "https://api.anthropic.com/v1").unwrap(), "https://api.anthropic.com/v1/messages");
        assert_eq!(models_url("openai", "http://127.0.0.1:3425/v1").unwrap(), "http://127.0.0.1:3425/v1/models");
        assert_eq!(models_url("anthropic", "https://api.anthropic.com/v1").unwrap(), "https://api.anthropic.com/v1/models");
        assert_eq!(models_url("openai", "httpbin.org/v1").unwrap(), "https://httpbin.org/v1/models");
        assert_eq!(build_url("openai", "http://127.0.0.1:3425?key=1").unwrap(), "http://127.0.0.1:3425/v1/chat/completions?key=1");
        assert_eq!(build_url("openai", "http://127.0.0.1:3425/v1?key=1").unwrap(), "http://127.0.0.1:3425/v1/chat/completions?key=1");
        assert_eq!(url_parts("http://[::1]:8080/v1").unwrap(), ("http".into(), "[::1]".into(), 8080, "/v1".into()));
        assert_eq!(url_parts("https://u:p@Host:443/").unwrap(), ("https".into(), "Host".into(), 443, "/".into()));
    }

    #[test]
    fn url_parts_rejects_malformed_input() {
        for bad in ["ftp://x/", "http://", "http://host:0/", "http://host:abc/", "http://ho st/", "http://[::1/", "http://:80/", "nonsense"] {
            assert!(url_parts(bad).is_none(), "{bad} must be rejected");
        }
        assert!(build_url("openai", "   ").is_err());
        assert!(build_url("openai", "http://host:99999/v1").is_err());
        assert_eq!(build_url("openai", "http://host/v1#frag").unwrap(), "http://host/v1/chat/completions");
    }

    #[test]
    fn clean_output_strips_fence_and_bom() {
        assert_eq!(clean_output("```text\nhello\n```"), "hello");
        assert_eq!(clean_output("\u{feff}  plain  "), "plain");
        assert_eq!(clean_output("```\nline1\nline2\n```"), "line1\nline2");
        assert_eq!(clean_output("a ```b``` c"), "a ```b``` c");
    }

    #[test]
    fn disabled_hotkey_label() {
        assert_eq!(hotkey_label("none"), "未启用");
    }
}
