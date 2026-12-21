// Settings window: a narrow icon rail (five pages), a scrolling content column of grouped cards,
// an inline status banner for instant action feedback, and a pinned footer.
use super::brand::paint_sparkle;
use super::icons::NavIcon;
use super::theme::{mix, sb_font, tone as alpha, DANGER, INFO, OKC, palette};
use super::widgets::{self, Btn};
use crate::app::{lock, Shared, SettingsUi};
use crate::config::{self, Config};
use crate::llm;
use crate::prompts;
use eframe::egui::{
    self, Align, Align2, CursorIcon, Layout, Margin, Pos2, Rounding, Sense, Stroke, ViewportCommand, ViewportId,
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const NAV_W: f32 = 132.0;

fn header(ui: &mut egui::Ui, tab: u8) {
    let colors = palette(ui.ctx());
    let title = ["模型连接", "改写风格", "外观", "快捷操作", "高级设置"][tab as usize];
    widgets::page_title(ui, title);
    if tab == 0 { ui.label(egui::RichText::new("配置改写使用的 AI 服务").color(colors.hint)); }
}

pub fn reset_defaults(c: &mut Config) {
    let keep = (c.protocol.clone(), c.base_url.clone(), c.api_key.clone(), c.model.clone(), c.configured);
    *c = Config { protocol: keep.0, base_url: keep.1, api_key: keep.2, model: keep.3, configured: keep.4, ..Config::default() };
}

pub fn validate_config(c: &Config) -> Result<(), String> {
    if c.prompts.iter().any(|(_, text)| text.trim().chars().count() > config::MAX_PROMPT_CHARS) {
        return Err(format!("每档提示词最多 {} 字，请缩短后保存", config::MAX_PROMPT_CHARS));
    }
    if c.base_url.is_empty() {
        return Err("API 地址不能为空".into());
    }
    config::build_url(&c.protocol, &c.base_url).map_err(|_| "API 地址无效（检查协议、主机和端口）".to_string())?;
    if c.model.is_empty() {
        return Err("请填写模型名称".into());
    }
    if !config::is_local_url(&c.base_url) && c.api_key.is_empty() {
        return Err("远程 API 需要填写 API Key（本地地址可不填）".into());
    }
    Ok(())
}

fn squash(s: &str, n: usize) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(n).collect()
}

/// Entry point called from the settings viewport every frame.
pub fn render_settings(
    ctx: &egui::Context,
    state: &Arc<Mutex<SettingsUi>>,
    shared: &Arc<Mutex<Shared>>,
    vid: ViewportId,
) {
    let mut g = lock(state);
    super::theme::apply(ctx, &g.cfg.theme);
    let colors = palette(ctx);
    let endpoint = (g.cfg.protocol.clone(), g.cfg.base_url.clone(), g.cfg.api_key.clone());
    let test = (g.cfg.model.clone(), g.cfg.reasoning_effort.clone(), g.cfg.timeout);
    let hotkey_save = ctx.input_mut(|i| {
        i.consume_key(egui::Modifiers::COMMAND, egui::Key::S) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
    });
    let mut do_save = hotkey_save;
    let mut do_cancel = false;

    egui::SidePanel::left("settings_nav")
        .exact_width(NAV_W)
        .resizable(false)
        .frame(egui::Frame::none().fill(colors.sidebar))
        .show(ctx, |ui| sidebar(ui, &mut g));

    egui::TopBottomPanel::bottom("settings_footer")
        .frame(egui::Frame::none().fill(colors.bg).inner_margin(Margin { left: 30.0, right: 30.0, top: 12.0, bottom: 16.0 }))
        .show(ctx, |ui| footer(ui, &mut g, &mut do_save, &mut do_cancel));

    egui::CentralPanel::default()
        .frame(egui::Frame::none().fill(colors.bg).inner_margin(Margin { left: 30.0, right: 28.0, top: 26.0, bottom: 4.0 }))
        .show(ctx, |ui| {
            header(ui, g.tab);
            if !g.status.is_empty() {
                ui.add_space(12.0);
                widgets::status_banner(ui, &g.status, g.status_kind);
            }
            ui.add_space(16.0);
            egui::ScrollArea::vertical().id_salt(("settings_scroll", g.tab)).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(ui.available_width() - 8.0);
                ui.add_space(2.0);
                match g.tab {
                    0 => api_tab(ui, &mut g, ctx, state, vid),
                    1 => style_tab(ui, &mut g),
                    2 => appearance_tab(ui, &mut g),
                    3 => shortcuts_tab(ui, &mut g),
                    _ => advanced_tab(ui, &mut g),
                }
                ui.add_space(20.0);
            });
        });

    let changed = endpoint.0 != g.cfg.protocol || endpoint.1 != g.cfg.base_url || endpoint.2 != g.cfg.api_key;
    if changed {
        g.model_list.clear();
        g.chosen_model.clear();
        g.fetch_gen += 1;
        g.fetch_running = false;
    }
    if changed || test.0 != g.cfg.model || test.1 != g.cfg.reasoning_effort || test.2 != g.cfg.timeout {
        g.test_gen += 1;
        g.test = None;
        g.status.clear();
    }
    if do_save {
        let mut c = g.cfg.clone().cleaned();
        c.configured = true;
        match validate_config(&c) {
            Ok(()) => match config::save_config(&c) {
                Ok(()) => {
                    {
                        let mut sh = lock(shared);
                        sh.pending_cfg = Some(c);
                        sh.cmds.push(crate::app::Cmd::CloseSettings);
                    }
                    ctx.send_viewport_cmd_to(vid, ViewportCommand::Close);
                    ctx.request_repaint_of(ViewportId::ROOT);
                }
                Err(e) => {
                    // Saving to disk failed: keep the window open so the user can retry.
                    g.status = format!("保存失败：写入 config.json 出错（{e}）。设置未生效，请重试。");
                    g.status_kind = DANGER;
                }
            },
            Err(e) => {
                g.status = format!("保存失败：{e}");
                g.status_kind = DANGER;
            }
        }
    } else if do_cancel {
        lock(shared).cmds.push(crate::app::Cmd::CloseSettings);
        ctx.send_viewport_cmd_to(vid, ViewportCommand::Close);
        ctx.request_repaint_of(ViewportId::ROOT);
    }
    if g.quit_requested {
        g.quit_requested = false;
        lock(shared).cmds.push(crate::app::Cmd::Quit);
        ctx.send_viewport_cmd_to(vid, ViewportCommand::Close);
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
        ctx.request_repaint_of(ViewportId::ROOT);
    }
    if g.test.is_some() || g.fetch_running {
        ctx.request_repaint_after(Duration::from_millis(50));
    }
}



fn sidebar(ui: &mut egui::Ui, g: &mut SettingsUi) {
    let colors = palette(ui.ctx());
    egui::Frame::none()
        .inner_margin(Margin { left: 12.0, right: 12.0, top: 20.0, bottom: 14.0 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(42.0), Sense::hover());
                paint_sparkle(ui.painter(), r.center(), 21.0);
                ui.label(egui::RichText::new("xQc 提示词助手").font(super::theme::display_font(14.0)).color(colors.fg));
            });
            ui.add_space(18.0);
            let items = [
                ("nav_api", NavIcon::Api, "模型连接"),
                ("nav_style", NavIcon::Style, "改写风格"),
                ("nav_look", NavIcon::Appearance, "外观"),
                ("nav_keys", NavIcon::Shortcuts, "快捷操作"),
                ("nav_adv", NavIcon::Advanced, "高级设置"),
            ];
            for (i, (salt, icon, title)) in items.into_iter().enumerate() {
                if widgets::nav_item(ui, salt, icon, title, g.tab == i as u8) {
                    g.tab = i as u8;
                }
                ui.add_space(2.0);
            }
        });
}

fn footer(ui: &mut egui::Ui, g: &mut SettingsUi, do_save: &mut bool, do_cancel: &mut bool) {
    let colors = palette(ui.ctx());
    ui.horizontal(|ui| {
        if widgets::button(ui, "reset_all", "恢复全部默认", Btn::Ghost, 0.0, 36.0)
            .on_hover_text("把风格、提示词和通用设置恢复默认（保留 API 连接）")
            .clicked()
        {
            reset_defaults(&mut g.cfg);
            g.status = "已恢复默认风格提示词和通用设置（API 连接保留），点“保存”后生效".into();
            g.status_kind = OKC;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if widgets::button(ui, "save", "保存", Btn::Primary, 100.0, 38.0).clicked() {
                *do_save = true;
            }
            if widgets::button(ui, "cancel", "取消", Btn::Secondary, 86.0, 38.0).clicked() {
                *do_cancel = true;
            }
            ui.add_space(4.0);
            ui.label(egui::RichText::new("修改在保存后生效").size(11.4).color(colors.muted));
        });
    });
}

// ---------------------------------------------------------------- model connection
fn api_tab(ui: &mut egui::Ui, g: &mut SettingsUi, ctx: &egui::Context, state: &Arc<Mutex<SettingsUi>>, vid: ViewportId) {
    let colors = palette(ctx);
    // Watchdog for a hung test request (backend timeout plus slack).
    if let Some((_, started, timeout)) = g.test {
        let el = started.elapsed().as_secs_f64();
        if el > timeout + 8.0 {
            g.test_gen += 1;
            g.test = None;
            g.status = format!("测试超时：等了 {el:.0} 秒仍未返回，检查模型名或换一个更快的模型");
            g.status_kind = DANGER;
        }
    }

    widgets::card(ui, |ui| {
        ui.add_space(6.0);
        widgets::form_row(ui, "服务商", "", |ui| {
            let mut proto = g.cfg.protocol.clone();
            if widgets::segmented(ui, "proto", &[("openai", "OpenAI 兼容"), ("anthropic", "Anthropic")], &mut proto) {
                g.cfg.protocol = proto;
            }
        });
        widgets::form_row(ui, "接口地址", "", |ui| {
            let w = ui.available_width();
            widgets::text_field(ui, "base_url", &mut g.cfg.base_url, "http://127.0.0.1:3425/v1", w, false);
            let preview = match config::build_url(&g.cfg.protocol, &g.cfg.base_url) {
                Ok(u) => format!("将请求：{u}"),
                Err(_) => "地址无法解析：检查 http(s):// 前缀、主机与端口".to_string(),
            };
            ui.add_space(5.0);
            widgets::note(ui, &preview);
        });
        widgets::form_row(ui, "API Key", "保存在本机", |ui| {
            let w = ui.available_width();
            widgets::text_field(ui, "api_key", &mut g.cfg.api_key, "sk-…（本地网关可留空）", w, true);
        });
        widgets::form_row(ui, "模型名称", "", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let btn_w = 116.0;
                let w = (ui.available_width() - btn_w - 8.0).max(140.0);
                widgets::text_field(ui, "model", &mut g.cfg.model, "例如 gpt-5.2-codex", w, false);
                let label = if g.fetch_running { "拉取中…" } else { "拉取模型列表" };
                if widgets::button(ui, "fetch", label, Btn::Secondary, btn_w, 38.0).clicked() && !g.fetch_running {
                    start_fetch(g, ctx, state, vid);
                }
            });
            if !g.model_list.is_empty() {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let cur = if g.chosen_model.is_empty() { "选择拉取的模型".to_string() } else { g.chosen_model.clone() };
                    egui::ComboBox::from_id_salt("model_list")
                        .width(280.0)
                        .selected_text(egui::RichText::new(cur).size(12.8))
                        .show_ui(ui, |ui| {
                            for m in &g.model_list {
                                if ui.selectable_label(g.chosen_model == *m, m).clicked() {
                                    g.chosen_model = m.clone();
                                    g.cfg.model = m.clone();
                                }
                            }
                        });
                    widgets::tag(ui, &format!("{} 个可选", g.model_list.len()), INFO);
                });
            }
        });
        widgets::form_row(ui, "连接测试", "发送一条测试请求", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let running = g.test.is_some();
                let label = if running { "测试中…" } else { "测试连接" };
                if widgets::button(ui, "test_btn", label, Btn::Secondary, 120.0, 38.0).clicked() && !running {
                    start_test(g, ctx, state, vid);
                }
                if let Some((_, started, timeout)) = g.test {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::hover());
                    let t = ctx.input(|i| i.time) as f32;
                    widgets::spinner(ui.painter(), r.center(), 7.0, t, colors.accent);
                    let el = started.elapsed().as_secs_f64().min(timeout + 8.0);
                    ui.label(egui::RichText::new(format!("{el:.1}s / {timeout:.0}s")).size(12.4).color(colors.hint));
                }
            });
        });
    });
}

fn start_fetch(g: &mut SettingsUi, ctx: &egui::Context, state: &Arc<Mutex<SettingsUi>>, vid: ViewportId) {
    g.fetch_running = true;
    g.fetch_gen += 1;
    let gen = g.fetch_gen;
    g.status = "正在拉取模型列表…".into();
    g.status_kind = INFO;
    let (proto, base, key) = (g.cfg.protocol.clone(), g.cfg.base_url.clone(), g.cfg.api_key.clone());
    let (st, c2) = (state.clone(), ctx.clone());
    crate::log_line(&format!("REQ list_models base={base}"));
    std::thread::spawn(move || {
        let res = llm::list_models(&proto, &base, &key, 15.0);
        match &res {
            Ok(l) => crate::log_line(&format!("REQ list_models done ok n={}", l.len())),
            Err(e) => crate::log_line(&format!("REQ list_models done err={e}")),
        }
        {
            let mut g = lock(&st);
            // The generation counter is the guard: a newer request (or a config change) makes this
            // reply stale, and the reply is dropped instead of overwriting the newer state.
            if g.fetch_gen == gen {
                g.fetch_running = false;
                match res {
                    Ok(list) => {
                        g.status = format!("拉取到 {} 个模型，可在下拉列表里选择", list.len());
                        g.status_kind = OKC;
                        if !list.contains(&g.chosen_model) {
                            if let Some(first) = list.first() {
                                g.chosen_model = first.clone();
                            }
                        }
                        g.model_list = list;
                    }
                    Err(e) => {
                        g.status = format!("拉取模型列表失败：{e}");
                        g.status_kind = DANGER;
                    }
                }
            }
        }
        c2.request_repaint_of(vid);
    });
}

fn start_test(g: &mut SettingsUi, ctx: &egui::Context, state: &Arc<Mutex<SettingsUi>>, vid: ViewportId) {
    g.test_gen += 1;
    let gen = g.test_gen;
    let timeout = g.cfg.timeout.clamp(5, 600) as f64;
    g.test = Some((gen, Instant::now(), timeout));
    g.status = "正在测试连接…".into();
    g.status_kind = INFO;
    let cfg = g.cfg.clone().cleaned();
    let (st, c2) = (state.clone(), ctx.clone());
    crate::log_line(&format!("REQ test_connection model={} timeout={timeout:.0}s", cfg.model));
    std::thread::spawn(move || {
        let res = llm::test_connection(&cfg.protocol, &cfg.base_url, &cfg.api_key, &cfg.model, &cfg.reasoning_effort, timeout);
        match &res {
            Ok((_, took)) => crate::log_line(&format!("REQ test_connection done ok took={took:.1}s")),
            Err(e) => crate::log_line(&format!("REQ test_connection done err={e}")),
        }
        {
            let mut g = lock(&st);
            // Same guard as the model list: only the newest test may touch the status line.
            if g.test_gen == gen {
                g.test = None;
                match res {
                    Ok((payload, took)) => {
                        g.status = format!("连接成功（{took:.1}s）· 模型回复：{}", squash(&payload, 90));
                        g.status_kind = OKC;
                    }
                    Err(e) => {
                        g.status = format!("连接失败：{e}");
                        g.status_kind = DANGER;
                    }
                }
            }
        }
        c2.request_repaint_of(vid);
    });
}

// ---------------------------------------------------------------- styles
fn style_card(ui: &mut egui::Ui, id: &str, name: &str, desc: &str, selected: bool, width: f32) -> bool {
    let colors = palette(ui.ctx());
    let wid = ui.make_persistent_id(("style_card", id));
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 84.0), Sense::hover());
    let resp = ui.interact(rect, wid, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let t = ui.ctx().animate_bool_with_time(wid.with("h"), resp.hovered(), 0.1);
    let p = ui.painter();
    let fill = if selected { colors.sel_bg } else { mix(colors.card, colors.card_hi, 0.35 + 0.65 * t) };
    p.rect_filled(rect, Rounding::same(11.0), fill);
    let border = if selected { alpha(colors.sel_border, 190) } else { mix(colors.border, colors.card_hi, t) };
    p.rect_stroke(rect, Rounding::same(11.0), Stroke::new(1.0f32, border));
    let c = Pos2::new(rect.left() + 21.0, rect.top() + 24.0);
    p.circle_stroke(c, 6.5, Stroke::new(1.6f32, if selected { colors.accent } else { mix(colors.hint, colors.fg, 0.6 * t) }));
    if selected {
        p.circle_filled(c, 3.2, colors.accent);
    }
    p.text(
        Pos2::new(rect.left() + 38.0, rect.top() + 24.0),
        Align2::LEFT_CENTER,
        name,
        sb_font(13.4),
        if selected { colors.fg } else { mix(colors.hint, colors.fg, t.max(0.35)) },
    );
    p.text(
        Pos2::new(rect.right() - 13.0, rect.top() + 24.0),
        Align2::RIGHT_CENTER,
        id,
        egui::FontId::new(11.2, egui::FontFamily::Monospace),
        colors.muted,
    );
    let galley = p.layout(desc.to_string(), egui::FontId::new(11.8, egui::FontFamily::Proportional), colors.hint, width - 34.0);
    p.galley(Pos2::new(rect.left() + 16.0, rect.top() + 44.0), galley, colors.hint);
    resp.clicked()
}

fn style_tab(ui: &mut egui::Ui, g: &mut SettingsUi) {
    let colors = palette(ui.ctx());
    let cards = [
        ("live", "像在直播里派活，边说边定要求和边界"),
        ("rage", "连续加码、打断纠偏，中英混说，可能爆粗"),
        ("steady", "稳健润色：只理顺表达，不带梗也不吼"),
        ("spec", "工程规格：按目标 / 约束 / 验收分节输出"),
    ];
    widgets::card(ui, |ui| {
        widgets::card_title(ui, "默认风格", "点悬浮按钮改写时用这一档；也可以右键按钮随时切换。");
        let gap = 10.0;
        let cw = ((ui.available_width() - gap) / 2.0).floor();
        for pair in cards.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (id, desc) in pair {
                    if style_card(ui, id, prompts::style_name(id), desc, g.cfg.style == *id, cw) {
                        g.cfg.style = (*id).to_string();
                    }
                }
            });
            ui.add_space(gap);
        }
    });
    ui.add_space(14.0);
    widgets::card(ui, |ui| {
        widgets::card_title(ui, "提示词", "自定义 xQc 提示词会接管该档改写。恢复默认可重新启用场景匹配和内容校验。");
        widgets::form_row(ui, "编辑档位", "选择要查看 / 修改的那一档提示词。", |ui| {
            widgets::segmented(ui, "edit_style", &[("live", "Live"), ("rage", "Rage"), ("steady", "Steady"), ("spec", "Spec")], &mut g.edit_style);
        });
        let default_prompt = prompts::style_prompt(&g.edit_style);
        let custom = g.cfg.style_prompt(&g.edit_style) != default_prompt;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                egui::RichText::new(format!("{}（{}）", prompts::style_name(&g.edit_style), g.edit_style))
                    .family(egui::FontFamily::Name(super::theme::SB.into()))
                    .size(13.4)
                    .color(colors.fg),
            );
            if custom {
                widgets::tag(ui, "已自定义", colors.accent);
            } else {
                widgets::tag(ui, "使用默认", OKC);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if custom {
                    if widgets::button(ui, "reset_prompt", "恢复该档默认", Btn::Ghost, 0.0, 30.0).clicked() {
                        g.cfg.set_prompt(&g.edit_style, default_prompt);
                    }
                } else {
                    ui.label(egui::RichText::new("当前就是默认内容").size(11.4).color(colors.muted));
                }
            });
        });
        ui.add_space(10.0);
        let Some((_, text)) = g.cfg.prompts.iter_mut().find(|(id, _)| id == &g.edit_style) else { return };
        widgets::area_field(ui, "prompt_editor", text, ui.available_width(), 264.0);
        ui.add_space(6.0);
        ui.label(egui::RichText::new(format!("{} 字", text.chars().count())).size(11.4).color(colors.muted));
    });
}

// ---------------------------------------------------------------- appearance
fn appearance_tab(ui: &mut egui::Ui, g: &mut SettingsUi) {
    let colors = palette(ui.ctx());
    widgets::card(ui, |ui| {
        widgets::form_row(ui, "界面主题", "", |ui| {
            if widgets::segmented(ui, "theme", &[("system", "跟随系统"), ("light", "浅色"), ("dark", "深色")], &mut g.cfg.theme) {
                ui.ctx().request_repaint();
                ui.ctx().request_repaint_of(ViewportId::ROOT);
            }
        });
        widgets::card_title(ui, "悬浮按钮", "");
        let mode = g.cfg.overlay_mode.clone();
        let mut picked = mode.clone();
        if widgets::pill_preview(ui, "自动展开", "平时只显示星芒，鼠标移上去才展开文字", picked == "auto") {
            picked = "auto".into();
        }
        ui.add_space(8.0);
        if widgets::pill_preview(ui, "始终展开", "一直显示星芒和“改写”两个字", picked == "expanded") {
            picked = "expanded".into();
        }
        ui.add_space(8.0);
        if widgets::pill_preview(ui, "仅徽章", "只显示星芒图标，不占输入框空间", picked == "compact") {
            picked = "compact".into();
        }
        if picked != mode {
            g.cfg.overlay_mode = picked;
        }
    });

    ui.add_space(14.0);
    widgets::card(ui, |ui| {
        widgets::card_title(ui, "提示行为", "改写过程中的提示浮层怎么表现。");
        widgets::form_row(ui, "流式预览", "改写时在浮层里逐段显示已生成的内容。", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                widgets::toggle(ui, "stream_preview", &mut g.cfg.stream_preview);
                let text = if g.cfg.stream_preview { "显示流式预览" } else { "只显示状态，不显示内容" };
                ui.label(egui::RichText::new(text).size(12.6).color(if g.cfg.stream_preview { colors.fg } else { colors.hint }));
            });
        });
    });

    ui.add_space(14.0);
    widgets::card(ui, |ui| {
        widgets::card_title(ui, "品牌徽章", "星芒标记在按钮、设置页和窗口图标里保持同一个形状。");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 22.0;
            for size in [28.0f32, 44.0, 64.0] {
                let (r, _) = ui.allocate_exact_size(egui::vec2(size, size), Sense::hover());
                paint_sparkle(ui.painter(), r.center(), r.width() * 0.5);
            }
            ui.vertical(|ui| {
                ui.add_space(6.0);
                widgets::wordmark(ui);
            });
        });
        ui.add_space(8.0);

    });
}

// ---------------------------------------------------------------- shortcuts
fn shortcuts_tab(ui: &mut egui::Ui, g: &mut SettingsUi) {
    let colors = palette(ui.ctx());
    widgets::card(ui, |ui| {
        widgets::card_title(ui, "唤醒与跟随", "怎么叫出悬浮按钮，以及它是否贴在你的输入框旁。");
        widgets::form_row(ui, "全局快捷键", "在任意窗口按一下就开始改写；冲突时换备用。", |ui| {
            let mut hk = g.cfg.hotkey.clone();
            let l1 = format!("{} · 默认", config::hotkey_label("ctrl+shift+x"));
            let l2 = format!("{} · 备用", config::hotkey_label("ctrl+shift+f9"));
            let opts = [("ctrl+shift+x", l1.as_str()), ("ctrl+shift+f9", l2.as_str()), ("none", "关闭全局快捷键")];
            if widgets::option_rows(ui, "hotkey_list", &opts, &mut hk) {
                g.cfg.hotkey = hk;
            }
        });
        widgets::form_row(ui, "跟随输入框", "开启后按钮贴在 Codex 输入框底栏，随窗口移动 / 缩放。", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                widgets::toggle(ui, "follow", &mut g.cfg.follow);
                let text = if g.cfg.follow { "贴在 Codex 输入框旁" } else { "固定在当前位置，可自由拖动" };
                ui.label(egui::RichText::new(text).size(12.6).color(if g.cfg.follow { colors.fg } else { colors.hint }));
            });
        });
    });

    ui.add_space(14.0);
    widgets::card(ui, |ui| {
        widgets::card_title(ui, "生效范围", "避免在无关窗口里误触：只在指定的应用里改写。");
        widgets::form_row(ui, "窗口限制", "开启后，只有列表里的进程在前台时才生效。", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                widgets::toggle(ui, "restrict", &mut g.cfg.restrict);
                let text = if g.cfg.restrict { "只在指定窗口里生效" } else { "对任何前台窗口生效" };
                ui.label(egui::RichText::new(text).size(12.6).color(if g.cfg.restrict { colors.fg } else { colors.hint }));
            });
        });
        widgets::form_row(ui, "允许的进程", "逗号分隔的进程名，不区分大小写。", |ui| {
            let w = ui.available_width();
            widgets::text_field(ui, "allowlist", &mut g.cfg.allowlist, "chatgpt.exe, codex.exe", w, false);
        });
    });
}

// ---------------------------------------------------------------- advanced
fn advanced_tab(ui: &mut egui::Ui, g: &mut SettingsUi) {
    let colors = palette(ui.ctx());
    widgets::card(ui, |ui| {
        widgets::card_title(ui, "生成参数", "按模型支持的范围调整。");
        widgets::form_row(ui, "推理强度", "控制模型的推理预算。", |ui| {
            let mut effort = g.cfg.reasoning_effort.clone();
            if widgets::segmented(
                ui,
                "effort",
                &[("none", "关闭"), ("low", "轻"), ("medium", "均衡"), ("high", "深度"), ("", "默认")],
                &mut effort,
            ) {
                g.cfg.reasoning_effort = effort;
            }
            ui.add_space(6.0);
            let note = match g.cfg.reasoning_effort.as_str() {
                "none" => "适合日常改写，部分模型可能忽略此项。",
                "low" => "轻量思考：稍慢一点，问题较难时再用。",
                "medium" => "均衡：在速度和思考之间折中。",
                "high" => "深度思考：最慢，日常改提示词不推荐。",
                _ => "使用服务商的默认推理强度。",
            };
            widgets::note(ui, note);
        });
        widgets::form_row(ui, "采样温度", "越高越发散；改写提示词 0.5~0.8 足够。", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                widgets::drag_float(ui, "temperature", &mut g.cfg.temperature, 0.0, 2.0, 0.01, 2, 92.0, "");
                widgets::toggle(ui, "send_temperature", &mut g.cfg.send_temperature);
                ui.label(egui::RichText::new("随请求发送 temperature").size(12.4).color(colors.hint));
            });
        });
        widgets::form_row(ui, "长度上限", "单次回复的长度上限。", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                widgets::drag_int(ui, "max_tokens", &mut g.cfg.max_tokens, 0, 65536, 16.0, 120.0, "tok");
                widgets::note(ui, "0 = 不发送，用接口默认");
            });
        });
        widgets::form_row(ui, "超时", "单次请求最多等多久。", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                widgets::drag_int(ui, "timeout", &mut g.cfg.timeout, 5, 600, 1.0, 120.0, "秒");
            });
        });
    });

    ui.add_space(14.0);
    widgets::card(ui, |ui| {
        widgets::card_title(ui, "写回方式", "改写完成后，结果怎么回到 Codex 输入框。");
        widgets::form_row(ui, "写回策略", "决定改写结果是自动替换、等你确认，还是只放进剪贴板。", |ui| {
            let mut wb = g.cfg.writeback.clone();
            let opts = [
                ("auto", "自动写回"),
                ("preview", "预览确认"),
                ("copy", "仅复制结果"),
            ];
            if widgets::option_rows(ui, "writeback", &opts, &mut wb) {
                g.cfg.writeback = wb;
            }
        });
    });

    ui.add_space(14.0);
    widgets::card(ui, |ui| {
        widgets::card_title(ui, "应用", "退出、唤回与配置存放位置。");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if widgets::button(ui, "quit_app", "退出 xQc 提示词助手", Btn::Danger, 0.0, 36.0).clicked() {
                g.quit_requested = true;
            }
            ui.label(egui::RichText::new("也可以右键悬浮按钮，选择“退出”。").size(12.0).color(colors.muted));
        });
        ui.add_space(10.0);
        widgets::note(
            ui,
            "悬浮按钮不会自动消失：Codex 最小化或关闭时它停在原位，再次运行 xQcPrompt.exe 会把它唤回屏幕。配置保存在 %LOCALAPPDATA%\\xQcPrompt\\config.json。",
        );
    });
}
