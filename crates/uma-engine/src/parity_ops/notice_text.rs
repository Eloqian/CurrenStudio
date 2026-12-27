//! Human-readable Chinese notification titles and bodies.
use crate::capture_loop::reason_code;
use crate::{ExtendedAlertTopic, SessionRunStatus};
use uma_vision::ObservedFactorScreen;

fn blue_stat_name(stat: Option<u8>) -> &'static str {
    match stat {
        Some(0) => "速度",
        Some(1) => "耐力",
        Some(2) => "力量",
        Some(3) => "毅力",
        Some(4) => "智力",
        _ => "蓝因子",
    }
}

/// The name the game prints for a red factor.
fn red_name(roll: &ObservedFactorScreen) -> &str {
    let tag = roll.red_tag.as_deref().unwrap_or("红因子");
    uma_core::config_parity::ORDERABLE_FACTORS.iter().find(|(key, _)| *key == tag).map_or(tag, |(_, name)| name)
}

/// Every factor of the roll, one colour on each line.
pub fn format_factor_lines(roll: &ObservedFactorScreen) -> String {
    let mut lines = Vec::new();
    if roll.blue_stars > 0 {
        lines.push(format!("蓝因子：{}★{}", roll.blue_stars, blue_stat_name(roll.blue_stat)));
    }
    if roll.red_stars > 0 {
        lines.push(format!("红因子：{}★{}", roll.red_stars, red_name(roll)));
    }
    if roll.green_stars > 0 {
        lines.push(format!("绿因子：{}★{}", roll.green_stars, roll.green_label.as_deref().unwrap_or("绿因子")));
    }
    if !roll.white_factors.is_empty() {
        let whites: Vec<_> = roll.white_factors.iter().map(|f| match f.stars {
            0 => format!("{}（星数没读清）", f.name),
            stars => format!("{stars}★{}", f.name),
        }).collect();
        lines.push(format!("白因子（{} 个）：{}", whites.len(), whites.join("、")));
    }
    if roll.unreadable_row {
        lines.push("有的因子没读清，没有算分".into());
    }
    lines.join("\n")
}

/// The accepted roll, then every other one that was rolled.
pub fn format_rolls(rolls: &[crate::vision_factor::RolledFactors]) -> String {
    let [chosen, others @ ..] = rolls else { return String::new() };
    if others.is_empty() {
        return format_factor_lines(&chosen.factors);
    }
    let named = |roll: &crate::vision_factor::RolledFactors| {
        let title = roll.factors.carousel_title.as_deref().unwrap_or("没读到组名");
        let score = roll.score.map(|score| format!("（{} 分）", (score * 10.0).round() / 10.0)).unwrap_or_default();
        (format!("{title}{score}"), format_factor_lines(&roll.factors))
    };
    let (title, factors) = named(chosen);
    let mut text = format!("选了：{title}\n{factors}\n\n没选的 {} 组", others.len());
    for (title, factors) in others.iter().map(named) {
        text.push_str(&format!("\n\n{title}\n{factors}"));
    }
    text
}

/// Formats a detailed Chinese `(title, body)` for a 3-star or target factor roll.
pub fn format_factor_notice(roll: &ObservedFactorScreen, target_reached: bool) -> (String, String) {
    let mut headline = Vec::new();
    if roll.blue_stars > 0 {
        headline.push(format!("{}★{}", roll.blue_stars, blue_stat_name(roll.blue_stat)));
    }
    if roll.red_stars > 0 {
        headline.push(format!("{}★{}", roll.red_stars, red_name(roll)));
    }
    let white_note = if roll.white_factors.is_empty() {
        String::new()
    } else {
        format!("，白因子 {} 个", roll.white_factors.len())
    };
    let prefix = if target_reached { "已抽到目标因子" } else { "获得 3★因子" };
    let title = if headline.is_empty() {
        prefix.to_owned()
    } else {
        format!("{prefix}：{}{white_note}", headline.join("、"))
    };
    let mut body = format_factor_lines(roll);
    if target_reached {
        body.push_str("\n已达到设定的目标因子条件，脚本将停止。");
    }
    let body = if body.is_empty() { title.clone() } else { body.trim_start().to_owned() };
    (title, body)
}

pub fn default_topic_title(topic: ExtendedAlertTopic) -> &'static str {
    use ExtendedAlertTopic::*;
    match topic {
        RunSummary => "养成完成",
        ThreeStarFactor => "获得 3★因子",
        FactorTargetReached => "已抽到目标因子",
        DailyComplete => "日常任务已完成",
        BatchComplete => "本批任务已完成",
        SuspectedTakeover => "疑似被顶号，脚本已暂停",
        Paused => "脚本已暂停",
        Error => "脚本运行出错",
        TpInsufficient => "TP 不足",
        NoClub => "未加入社团",
        HighDifficultyLossStreak => "高难比赛连续失利",
        TwLoginCaptcha => "登录需要验证码",
        MidRunSkillCheckPassed => "中途技能检查通过",
    }
}

pub fn format_run_summary_title(eval_rank: Option<&str>, succeeded: bool) -> String {
    let base = if succeeded { "养成完成" } else { "养成中止" };
    match eval_rank.map(str::trim).filter(|s| !s.is_empty()) {
        Some(rank) => format!("{base}（{rank}）"),
        None => base.to_owned(),
    }
}

/// Formats a lifecycle transition into `(topic, title, body)` in plain Chinese.
pub fn format_lifecycle_notice(
    status: &SessionRunStatus,
    daily_active: bool,
    last_summary: Option<&str>,
) -> Option<(ExtendedAlertTopic, String, String)> {
    match status {
        SessionRunStatus::Paused { reason, .. } => {
            if reason_code(reason) == "account_takeover" {
                return Some((
                    ExtendedAlertTopic::SuspectedTakeover,
                    "疑似被顶号，脚本已暂停".into(),
                    "检测到账号在别的设备登录，脚本已停手，不会自动抢回。".into(),
                ));
            }
            let (title, body) = describe_pause_zh(reason);
            Some((ExtendedAlertTopic::Paused, title.into(), body))
        }
        SessionRunStatus::Complete if daily_active => Some((
            ExtendedAlertTopic::DailyComplete,
            "日常任务已全部完成".into(),
            "今日勾选的日常任务已全部跑完。".into(),
        )),
        SessionRunStatus::Complete => {
            let body = match last_summary {
                Some(summary) if !summary.trim().is_empty() => {
                    format!("设定的养成局数已全部完成。\n最后一局：\n{summary}")
                }
                _ => "设定的养成局数已全部完成。".into(),
            };
            Some((
                ExtendedAlertTopic::BatchComplete,
                "本批养成已全部完成".into(),
                body,
            ))
        }
        _ => None,
    }
}

fn describe_pause_zh(reason: &str) -> (&'static str, String) {
    match reason {
        "stop before start" => (
            "已停在开局前",
            "请确认阵容后在游戏里点开始，再回到软件点“继续”。".into(),
        ),
        "stop before skills" => (
            "轮到你买技能了",
            "请在游戏里买好技能或选好进化后，回到软件点“继续”。".into(),
        ),
        "stop before factors" => (
            "轮到你选因子了",
            "请在游戏里选好因子并确认后，回到软件点“继续”。".into(),
        ),
        "crane game is played by hand" => (
            "遇到夹娃娃机了",
            "这个要你自己玩。玩完后回到软件点“继续”。".into(),
        ),
        "consecutive race requires explicit approval" => (
            "连续参赛等待确认",
            "已连续参赛多场，请决定是否参加当前比赛后再点“继续”。".into(),
        ),
        _ => {
            let code = reason_code(reason);
            let body = match code {
                "user_paused" => "已手动暂停运行。".into(),
                "capture_disconnected" => "和模拟器的连接断了，请重新连接。".into(),
                "capture_changed" => "切换了模拟器，请确认后再开始。".into(),
                "account_takeover" => "检测到账号在别的设备登录，脚本已停手，不会自动抢回。".into(),
                "server_maintenance" => "游戏正在维护，现在进不去，脚本已停手。维护结束后点“继续”。".into(),
                "game_update_required" => "游戏有新版本，请先到应用商店更新，再点“继续”。".into(),
                "career_save_void" => "维护之前的那局养成已经作废，游戏要求删除它。脚本不会替你删，请在游戏里处理后点“继续”。".into(),
                "borrowed_parent_gone" => "借来的种马现在借不到了：对方换了代表，或你没有关注对方。请在游戏里重新选种马后再继续。".into(),
                "paid_prompt" => "出现了需要消耗萝卜的窗口，脚本没有点确认，已停手。".into(),
                "consumable_receipt_pending" => "有一步消耗操作不确定是否生效，请回到软件确认。".into(),
                "daily_policy_changed" => "运行中修改了日常设置，请重新开始。".into(),
                "daily_deadline" => "日常运行时间超过上限，已暂停。".into(),
                "daily_no_progress" => "当前日常项一直没有进展，已暂停。".into(),
                "daily_attempt_limit" => "当前日常项多次重试仍未成功，已暂停。".into(),
                "daily_incomplete" => "日常有部分项目未做成，已暂停，未继续后续养成。".into(),
                "watchdog_stall" => "画面长时间没有变化，可能卡住了，请看一眼模拟器。".into(),
                "race_plan_missing" => "游戏里未找到选定的“我的参赛计划”或计划为空，未开局。".into(),
                "factor_target_reached" => "已抽到符合目标条件的因子，脚本已停止。".into(),
                "observation_incomplete" => "画面上有关键内容未能识别，已暂停。".into(),
                "trainee_missing" => "角色列表里未找到指定的养成角色，请检查游戏内是否开了筛选。".into(),
                "veteran_roster_full" => "名人堂优俊少女已满，请先在游戏里转队后再继续。".into(),
                "borrow_card_missing" => "借卡列表里未找到目标协助卡，且刷新次数已用完。".into(),
                "parent_missing" => "种马未选好或没有符合条件的种马，请在游戏里选好或放宽条件。".into(),
                "uaf_input_incomplete" => "当前回合有数据未读全，AI 无法决策，已暂停。".into(),
                "emulator_restart_failed" => "模拟器卡住后自动重启失败，请手动打开模拟器并重新连接。".into(),
                "uaf_solver_model_unattached" => "养成 AI（R9）模型文件缺失或损坏，无法开始养成。".into(),
                "race_schedule_invalid" => reason
                    .strip_prefix("race_schedule_invalid: ")
                    .unwrap_or(reason)
                    .to_owned(),
                "text_recognition_missing" => "文字识别没能启动，不能开始。请安装最新的 Visual C++ 运行库，或者再运行一次安装程序，然后重新打开软件。".into(),
                "operator_required" => "这一步需要你手动处理，处理完后点“继续”。".into(),
                _ => "这一步未能继续下去，请看一眼游戏画面。具体原因在软件的“设置 > 诊断信息”里。".into(),
            };
            ("脚本已暂停", body)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uma_vision::ObservedFactorRow;

    #[test]
    fn factor_notice_lists_blue_red_green_and_white_factors_in_chinese() {
        let roll = ObservedFactorScreen {
            blue_stat: Some(2),
            blue_stars: 3,
            red_tag: Some("long".into()),
            red_stars: 2,
            green_stars: 2,
            green_label: Some("红焰齿轮".into()),
            white_factors: vec![
                ObservedFactorRow { name: "地固".into(), stars: 3 },
                ObservedFactorRow { name: "十万马力".into(), stars: 2 },
            ],
            ..Default::default()
        };
        let (title, body) = format_factor_notice(&roll, false);
        assert_eq!(title, "获得 3★因子：3★力量、2★长距离，白因子 2 个");
        assert!(body.contains("蓝因子：3★力量"));
        assert!(body.contains("红因子：2★长距离"));
        assert!(body.contains("绿因子：2★红焰齿轮"));
        assert!(body.contains("白因子（2 个）：3★地固、2★十万马力"));
    }

    /// The factors kept on 25 December. The summary named four of the ten white ones and wrote "turf".
    #[test]
    fn a_run_summary_names_every_factor_as_the_game_prints_it() {
        let whites = [("广播协会英里杯", 2), ("东京英里赛", 2), ("菊花奖", 2), ("中山大奖赛", 2), ("帝王奖", 2),
            ("直线能手", 3), ("登山家", 2), ("游戏到此为止！", 2), ("盛冈赛场○", 1), ("锐利脚步", 2)];
        let roll = ObservedFactorScreen {
            blue_stat: Some(2), blue_stars: 2, red_tag: Some("turf".into()), red_stars: 2,
            green_stars: 1, green_label: Some("Shadow Break".into()),
            white_factors: whites.map(|(name, stars)| ObservedFactorRow { name: name.into(), stars }).to_vec(),
            ..Default::default()
        };
        let summary = crate::format_run_summary(&crate::RunSummaryInput {
            trainee_name: Some("成田白仁".into()), scenario_label: "U.A.F.".into(),
            stats: [1212, 963, 1049, 625, 1072].map(Some), alarms_used: Some(0), succeeded: true,
            factors_text: Some(format_factor_lines(&roll)), ..Default::default()
        });
        assert_eq!(summary, "成田白仁 · U.A.F.\n五维：速度 1212、耐力 963、力量 1049、毅力 625、智力 1072\n闹钟：用了 0 个\n\
            蓝因子：2★力量\n红因子：2★草地\n绿因子：1★Shadow Break\n\
            白因子（10 个）：2★广播协会英里杯、2★东京英里赛、2★菊花奖、2★中山大奖赛、2★帝王奖、\
            3★直线能手、2★登山家、2★游戏到此为止！、1★盛冈赛场○、2★锐利脚步");
    }

    #[test]
    fn a_run_summary_names_the_chosen_roll_and_then_all_the_others() {
        let roll = |title: &str, score, red: &str| crate::vision_factor::RolledFactors {
            score: Some(score),
            factors: ObservedFactorScreen {
                carousel_title: Some(title.into()), blue_stat: Some(2), blue_stars: 2, red_tag: Some(red.into()), red_stars: 1,
                white_factors: vec![ObservedFactorRow { name: "登山家".into(), stars: 2 }], ..Default::default()
            },
        };
        assert_eq!(format_rolls(&[roll("原因子", 145.6, "long"), roll("新因子3", 129.55, "turf"), roll("新因子1", 101.0, "mile")]),
            "选了：原因子（145.6 分）\n蓝因子：2★力量\n红因子：1★长距离\n白因子（1 个）：2★登山家\n\n没选的 2 组\n\n\
             新因子3（129.6 分）\n蓝因子：2★力量\n红因子：1★草地\n白因子（1 个）：2★登山家\n\n\
             新因子1（101 分）\n蓝因子：2★力量\n红因子：1★英里\n白因子（1 个）：2★登山家");
        let only = format_rolls(&[roll("原因子", 1.0, "long")]);
        assert_eq!(only, "蓝因子：2★力量\n红因子：1★长距离\n白因子（1 个）：2★登山家");
    }

    #[test]
    fn lifecycle_notice_translates_pause_reasons_and_completion_to_chinese() {
        let (topic, title, body) = format_lifecycle_notice(
            &SessionRunStatus::paused("AccountTakeoverPaused"),
            false,
            None,
        )
        .unwrap();
        assert_eq!(topic, ExtendedAlertTopic::SuspectedTakeover);
        assert!(title.contains("顶号"));
        assert!(body.contains("别的设备"));

        let (topic, title, body) = format_lifecycle_notice(
            &SessionRunStatus::paused("stop before skills"),
            false,
            None,
        )
        .unwrap();
        assert_eq!(topic, ExtendedAlertTopic::Paused);
        assert_eq!(title, "轮到你买技能了");
        assert!(body.contains("技能"));

        let (topic, title, body) = format_lifecycle_notice(
            &SessionRunStatus::Complete,
            false,
            Some("[完成] U.A.F. | 小栗帽"),
        )
        .unwrap();
        assert_eq!(topic, ExtendedAlertTopic::BatchComplete);
        assert_eq!(title, "本批养成已全部完成");
        assert!(body.contains("小栗帽"));
    }
}
