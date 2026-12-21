//! Local direction for the built-in xQc styles. The model receives one scene, never the whole bank.
use crate::prompts;
use std::collections::BTreeSet;

// Describe speech patterns without introducing unrelated objects into the request.
struct Scene {
    live: &'static str,
    rage: &'static str,
}

// Speech cues from xQc's coding streams: defining a command, escalating a wish
// list, then reining in the scope. Send only the cue for this particular task.
const TRADEOFF: Scene = Scene {
    live: "把两个条件一口气都要了。说到第二个，回头用它重新定义第一个，讲清我拿到手是什么样。",
    rage: "把最夸张的目标喊两遍。等一下，别拿另一个条件来换！紧接着把两件事一起压回去。",
};
const PERFORMANCE: Scene = Scene {
    live: "把性能目标当面喊给它，重复那个量级。接着说我用起来的每一下都得是什么样，沿着原稿继续加码。",
    rage: "像给王牌下战书。目标里的数字用英文接一句再砸回来，越说越贪心，每一项都要，最后把最难同时满足的两件事锁在一起。",
};
const VERIFY: Scene = Scene {
    live: "像当场接过它做的东西。按原稿顺序，边讲要什么边演给它看，我会怎么试，哪一下算做对了。",
    rage: "把它叫回来，跟我走一遍。按原稿顺序像在现场指挥一样一个动作接一个动作，最后把验收那一下说死。",
};
const SCOPE: Scene = Scene {
    live: "说到范围时像突然想起了例外，Hold on，回头点准到底哪一块要留着。",
    rage: "一口气说到例外，猛地喊停，连说两次那个例外，把它从前面的要求里拎出来。",
};
const VISUAL: Scene = Scene {
    live: "像在指挥美术干活。指着画面把想要的东西一件接一件往上加，哪块碍眼就当场拿掉。",
    rage: "像老板冲过来指着屏幕亲自指挥，盯住原稿最在意的那一块，把想看到的效果一路喊到位。",
};
const FRICTION: Scene = Scene {
    live: "把那个出问题的动作当成你和 AI 的暗号，抄起原稿里的原词，给它重新定义：我一说这个，你就该怎么做。把实际发生的那一下插进来。",
    rage: "把操作演到出错那一拍，急刹。把它交给我干的活当场甩回去，钉死这一步到底谁干、怎么才算完。",
};
const DESIGN: Scene = Scene {
    live: "像刚想到一个绝妙的主意，直接把它拉进来一起想象成品。用原稿的具体对象连着往下讲，越说越来劲。",
    rage: "让面前这家伙给我拿出巅峰水平来，抓住原稿里的一个词越说越大，最后落到手里要拿到的东西。",
};
const INVESTIGATE: Scene = Scene {
    live: "把它从干活状态叫住，按原稿把我想弄明白的事说透。原稿只问就只问，守住只读范围。",
    rage: "把最想不通的那个词重复着砸回去，要它当面给我讲明白。只问就只问，严格守住原稿的操作边界。",
};
const URGENCY: Scene = Scene {
    live: "像指挥乐队，把它喊回工位。拿 mega cooking 来形容你想要的速度，越催越快，连着往前推。",
    rage: "像快要开除它又当场把它拽回工位，极限施压，像在喊 Cook, cook, COOK！只把正在干的事往前猛推。",
};

fn contains_any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|word| text.contains(word))
}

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

fn investigate_only(text: &str) -> bool {
    contains_any(text, &["只查", "只读", "只分析", "先别改", "只解释", "先说原因", "先别动", "read-only"])
        || (text.ends_with(['?', '？']) && !contains_any(text, &["修复", "修一下", "帮我改"]))
}

fn scene(text: &str) -> &'static Scene {
    if contains_any(text, &["复现", "验证", "实测", "reproduce", "verify"]) {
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

const AGENT_TERMS: &[&str] = &[
    "swarm", "subagent", "sub-agent", "multi-agent", "子代理", "多代理", "多个代理", "多智能体", "子智能体",
];
const ROLE_REVERSAL: &[&str] = &["我会把", "我将把", "我会为你", "我将为你", "我来帮你", "我接下来会", "我将按照"];
const STAGE_DIRECTIONS: &[&str] = &["麦克风按住", "按住麦克风", "作为主播", "语气示范", "原稿全文：", "【输出格式】"];

pub struct Check {
    numbers: BTreeSet<String>,
    literals: BTreeSet<String>,
    urgent: bool,
    mentions_agents: bool,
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
        for term in ["一半", "只读", "不要提交", "禁止提交", "不要推送", "不要部署", "不要修改", "只查原因", "不要并行", "不要用子代理", "禁止并行", "禁止使用子代理"] {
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
            urgent: false,
            mentions_agents: contains_any(&text.to_ascii_lowercase(), AGENT_TERMS),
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
        if !self.mentions_agents && contains_any(&output.to_ascii_lowercase(), AGENT_TERMS) {
            return Err("改写增加了多代理指令，已保留原稿".into());
        }
        Ok(output)
    }

    fn needs_retry(&self, draft: &str, output: &str) -> bool {
        if self.urgent && (output.chars().take(14).count() < 14
            || output.starts_with("请") || output.starts_with("烦请")
            || (!draft.contains("坐不住") && output.contains("坐不住"))) {
            return true;
        }
        let echoes_draft = output.trim_start().strip_prefix(draft.trim())
            .is_some_and(|rest| rest.starts_with(['\r', '\n']));
        echoes_draft || near_copy(draft, output)
    }
}

pub fn prepare(style: &str, system: &str, draft: &str) -> (String, Option<Check>) {
    if !matches!(style, "live" | "rage") || system != prompts::style_prompt(style) {
        return (system.to_owned(), None);
    }
    let text = draft.trim().to_ascii_lowercase();
    let length = text.chars().take(49).count();
    let urgent = length <= 48 && urges_progress(&text);
    let (scene, example) = if urgent {
        (&URGENCY, "只催手上已有的活，别编段子、汇报、分工、切换模式、跳步、期限或数值。")
    } else if investigate_only(&text) {
        (&INVESTIGATE, "口述示范（只学节奏）：‘只查掉帧，别改’ → Hold on，手给我拿开。掉帧，我要知道帧掉哪儿去了，哪儿，why？你现在就干一件事，给我把原因揪出来。别改。禁止补充排查步骤。")
    } else {
        (scene(&text), "仿写示范（只学节奏）：‘车库加跑车和皮卡，能换色就行’ → OK，做车的，listen to me. 我要跑车，我要皮卡，然后我要能直接在车库里，bang，换个颜色，bang，再换一个。等下等下，车库就给我做到能换色，别整过头了。Don't overcook it.")
    };
    let direction = if style == "rage" { scene.rage } else { scene.live };
    let mut brief = format!("{system}\n{direction}\n{example}\n");
    let mut check = Check::from_draft(draft);
    check.urgent = urgent;
    if check.mentions_agents {
        brief.push_str("仅当原稿明确要求调度多代理时可用 Swarm it，紧接着按原稿定义分工和上限。提问、否定、举例都不能转成调度。\n");
    }
    brief.push_str("只讲原稿的事，不要先念原文或最后总结。禁止编现状、加做法、任务、授权或并行，只问就只问。保留目标、顺序和范围，照录数字、单位、文案、路径、代码和限制。\n");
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
    let Some(check) = check else { return request(&args) };
    let started = std::time::Instant::now();
    let draft = std::mem::take(&mut args.user_text);
    let direction = if check.urgent {
        "像 xQc 开麦直接催手下的 AI，用原稿语言，只有催场那一拍切英文。只给一小段台词，约 45 字。".to_owned()
    } else {
        let target = (draft.chars().count() * 2).max(80);
        format!("用 xQc 直播指挥 AI 干活的说话方式，重讲下面这件事。第一人称，原稿语言为主，英文只在抢话下令时说半句。直接给一段口述，约 {target} 字。")
    };
    args.user_text = format!("{direction}\n<素材>{draft}</素材>");
    if !check.literals.is_empty() {
        args.user_text.push_str("\n以下原文片段必须逐字出现在台词里，不能换词或翻译：");
        args.user_text.push_str(&serde_json::to_string(&check.literals).unwrap_or_default());
    }

    let accept = |text| {
        let output = check.validate(text)?;
        if check.needs_retry(&draft, &output) {
            return Err("模型未能充分改写，已保留原稿".to_owned());
        }
        Ok(output)
    };
    let first = accept(request(&args)?);
    args.timeout -= started.elapsed().as_secs_f64();
    if first.is_ok() || args.timeout < 1.0 { return first; }

    #[cfg(not(test))]
    crate::log_line("REQ rewrite retry: failed voice checks");
    args.user_text.push_str("\n直接从最要紧的词开口，给它重新下定义，再一口气交代完。只交台词，别重复素材。核对数字和限制，绝不加任务或授权。");
    accept(request(&args)?)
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
    fn urgency_retries_flat_replies_without_inserting_a_stock_line() {
        for style in ["live", "rage"] {
            for draft in ["太慢了，加速推进", "快点啊！", "能不能搞快点？", "你能再快一点吗？", "别磨蹭了，赶紧推进"] {
                let (_, check) = prepare(style, prompts::style_prompt(style), draft);
                let check = check.unwrap();
                assert!(check.urgent);
                assert!(check.needs_retry(draft, "请加速推进。"));
                assert!(check.needs_retry(draft, "这速度有点慢，我都等得坐不住了，赶紧往前推啊！"));
                let good = "Back to work！我说快就是现在，手上这活给我往前推，推，推！";
                assert!(!check.needs_retry(draft, good));
                assert_eq!(check.validate(good.into()).unwrap(), good);
            }
        }
    }

    #[test]
    fn swarm_is_an_instruction_not_a_catchphrase() {
        let check = Check::from_draft("太慢了，加速推进");
        assert!(check.validate("Swarm it，快快快！".into()).is_err());
        assert!(check.validate("叫子代理一起干".into()).is_err());
        let check = Check::from_draft("调 2 个子代理分别检查前端和后端");
        assert!(check.validate("Swarm it！给我调 2 个子代理，前端后端各查一边。".into()).is_ok());
    }

    #[test]
    fn speed_targets_and_quoted_copy_are_not_progress_requests() {
        for draft in ["视频能不能快点？", "视频播放太慢了，加速到 2 倍", "加载太慢了，优化性能", "按钮文案改成加速推进", "不要加速推进", "只查为什么进度这么慢"] {
            let (_, check) = prepare("live", prompts::style_prompt("live"), draft);
            assert!(!check.unwrap().urgent);
        }
        let (_, check) = prepare("live", prompts::style_prompt("live"), "加速推进，不要提交");
        assert!(check.unwrap().validate("请加速推进。".into()).is_err());
    }

    #[test]
    fn compare_rewrites_against_the_draft_and_never_accept_a_second_copy() {
        let draft = "设置页面太乱，重新整理一下，保留现有功能，适配深色和浅色。";
        let repeated = "Bro，设置页面太乱了！重新整理一下，保留已有功能，适配深色和浅色！";
        let good = "我一打开设置都不知道往哪儿点了。把入口理顺，切到深色也好，换回浅色也好，原来的功能都得找得到。";
        let cfg = crate::config::Config::default();
        let (args, check) = crate::rewrite_args(&cfg, draft.into());
        let echo = format!("{draft}\n\n{good}");
        assert!(check.as_ref().unwrap().needs_retry(draft, &echo));
        let mut answers = [repeated, good].into_iter();
        assert_eq!(rewrite(args, check, |_| Ok(answers.next().unwrap().into())).unwrap(), good);
        let (args, check) = crate::rewrite_args(&cfg, draft.into());
        let mut calls = 0;
        assert!(rewrite(args, check, |_| { calls += 1; Ok(draft.into()) }).is_err());
        assert_eq!(calls, 2);
        let (args, _) = crate::rewrite_args(&cfg, draft.into());
        assert_eq!(rewrite(args, None, |a| Ok(a.user_text.clone())).unwrap(), draft);
    }

    #[test]
    fn retry_missing_literal_once_with_the_original_draft() {
        let draft = "看看记录，只查原因，不要提交";
        let cfg = crate::config::Config::default();
        let (args, check) = crate::rewrite_args(&cfg, draft.into());
        let good = "Hold on，给我把记录翻出来。只查原因，听清楚了，不要提交。";
        let mut replies = ["翻记录，看看是什么情况", good].into_iter();
        let result = rewrite(args, check, |a| {
            assert!(a.user_text.contains(draft));
            assert!(a.user_text.contains("逐字"));
            Ok(replies.next().unwrap().into())
        });
        assert_eq!(result.unwrap(), good);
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
