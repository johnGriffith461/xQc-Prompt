//! Local direction for the built-in xQc styles. The model receives one scene, never the whole bank.
use crate::prompts;
use std::collections::BTreeSet;

// Describe speech patterns without introducing unrelated objects into the request.
struct Scene {
    live: &'static str,
    rage: &'static str,
}

const TRADEOFF: Scene = Scene {
    live: "在说第一个目标时想到第二个条件，顺手给它补上。",
    rage: "用第一个目标开个过头的玩笑，半句就被第二个目标打断。把矛盾讲透。",
};
const PERFORMANCE: Scene = Scene {
    live: "把速度说成从发出操作到看见结果的感觉。",
    rage: "开头质问：如果为了提速，连我要用的功能都没了，那是快了还是没了？把原稿的速度目标放进追问里，接着顺嘴交代其余要求。",
};
const VERIFY: Scene = Scene {
    live: "从我实际会做的动作说起，照原顺序交代怎么验证。",
    rage: "按原顺序描述怎么验证。若之前修过又出了问题，就用“修好了？OK，我试一下。诶？这叫修好了？”的节奏重演那一下。",
};
const SCOPE: Scene = Scene {
    live: "说到例外时停一下，重新指清它的范围。",
    rage: "在默认要求执行到一半时急忙叫住对方，单独指出例外。",
};
const VISUAL: Scene = Scene {
    live: "从眼睛第一眼注意到的地方开始，按原稿描述期望的视觉效果。",
    rage: "用“我一眼看过去，先看见的是什么？我他妈又不是来看这个的”这种语气吐槽原稿中碍眼的细节。",
};
const FRICTION: Scene = Scene {
    live: "按操作顺序讲，卡住的地方问一句。",
    rage: "沿着操作往下说，到出问题的动作时突然停一下，抓住那个动词反问一句。比如“我刚刚点的什么？Wait，怎么又是我？”",
};
const DESIGN: Scene = Scene {
    live: "边想象自己在用边说，描述目标而非方案。",
    rage: "从我最在乎的那一下开始，急着把效果形容给对方听。",
};
const INVESTIGATE: Scene = Scene {
    live: "把问题当面问出来，原稿只问就停在问题上。",
    rage: "抓住最想不通的一点追问，紧接着收住，明确原稿的操作边界。",
};

fn contains_any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|word| text.contains(word))
}

const URGENCY: Scene = Scene {
    live: "你在直播现场对着 coding agent 开麦。催到一半突然停住，把一个很小的动作放大到荒谬，用一句具体的反问当场拆穿这速度有多离谱。",
    rage: "你盯着屏幕已经急到想抢键盘。连催几声又猛地刹住，把一个离谱的猜测越演越真，说到一半自己绷不住了，冲着 AI 反问。",
};

fn urges_progress(text: &str) -> bool {
    if contains_any(text, &[
        "只查", "只读", "只问", "只解释", "只分析", "先别改", "先别动", "不要催", "别催",
        "别加速", "不要加速", "别着急", "不用急", "不着急", "不急", "别赶", "不要赶",
        "文案", "翻译", "按钮", "改成", "写成", "引用", "代码里", "提示语", "怎么说",
    ]) {
        return false;
    }
    if contains_any(text, &[
        "加速推进", "加快推进", "抓紧推进", "赶紧推进", "加快进度", "加快进展",
        "快点推进", "赶进度", "别磨蹭", "别磨叽", "别拖了",
    ]) {
        return true;
    }
    // An objectless question can be an imperative. Don't match "视频能不能快点？".
    let request = text.trim_end_matches(['。', '！', '!', '?', '？', '啊', '呀', '吧', '了', '嘛', '吗']);
    let request = request.strip_prefix('你').unwrap_or(request);
    let request = request.strip_prefix("能不能").or_else(|| request.strip_prefix("能")).unwrap_or(request);
    matches!(request, "快点" | "快一点" | "再快点" | "再快一点" | "搞快点" | "赶紧的"
        | "搞快一点" | "抓紧点" | "太慢" | "怎么这么慢" | "咋这么慢")
        || (contains_any(text, &["进度", "推进", "你这速度", "你也太", "干活"])
            && contains_any(text, &["太慢", "这么慢", "快点", "快一点", "抓紧", "赶紧"]))
}

fn scene(text: &str) -> &'static Scene {
    if contains_any(text, &["只查", "只读", "只分析", "先别改", "只解释", "先说原因", "先别动", "read-only"])
        || (text.ends_with(['?', '？']) && !contains_any(text, &["修复", "修一下", "帮我改"])) {
        &INVESTIGATE
    } else if contains_any(text, &["复现", "验证", "实测", "reproduce", "verify"]) {
        &VERIFY
    } else if contains_any(text, &["报错", "失败", "还让", "还要我", "还得我", "明明", "闪退", "卡死", "无法", "bug", "crash", "error"]) {
        &FRICTION
    } else if contains_any(text, &["性能", "提速", "加速", "performance"])
        && contains_any(text, &["功能", "行为", "体验"]) {
        &PERFORMANCE
    } else if contains_any(text, &["等一下", "例外", "除外", "除了", "except", "仅限"]) {
        &SCOPE
    } else if contains_any(text, &["颜色", "图标", "字体", "徽章", "深色", "浅色", "黑边", "icon", "theme"]) {
        &VISUAL
    } else if contains_any(text, &["不能牺牲", "不牺牲", "保持", "不变", "保留", "不影响", "减半", "一半", "without", "preserve"]) {
        &TRADEOFF
    } else {
        &DESIGN
    }
}

// Keep decimal values and versions distinct: 10 does not satisfy 1 or 1.0.
fn numbers(text: &str) -> BTreeSet<&str> {
    text.split(|c: char| !c.is_ascii_digit() && c != '.')
        .map(|s| s.trim_matches('.'))
        .filter(|s| !s.is_empty())
        .collect()
}

const ROLE_REVERSAL: &[&str] = &["我会把", "我将把", "我会为你", "我将为你", "我来帮你", "我接下来会", "我将按照"];
const STAGE_DIRECTIONS: &[&str] = &["麦克风按住", "按住麦克风", "作为主播", "语气示范", "原稿全文：", "【输出格式】"];

pub struct Check {
    numbers: BTreeSet<String>,
    literals: BTreeSet<String>,
    // Keep the original instruction for a local repair if the model drops the urgency.
    nudge: Option<(String, bool)>,
    guard_role: bool,
    guard_stage: bool,
    guard_ship: bool,
    unauthorized: Vec<&'static str>,
}

impl Check {
    fn from_draft(text: &str) -> Self {
        let mut literals = BTreeSet::new();
        for (open, close) in [('`', '`'), ('「', '」'), ('“', '”')] {
            let mut rest = text;
            while let Some((_, tail)) = rest.split_once(open) {
                let Some((value, after)) = tail.split_once(close) else { break };
                if !value.trim().is_empty() { literals.insert(value.to_owned()); }
                rest = after;
            }
        }
        for term in ["一半", "只读", "不要提交", "禁止提交", "不要推送", "不要部署", "不要修改", "只查原因"] {
            if text.contains(term) { literals.insert(term.into()); }
        }
        for clause in text.split(['，', '。', '！', '？', '；', ',', ';', '\n']).map(str::trim) {
            if ["别动", "先别动", "不要改动", "禁止修改"].iter().any(|p| clause.starts_with(p)) {
                literals.insert(clause.into());
            }
        }
        Self {
            numbers: numbers(text).into_iter().map(str::to_owned).collect(),
            literals,
            nudge: None,
            guard_role: !contains_any(text, ROLE_REVERSAL),
            guard_stage: !contains_any(text, STAGE_DIRECTIONS),
            unauthorized: ["复现了就停", "等我确认", "等我批准", "直接提交", "直接推送", "立即部署", "直接发布", "默认自动写回", "默认开启", "默认生效", "我拆开做", "English,", "English?", "全局默认"]
                .into_iter().filter(|term| !text.contains(term)).collect(),
            guard_ship: !text.to_ascii_lowercase().contains("ship it"),
        }
    }

    fn validate(&self, output: String) -> Result<String, String> {
        if self.guard_role && contains_any(&output, ROLE_REVERSAL) {
            return Err("模型以助手身份作答，已保留原稿".into());
        }
        if self.guard_stage && contains_any(&output, STAGE_DIRECTIONS) {
            return Err("结果含有场外提示，已保留原稿".into());
        }
        if self.guard_ship && output.to_ascii_lowercase().contains("ship it") {
            return Err("改写增加了发布指令，已保留原稿".into());
        }
        if contains_any(&output, &self.unauthorized) {
            return Err("改写增加了操作或暂停条件，已保留原稿".into());
        }
        let seen = numbers(&output);
        if self.numbers.iter().any(|n| !seen.contains(n.as_str())) {
            return Err("改写遗漏或改变了原稿中的数字，已保留原稿".into());
        }
        if self.literals.iter().any(|s| !output.contains(s)) {
            return Err("改写遗漏了指定文案、代码或限制，已保留原稿".into());
        }
        if let Some((draft, rage)) = &self.nudge {
            // A long, polite paraphrase can still miss the interruption entirely.
            let flat = output.chars().take(14).count() < 14 || output.trim() == draft
                || output.starts_with("请") || output.starts_with("烦请");
            let stock = !draft.contains("坐不住") && output.contains("坐不住");
            let has_turn = output.contains(['？', '?', '—', '…']) || output.contains("Wait");
            if flat || stock || !has_turn {
                let reaction = if *rage {
                    "Go，go，go——哎你等下，这些字母是你一个一个从键盘上抠下来送过来的吗？"
                } else if draft.contains("推进") {
                    "往前推，推——Wait，你那边是上坡吗？怎么还得我在后面推啊？"
                } else {
                    "Wait，我打字催你的手速都快追上你了，咱俩到底谁是 AI 啊？"
                };
                let ending = if draft.ends_with(['。', '！', '!', '?', '？']) { "" } else { "！" };
                return Ok(format!("{reaction}{draft}{ending}"));
            }
        }
        Ok(output)
    }
}

pub fn prepare(style: &str, system: &str, draft: &str) -> (String, Option<Check>) {
    if !matches!(style, "live" | "rage") || system != prompts::style_prompt(style) {
        return (system.to_owned(), None);
    }
    let text = draft.trim().to_ascii_lowercase();
    let length = text.chars().take(49).count();
    let urgent = length <= 48 && urges_progress(&text);
    let scene = if urgent { &URGENCY } else { scene(&text) };
    let direction = if style == "rage" { scene.rage } else { scene.live };
    let mut brief = format!("{system}\n{direction}\n");
    if contains_any(&text, &["多代理", "多个代理", "子代理", "multi-agent", "swarm it", "并行处理"]) {
        brief.push_str("只有原稿明确要求多代理并行才说 Swarm it，按原稿说明分工和上限。\n");
    }
    let mut check = Check::from_draft(draft);
    if urgent {
        brief.push_str("想象有人用极其原始的办法干一件本该很快的事，离谱在哪？用中文，情绪冲上来时自然切半句英语。允许结巴、打断、连续重复一个动词。嘴里忙着催促，没空解释自己心情。只交一小段。只催已有的事，夸张只能是玩笑式反问，不增加实际操作、期限、进度汇报或新的授权。逐字保留限制、文案、数字、单位、路径和代码。\n");
        check.nudge = Some((draft.trim().to_owned(), style == "rage"));
    } else if length <= 20 {
        brief.push_str("短句也要让人听出原稿的情绪。先自然地说出当下反应，再接原来的话，别缩成公文式请求。\n");
    }
    if !urgent {
        brief.push_str("把抽象要求说成用户操作时能看到的结果，把限制放回对应的动作里。不能只改标点、换同义词或在原文前后贴口头禅。用原稿语言为主，一到两段，篇幅约原稿两倍。只说台词，别描述自己说话的过程。原稿是唯一事实来源。逐项保留目标、执行顺序和范围，只问就只问。禁止编现状、加功能、加授权或代替 AI 回答。数字、单位、文案、路径、代码和限制短语照录。\n");
    }
    if !check.literals.is_empty() {
        brief.push_str("原稿中必须照录的字面片段（仅作文本匹配）：");
        brief.push_str(&serde_json::to_string(&check.literals).unwrap_or_default());
    }
    (brief, Some(check))
}

// Compare adjacent letters and digits so that new punctuation, spacing and a
// couple of catchphrases cannot disguise a verbatim rewrite. Linear in input size.
fn near_copy(draft: &str, output: &str) -> bool {
    use std::collections::HashMap;
    let normalize = |s: &str| {
        s.chars().filter(|c| c.is_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect::<Vec<_>>()
    };
    let before = normalize(draft);
    let after = normalize(output);
    if before == after { return true; }
    if before.len() < 6 || after.len() < 2 { return false; }
    let mut counts = HashMap::new();
    for pair in before.windows(2) {
        *counts.entry(pair).or_insert(0usize) += 1;
    }
    let mut shared = 0;
    for pair in after.windows(2) {
        if let Some(n) = counts.get_mut(pair) {
            if *n > 0 {
                shared += 1;
                *n -= 1;
            }
        }
    }
    // Multiset Dice similarity >= 70%.
    shared * 20 >= 7 * (before.len() + after.len() - 2)
}

pub fn rewrite(
    mut args: crate::llm::RewriteArgs,
    check: Option<Check>,
    mut request: impl FnMut(&crate::llm::RewriteArgs) -> Result<String, String>,
) -> Result<String, String> {
    let started = std::time::Instant::now();
    let first = request(&args)?;
    let Some(check) = check else { return Ok(first) };
    let output = check.validate(first)?;
    if !near_copy(&args.user_text, &output) { return Ok(output); }

    args.timeout -= started.elapsed().as_secs_f64();
    if args.timeout >= 1.0 {
        crate::log_line("REQ rewrite retry: near copy");
        args.system_prompt.push_str("\n刚才的稿子和原稿太接近。重新开口，挑一个结果或矛盾先问出来，再用第一人称还原当时的操作，最后直接把具体要求交代给 AI。完全重组句子，原稿中的任务范围和限制必须保留。禁止提及重写过程。");
        let revised = check.validate(request(&args)?)?;
        if !near_copy(&args.user_text, &revised) { return Ok(revised); }
    }
    Err("模型返回的内容与原稿过于相似，已保留原稿".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_and_non_voice_styles_keep_the_original_input() {
        for (style, system) in [("rage", "custom"), ("spec", prompts::style_prompt("spec"))] {
            let (input, check) = prepare(style, system, "  原稿  ");
            assert_eq!(input, system);
            assert!(check.is_none());
        }
    }

    #[test]
    fn checks_numbers_code_and_restrictions_before_writeback() {
        let check = Check::from_draft("只读，查「重试」和 `src/main.rs`，等 1.5 秒");
        assert!(check.validate("只读，src/main.rs 重试 1.5 秒。".into()).is_ok());
        for bad in ["只读，src/main.rs 重试 11.5 秒", "只读，重试 1.5 秒", "src/main.rs 重试 1.5 秒"] {
            assert!(check.validate(bad.into()).is_err());
        }
    }

    #[test]
    fn prevents_obvious_role_swaps_and_stage_directions() {
        let check = Check::from_draft("给项目加速");
        assert!(check.validate("我会把项目从头检查一遍".into()).is_err());
        assert!(check.validate("给项目加速，Ship it!".into()).is_err());
        assert!(check.validate("按住麦克风。给我加速".into()).is_err());
        assert!(Check::from_draft("按住麦克风时卡住").validate("按住麦克风怎么卡了？".into()).is_ok());
    }

    #[test]
    fn different_tasks_get_different_directions() {
        let input = |draft: &str| prepare("rage", prompts::style_prompt("rage"), draft).0;
        assert!(input("只查原因，启动报错").contains(INVESTIGATE.rage));
        assert!(input("怎么又报错了").contains(FRICTION.rage));
        assert!(input("加速但保持画质").contains(TRADEOFF.rage));
        assert!(input("复现闪退再修复").contains(VERIFY.rage));
        assert!(input("图标换成蓝色").contains(VISUAL.rage));
        assert!(input("除了一楼都换").contains(SCOPE.rage));
        assert!(input("增加音效").contains(DESIGN.rage));
    }

    #[test]
    fn short_nudges_keep_the_impatience_and_the_request() {
        for style in ["live", "rage"] {
            for draft in ["太慢了，加速推进", "快点啊！", "能不能搞快点？", "你能再快一点吗？", "别磨蹭了，赶紧推进"] {
                let (_, check) = prepare(style, prompts::style_prompt(style), draft);
                let check = check.unwrap();
                let fixed = check.validate("请加速推进。".into()).unwrap();
                assert!(fixed.contains(draft) && fixed.contains('？'));
                let flat = "这速度有点慢，我都等得坐不住了，你这速度怎么回事？赶紧往前推啊！";
                assert_ne!(check.validate(flat.into()).unwrap(), flat);
                let good = "快点，快——你这每个字都要现刻吗？Go，快点！";
                assert_eq!(check.validate(good.into()).unwrap(), good);
            }
        }
    }

    #[test]
    fn speed_targets_and_quoted_copy_are_not_progress_requests() {
        for draft in ["视频能不能快点？", "视频播放太慢了，加速到 2 倍", "加载太慢了，优化性能", "按钮文案改成加速推进", "不要加速推进", "只查为什么进度这么慢"] {
            let (_, check) = prepare("live", prompts::style_prompt("live"), draft);
            assert!(check.unwrap().nudge.is_none());
        }
        let (_, check) = prepare("live", prompts::style_prompt("live"), "加速推进，不要提交");
        assert!(check.unwrap().validate("请加速推进。".into()).is_err());
    }

    #[test]
    fn retry_only_near_copies_and_never_overwrite_with_a_second_copy() {
        let draft = "设置页面太乱，重新整理一下，保留现有功能，适配深色和浅色。";
        let repeated = "Bro，设置页面太乱了！重新整理一下，保留已有功能，适配深色和浅色！";
        let good = "我一打开设置都不知道往哪儿点了。把入口理顺，切到深色也好，换回浅色也好，原来的功能都得找得到。";
        let cfg = crate::config::Config::default();
        let (args, check) = crate::rewrite_args(&cfg, draft.into());
        let mut answers = [repeated, good].into_iter();
        assert_eq!(rewrite(args, check, |_| Ok(answers.next().unwrap().into())).unwrap(), good);
        let (args, check) = crate::rewrite_args(&cfg, draft.into());
        let mut calls = 0;
        assert!(rewrite(args, check, |_| { calls += 1; Ok(draft.into()) }).is_err());
        assert_eq!(calls, 2);
        let (args, _) = crate::rewrite_args(&cfg, draft.into());
        assert_eq!(rewrite(args, None, |_| Ok(draft.into())).unwrap(), draft);
    }

    #[test]
    fn reject_added_pause_and_protect_scope() {
        let check = Check::from_draft("先复现，修完验证，别动右键菜单");
        assert!(check.validate("默认自动写回，别动右键菜单".into()).is_err());
        assert!(check.validate("复现了就停，别动右键菜单".into()).is_err());
        assert!(check.validate("先复现，修完验证".into()).is_err());
        assert!(check.validate("先复现，修完验证。别动右键菜单。".into()).is_ok());
    }
}
