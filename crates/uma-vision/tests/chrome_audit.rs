//! Set CURREN_CHROME_CORPUS to the four OS-separated image roots.
//! Python/OpenCV streams BGR pixels so this crate has no device or codec dependency.
use std::{
    collections::HashSet,
    io::{BufRead, BufReader, Read},
    process::{Command, Stdio},
};
use uma_core::{Frame, PixelFormat, ViewportMapper};
use uma_vision::{
    ShortenState,
    SkipSpeedState::{self, *},
    chrome::*,
    structural_screen::fast_scene_with_chrome,
};

// Independent labels from the contact sheets. DIM still shows 2x with disabled ink.
// EXTRA holds the eight additional live diagnostics, also checked individually.
const GREEN: &str = "
larc_02_trainee_status larc_t5_ss_info live_friend_picker live_friend_picker2 retire_01_menu
retire_02_confirm screen_00_initial screen_00_now screen_03_prep_scenario screen_10_friend_picker
screen_12_prep_confirm check_takeover stall_t1_1797714247 stall_t24_1797731135 status_probe_1
status_probe_2 stop_paused_t0_1797725287 stop_paused_t24_1797730763 stop_paused_t46_1797735633
stuck_tNone_1797730711 t24_after_rank t67_trainee_status_modal alarm_prompt alarm_prompt_optional
career_complete_home connection_error factor_reroll_confirm goddess_knowledge_table goddess_wisdom
goddess_wisdom_confirm modal_shorten_events outing_picker prep_confirm prep_friend_pick
race_entry_confirm race_entry_consecutive race_entry_fan_deficit race_entry_gur_confirm
skill_end_confirm skill_purchase_acquired skill_purchase_confirm system_modal cult_entry
step3_home_check step4_after_notice system_modal_holdout system_modal_ref 02b_title_menu
03_after_title 05_home_menu 07_friend_search 08b_club_menu 09_club_info 10_presents
22c_story_confirm 25_limited_shop 26_event_campaign 27_valentine_event";
const CUT: &str = "
larc_00_opening post_confirm_stall career_cutscene_skip";
const OFF: &str = "
live_probe_now career_dialogue_skip_off";
const ONE: &str = "
stall_t0_1797716456 cultivation_lobby event_choice event_choice_single training";
const TWO: &str = "
larc_01_lobby larc_03_training_t1 larc_04_turn2_check larc_05_turn2_lobby larc_06_t3_check
larc_07_lobby_unlocked larc_08_aptitude_top larc_09_aptitude_bottom larc_09_aptitude_mid
larc_10_training_unlocked larc_11_ss_selected larc_12_training_t4 larc_13_training_t5_ss_ready
larc_14_ss_preview larc_15_ss_ready_t6 larc_16_ss_selected_t6 larc_17_ss_step3 larc_17_ss_step4
larc_18_aptitude_after_ss larc_18_lobby_t7 larc_apt_tile_1 larc_apt_tile_2 larc_apt_tile_3
larc_apt_tile_4 larc_apt_tile_5 larc_apt_tile_6 larc_apt_tile_7 larc_apt_tile_8 larc_apt_tile_9
larc_t4_step1 larc_t4_step2 larc_t5_slot0_spd larc_t5_slot1_sta larc_t5_slot2_pow larc_t5_slot3_gut
larc_t5_step1 larc_t5_step2 larc_t6_step1 larc_t6_step2 mumu_now r7_t3_tile0 r7_t3_tile1 r7_t3_tile2
r7_t3_tile3 r7_t3_tile4 stall_t11_1797724496 stall_t12_1797724835 stall_t1_1797714340
stall_t1_1797716845 stall_t1_1797719933 stall_t20_1797726795 stall_t24_1797727472
stall_t24_1797729731 stall_t24_1797733393 stall_t25_1797732353 stall_t3_1797717530
stall_t3_1797720442 stall_t52_1797738140 stall_t52_1797738255 stall_t54_1797738624
stall_t5_1797722809 stall_t67_1797739674 stall_t6_1797722987 stop_paused_t0_1797735222
stop_paused_t15_1797725927 stop_paused_t15_1797726512 stop_paused_t20_1797727121
stop_paused_t21_1797727235 stop_paused_t25_1797731953 stop_paused_t37_1797734419
stop_paused_t48_1797735922 stop_paused_t50_1797736252 stop_paused_t6_1797723445 t1_tile2_partner_bug
t25_lobby_check t3_tile0 t3_tile1 t3_tile2 t3_tile3 t3_tile3_p1_bug t3_tile4 t52_lobby_probe
t67_aptitude_staged t6_tile0_bug tile2_hint_bug cultivation_lobby_gm_finals
cultivation_lobby_race_day cultivation_lobby_senior cultivation_lobby_summer
event_choice_fuzzy_title event_choice_gm_3goddess race_entry_gur race_entry_list
race_entry_list_finals race_entry_list_night race_entry_wbc training_akikawa
training_bottle_orange_bg training_pool_cyan_bg training_power training_wit";
const DIM: &str = "
larc_17_ss_step1 larc_17_ss_step2 inheritance inheritance_senior";
const EXTRA: &str = "
after_1h_state check_takeover mumu_ps_1 mumu_ps_2 pt_1 pt_2 pt_3 pt_4";
const KEY: &str = "
larc_00_opening larc_04_turn2_check larc_17_ss_step1 post_confirm_stall stall_t0_1797716456
career_cutscene_skip career_dialogue_skip_off cultivation_lobby event_choice
event_choice_gm_3goddess modal_shorten_events prep_confirm race_entry_list race_result_gm_milestone
training";

const DECODE: &str = r#"
import cv2, numpy as np, os, sys
from pathlib import Path
roots = os.environ["CURREN_CHROME_CORPUS"].split(os.pathsep)
assert len(roots) == 4
keys = sys.argv[1].split()
for root in roots:
    for path in sorted(Path(root).rglob('*.png')):
        buf = np.fromfile(path, dtype=np.uint8)
        a = cv2.imdecode(buf, 1) if buf.size else None
        if a is None:
            assert path.stem in ['mumu_seq_'+str(i) for i in range(1,5)], path
            continue
        if a.shape[:2] != (3840,2160):
            continue
        sys.stdout.buffer.write((path.stem + '\n').encode())
        sys.stdout.buffer.write(a)
        sys.stdout.buffer.write(cv2.resize(a, (720,1280), interpolation=cv2.INTER_AREA))
        if path.stem in keys:
            for w in (1440,1080,720):
                sys.stdout.buffer.write(cv2.resize(a, (w,w*16//9), interpolation=cv2.INTER_LINEAR_EXACT))
"#;

#[derive(Debug, PartialEq)]
struct Classification {
    header: Option<ModalHeaderKind>,
    active: bool,
    speed: Option<SkipSpeedState>,
    shorten: Option<ShortenState>,
    cutscene: bool,
    dialogue: bool,
    event: bool,
}

fn classify(input: &mut impl Read, width: u32) -> Classification {
    let height = width * 16 / 9;
    let mut pixels = vec![0; (width * height * 3) as usize];
    input.read_exact(&mut pixels).unwrap();
    let frame =
        Frame { frame_id: 1, captured_at_ms: 0, width, height, format: PixelFormat::Bgr8, bytes: pixels.into() };
    let mapper = ViewportMapper::from_size(width, height).unwrap();
    let facts = probe_chrome(&frame, &mapper);
    if facts.modal_header.is_some() {
        assert!(facts.clear_career_bar().is_none());
    }
    Classification {
        header: facts.modal_header.map(|h| h.kind),
        active: facts.career_bar.is_some_and(|b| b.active_log_menu),
        speed: facts.career_bar.and_then(|b| b.skip),
        shorten: facts.career_bar.and_then(|b| b.shorten),
        cutscene: facts.cutscene_skip.is_some(),
        dialogue: facts.dialogue_bubble.is_some(),
        event: fast_scene_with_chrome(&frame, &mapper, &facts).is_some(),
    }
}

#[test]
#[ignore = "private 4K PNGs, Python with OpenCV and NumPy"]
fn chrome_4k_audit_294_frames() {
    let mut child = Command::new("python").args(["-c", DECODE, KEY]).stdout(Stdio::piped()).spawn().unwrap();
    let mut input = BufReader::new(child.stdout.take().unwrap());
    let mut seen = HashSet::new();
    let mut differences = Vec::new();
    let mut speeds = [0; 3];
    let mut short = 0;
    let mut green = 0;
    let (mut total, mut modal, mut cut, mut invariant) = (0, 0, 0, 0);
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).unwrap() == 0 {
            break;
        }
        let name = line.trim();
        assert!(seen.insert(name.to_owned()), "{name}");
        let in_set = |labels: &str| labels.split_whitespace().any(|s| name == s);
        let result = classify(&mut input, 2160);
        let reduced = classify(&mut input, 720);
        if result != reduced {
            differences.push(format!("{name}: {result:?} -> {reduced:?}"));
        }
        let header = if in_set(GREEN) {
            Some(ModalHeaderKind::UmaGreen)
        } else if name == "race_result_gm_milestone" {
            Some(ModalHeaderKind::PinkMilestone)
        } else {
            None
        };
        let speed = if in_set(OFF) {
            Some(Off)
        } else if in_set(ONE) {
            Some(OneX)
        } else if in_set(TWO) || in_set(DIM) {
            Some(TwoX)
        } else {
            None
        };
        assert_eq!(result.header, header, "{name}");
        assert_eq!(result.active, speed.is_some() && !in_set(DIM), "{name}");
        green += usize::from(header == Some(ModalHeaderKind::UmaGreen));
        short += usize::from(result.shorten == Some(ShortenState::On));
        assert_ne!(result.shorten, Some(ShortenState::Off), "{name}");
        if in_set(KEY) {
            assert_eq!(
                result.event,
                matches!(name, "event_choice" | "event_choice_gm_3goddess" | "larc_04_turn2_check"),
                "{name}"
            );
        }
        assert_eq!(result.speed, speed, "{name}");
        assert_eq!(result.cutscene, in_set(CUT), "{name}");
        if !in_set(EXTRA) {
            total += 1;
            if let Some(skip) = result.speed {
                speeds[match skip {
                    Off => 0,
                    OneX => 1,
                    TwoX => 2,
                }] += 1;
            }
            modal += usize::from(result.header.is_some());
            cut += usize::from(result.cutscene);
        }
        if in_set(KEY) {
            for width in [1440, 1080, 720] {
                assert_eq!(classify(&mut input, width), result, "{name} @ {width}");
            }
            invariant += 4;
        }
    }
    assert!(child.wait().unwrap().success());
    assert!(differences.is_empty(), "{}", differences.join("\n"));
    for list in [GREEN, CUT, OFF, ONE, TWO, DIM, KEY] {
        for label in list.split_whitespace().filter(|s| !EXTRA.split_whitespace().any(|x| x == *s)) {
            assert!(seen.contains(label), "{label}");
        }
    }
    assert_eq!((total, modal, cut, invariant), (294, 58, 3, 60));
    println!("{total} baseline, {modal} headers (57 green + 1 pink), 0/236 FP, 0/{modal} active");
    assert_eq!(speeds, [2, 5, 105]);
    assert_eq!(short, 93);
    println!("Off/OneX/TwoX {speeds:?} (4 dimmed), 0 misses/FP. Cutscene {cut}/3, 0/291 FP");
    println!("Full corpus {green} green, 1 pink, {short} shorten on, no active white shorten pill");
    println!("{invariant}/60 resolution checks. All {} valid 4K PNGs checked", seen.len());
}
