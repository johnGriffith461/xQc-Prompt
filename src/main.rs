#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod config;
mod llm;
mod prompts;
mod ui;
mod voice;
mod win;

use std::path::PathBuf;

pub(crate) fn log_line(msg: &str) {
    let dir = config::config_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("rust.log");
    if std::fs::metadata(&path).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        let _ = std::fs::rename(&path, dir.join("rust.old.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::io::Write;
        let _ = writeln!(f, "{msg}");
    }
}

fn rewrite_args(cfg: &config::Config, text: String) -> (llm::RewriteArgs, Option<voice::Check>) {
    let sid = if prompts::STYLE_ORDER.contains(&cfg.style.as_str()) { cfg.style.as_str() } else { "live" };
    let (system, check) = voice::prepare(sid, cfg.style_prompt(sid), &text);
    let args = llm::RewriteArgs {
        protocol: cfg.protocol.clone(),
        base_url: cfg.base_url.clone(),
        api_key: cfg.api_key.clone(),
        model: cfg.model.clone(),
        temperature: cfg.send_temperature.then_some(cfg.temperature),
        max_tokens: cfg.max_tokens,
        reasoning_effort: cfg.reasoning_effort.clone(),
        timeout: cfg.timeout as f64,
        system_prompt: format!("{system}{}", prompts::PROMPT_SUFFIX),
        user_text: text,
    };
    (args, check)
}

fn main() {
    // Log panics to rust.log so a crash is diagnosable instead of a silent disappearance.
    std::panic::set_hook(Box::new(|info| log_line(&format!("PANIC: {info}"))));
    let args: Vec<String> = std::env::args().collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    // Dev-only: `--probe-rewrite [draft]` runs one streaming rewrite with the saved config and
    // prints first-token / total timings, so the real request path can be measured headlessly.
    if has("--probe-rewrite") {
        let draft = args.get(2).cloned().unwrap_or_else(|| "帮我给设置页加一个导出配置的按钮，不要改动现有界面布局。".into());
        let cfg = config::load_config().cleaned();
        let sid = &cfg.style;
        let (a, check) = rewrite_args(&cfg, draft);
        let t0 = std::time::Instant::now();
        let mut first: Option<f64> = None;
        let mut updates = 0usize;
        let res = llm::rewrite_streaming(&a, &mut |text| {
            updates += 1;
            if first.is_none() && !text.is_empty() {
                first = Some(t0.elapsed().as_secs_f64());
            }
        });
        let res = voice::checked(check, res);
        let total = t0.elapsed().as_secs_f64();
        let msg = match &res {
            Ok(s) => format!(
                "PROBE style={sid} effort={} first={:.2}s total={total:.2}s chunks={updates} chars={}",
                if cfg.reasoning_effort.is_empty() { "default" } else { &cfg.reasoning_effort },
                first.unwrap_or(-1.0),
                s.chars().count()
            ),
            Err(e) => format!("PROBE err={e} total={total:.2}s chunks={updates}"),
        };
        log_line(&msg);
        println!("{msg}");
        if let Ok(s) = res {
            println!("{s}");
        }
        return;
    }
    let selftest = has("--selftest");
    let smoke = std::env::var_os("XQCPROMPT_SMOKE").is_some();
    let shot_dir: Option<PathBuf> = args.iter().position(|a| a == "--shot").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    // Automated launches (hidden-desktop harness) use isolated profiles. They skip the legacy-build
    // check (smoke) and the single-instance check (selftest / shot) so they never touch the real copy.
    let no_legacy_check = selftest || shot_dir.is_some() || smoke;
    if !no_legacy_check && win::legacy_running() {
        win::message_box("检测到旧版 xQc 提示词助手还在运行。\n\n请右键屏幕上的旧悬浮按钮 → “退出”，然后再双击本程序，即可使用新版。", "xQc 提示词助手");
        return;
    }
    if !selftest && shot_dir.is_none() && win::already_running() {
        // A second launch means "where is the button?": wake the running instance and exit quietly.
        if win::signal_show() {
            return;
        }
        win::message_box("xQc 提示词助手已经在运行了：请看屏幕上的悬浮按钮，或右键它退出。", "xQc 提示词助手");
        return;
    }
    win::enable_dpi_awareness();
    let show_event = win::create_show_event();
    let mut cfg = config::load_config();
    if selftest || shot_dir.is_some() {
        cfg.configured = true;
    }
    let force_settings = has("--settings") || !cfg.configured;

    let opts = app::RunOpts {
        selftest,
        selftest_busy: std::env::var_os("XQCPROMPT_SELFTEST_BUSY").is_some(),
        open_settings: force_settings,
        shot_dir,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(app::BTN_TITLE)
            .with_minimize_button(false)
            .with_inner_size([28.0, 28.0])
            .with_icon(ui::window_icon())
            .with_decorations(false)
            .with_transparent(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(false)
            .with_visible(true),
        // vsync off: with vsync on the UI thread blocks in SwapBuffers, delaying the async
        // SetWindowPos requests posted by the follow ticker (pill lags the dragged window).
        // Idle still renders zero frames because egui sleeps until an input/repaint request.
        vsync: false,
        ..Default::default()
    };
    let started = std::time::Instant::now();
    log_line(&format!("START v{} pid={}", env!("CARGO_PKG_VERSION"), win::current_pid()));
    let result = eframe::run_native("xQc 提示词助手", options, Box::new(move |cc| {
        ui::install_fonts(&cc.egui_ctx);
        Ok(Box::new(app::App::new(cfg, opts, show_event, &cc.egui_ctx)))
    }));
    if let Err(e) = result {
        log_line(&format!("ERROR: {e}"));
        if selftest {
            std::process::exit(2);
        }
    }
    if selftest {
        log_line("SELFTEST OK");
    }
    if std::env::var_os("XQCPROMPT_FRAMES").is_some() {
        log_line(&format!("FRAMES {} uptime_ms={}", app::frames(), started.elapsed().as_millis()));
    }
}
