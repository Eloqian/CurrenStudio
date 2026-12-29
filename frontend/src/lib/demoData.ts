import type { CatalogItemMap, CatalogKind, EnginePublicSnapshot, FiveStats } from "../types/studio";
import type { ActivityEntry } from "./activity";
import { createDefaultConfig, createEmptySnapshot } from "./defaults";

export type DemoCatalog = { [K in CatalogKind]: CatalogItemMap[K][] };

/** Made-up entries: ids are outside the game's ranges, so they can never match real data. */
const demoResult = { energy_delta: 0, mood_delta: 0, skill_pt: 0, stats_sum: 0, stats: [0, 0, 0, 0, 0] as FiveStats, bond_delta: 0, hint_lv: 0, has_skill_hint: false, skill_names: [], learned_skills: [], conditions: [], conditions_by_chance: false, has_good_buff: false, has_bad_buff: false, cures_illness: false, ends_chain: false, max_energy_delta: 0, sport_level_delta: 0, opens_outings: false, unique_lv_up: false, notes: [], failure: null };
const demoCatalog: DemoCatalog = {
  events: [
    { id: 81, name: "示例事件", owner: "trainee", owner_name: "示例角色甲", choices: [
      { ...demoResult, option: "示例选项甲", energy_delta: 10 },
      { ...demoResult, option: "示例选项乙", stats: [0, 0, 10, 0, 0], stats_sum: 10 },
    ] },
  ],
  trainees: [
    { id: 1, name: "示例服装", nickname: "", character_name: "示例角色甲" },
    { id: 2, name: "示例服装", nickname: "", character_name: "示例角色乙" },
  ],
  supports: [
    { id: 11, name: "示例卡面", nickname: "", character_name: "示例协助卡甲", card_type: 0, rarity: 3 },
    { id: 12, name: "示例卡面", nickname: "", character_name: "示例协助卡乙", card_type: 4, rarity: 3 },
  ],
  skills: [
    { id: 21, name: "示例技能甲" },
    { id: 22, name: "示例技能乙" },
  ],
  shop_skills: [
    { id: 61, name: "示例回体力", color: "blue", effect: "recovery", icon: 0, styles: [], distances: ["long"] },
    { id: 62, name: "示例大回体力", color: "gold_blue", effect: "recovery", icon: 0, styles: [], distances: [] },
    { id: 63, name: "示例赛场○", color: "green", effect: "stat_stamina", icon: 0, styles: [], distances: [] },
    { id: 64, name: "示例诀窍○", color: "green", effect: "stat_wit", icon: 0, styles: ["late"], distances: [] },
    { id: 65, name: "示例加速", color: "yellow", effect: "acceleration", icon: 0, styles: [], distances: [] },
    { id: 66, name: "示例弯道○", color: "yellow", effect: "speed", icon: 0, styles: ["late"], distances: [] },
    { id: 67, name: "示例直线○", color: "yellow", effect: "speed", icon: 0, styles: [], distances: ["long"] },
    { id: 68, name: "示例大加速", color: "gold_yellow", effect: "acceleration", icon: 0, styles: ["pace", "late"], distances: [] },
    { id: 69, name: "示例干扰", color: "red", effect: "drain", icon: 0, styles: [], distances: [] },
    { id: 70, name: "示例大干扰", color: "gold_red", effect: "slow", icon: 0, styles: [], distances: [] },
  ],
  factors: [
    ...["示例回体力", "示例赛场○", "示例诀窍○", "示例加速", "示例弯道○", "示例直线○", "示例干扰"].map((name) => ({
      name,
      category: "skill" as const,
    })),
    { name: "示例比赛 1", category: "race" },
  ],
  courses: Array.from({ length: 24 }, (_, i) => ({
    id: 31 + i,
    name: `示例比赛 ${i + 1}`,
    grade: (["GⅠ", "GⅡ", "GⅢ"] as const)[i % 3],
    distance: [1200, 1600, 2000, 3000][i % 4],
    distance_type: ["短距离", "英里", "中距离", "长距离"][i % 4],
    surface: i % 5 === 4 ? "泥地" : "草地",
    track: "示例赛场",
    required_fans: 1000 * (i + 1),
    turns: i < 11 ? [13 + i, 37 + i, 61 + i] : [13 + i, 37 + i].filter((turn) => turn >= 24),
  })),
};

/** Sample screen contents for trying the interface. Nothing here reaches an emulator. */
export function createDemoState() {
  const empty = createEmptySnapshot();
  const identity = { instance_id: "demo", run_id: "demo", source_epoch: 1, commit_seq: 40 };
  const snapshot: EnginePublicSnapshot = {
    ...empty,
    active_source: "vision",
    run_status: { state: "idle" },
    capture: { ...empty.capture, connected: true, instance_index: 0, instance_id: "demo" },
    sidecars_ready: { ocr_engine: true, game_catalog: true, uaf_model: true, skill_models: true },
    game: {
      identity,
      source: "vision",
      scene: "demo",
      turn: 40,
      max_turn: 78,
      input_rev: 1,
      vital: 62,
      mood: 5,
      skill_pt: 540,
      five_status: [612, 498, 547, 301, 344],
      has_illness: false,
      conversion_phase: "",
      conversion_ready: false,
      fresh: true,
      validity: {
        five_status: [true, true, true, true, true],
        vital: true,
        mood: true,
        turn: true,
        skill_pt: true,
        illness: true,
      },
    },
    latest_ai_advice: {
      identity,
      input_rev: 1,
      engine: "demo",
      source: "model",
      action: { train: 0, kind: "train_0", label: "速度训练" },
      candidates: [
        { action_key: "speed", label: "速度训练", train: 0, score: 41.2, stdev: 3, raw_rating_mean: null },
        { action_key: "power", label: "力量训练", train: 2, score: 38.6, stdev: 3, raw_rating_mean: null },
        { action_key: "wit", label: "智力训练", train: 4, score: 33.9, stdev: 3, raw_rating_mean: null },
        { action_key: "rest", label: "休息", train: 5, score: 21.4, stdev: 3, raw_rating_mean: null },
      ],
      elapsed_ms: 12,
    },
    latest_factor_choice: {
      chosen: 1,
      rolls: [
        {
          index: 0, title: "原因子", total: 465, qualified: true, group_points: 0,
          factors: [
            { kind: "blue", name: "speed", stars: 2, points: 120 },
            { kind: "red", name: "medium", stars: 3, points: 320 },
            { kind: "green", name: "示例固有", stars: 1, points: 20 },
            { kind: "white", name: "示例因子甲", stars: 1, points: 5 },
          ],
        },
        {
          index: 1, title: "新因子1", total: 875, qualified: true, group_points: 100,
          factors: [
            { kind: "blue", name: "stamina", stars: 3, points: 720 },
            { kind: "red", name: "turf", stars: 1, points: 40 },
            { kind: "white", name: "示例因子甲", stars: 2, points: 15 },
          ],
        },
      ],
    },
    daily_progress: [
      { kind: "presents_and_missions", status: { status: "completed" }, attempts: 1, consumed_count: 0 },
      { kind: "daily_races", status: { status: "pending" }, attempts: 0, consumed_count: 0 },
    ],
    uaf: {
      sport_levels: [5, 3, 6, 4, 3, 2, 4, 5, 3, 3, 4, 4, 3, 5, 3],
      color_totals: [21, 17, 19],
      consultations_remaining: 3,
      training_colors: ["blue", "red", "blue", "yellow", "red"],
      heat_active: [false, false, false],
      input_rev: 1,
    },
  };

  const sample = [0, -60, 110, 185, 13, -80, 154, 75, 260, 224, 401, 354, 490, 412, 555, 630];
  const luck = sample.map((total, i) => ({ total, turn: 1 + Math.round(i * 39 / 15), joined: i > 0 }));
  snapshot.career = {
    luck, today: [-245, 630], scoring: false,
    previous: {
      number: 1, trainee_id: 1, first_turn: 1, elapsed_ms: 1_420_000, finished_ms: Date.now(),
      stats: [1380, 851, 1103, 904, 950], skills: [{ id: 67, cost: 85 }, { id: 68, cost: 125 }],
      skill_spent: 210, factors: snapshot.latest_factor_choice,
      luck: luck.map((point, i) => ({ ...point, turn: 1 + Math.round(i * 76 / 15) })),
    },
  };
  const config = createDefaultConfig();
  config.prep.trainee_id = 1;
  config.prep.borrow_card_id = 11;
  config.races.target_races_by_turn = { 22: 40, 28: 46, 34: 52, 37: 31, 46: 40, 61: 31, 70: 40 };
  config.daily.claim_presents = true;
  config.daily.daily_races = true;

  const now = Date.now();
  const activity: ActivityEntry[] = [
    { id: -1, at: now - 20_000, tone: "info", text: "已停止" },
    { id: -2, at: now - 60_000, tone: "info", text: "第二年 8 月后半，练速度" },
    { id: -3, at: now - 1_500_000, tone: "ok", text: "开始运行" },
  ];

  return { snapshot, config, activity, demoCatalog, instances: [{ index: 0, name: "演示模拟器", player_name: null, is_android_started: true }], profiles: ["default"], logs: [] };
}
