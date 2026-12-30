/** Mirrors docs/API_CONTRACT.md. Field names are the JSON names. */

export type ThemeMode = "cream-cherry" | "velvet-coral";
export type StudioTab = "home" | "cultivation" | "daily" | "settings";

export type RpRecovery = "wait" | "drink_only";
export type TpRecovery = RpRecovery;
export type Stat = "speed" | "stamina" | "power" | "guts" | "wit";
export type StarFloor = "any" | "at_least2" | "only3";
export type AptitudeTag =
  | "turf"
  | "dirt"
  | "sprint"
  | "mile"
  | "medium"
  | "long"
  | "front"
  | "pace"
  | "late"
  | "end";
export type RunningStyle = "auto" | "front" | "pace" | "late" | "end" | "runaway";
export type RaceGrade = "g1" | "g2" | "g3" | "op" | "pre_op" | "maiden";
export type FiveStats = [number, number, number, number, number];

export interface ParentFilter {
  reset_before_apply: boolean;
  blue_stats: Stat[];
  blue_min_stars: StarFloor;
  blue_include_ancestors: boolean;
  red_aptitudes: AptitudeTag[];
  red_min_stars: StarFloor;
  red_include_ancestors: boolean;
  unique_trainee_id: number | null;
  unique_min_stars: StarFloor;
  unique_include_ancestors: boolean;
  favorite_marks: string[];
}

export interface StatGroup {
  label: string;
  targets: FiveStats;
  priorities: FiveStats;
}

export interface FactorGroup {
  min_blue_stars: number;
  blue_stats: number[];
  min_red_stars: number;
  red_tags: string[];
  required_white_tags: string[];
  /** Fewest stars for a white factor to count. */
  min_white_stars: number;
  /** How many of the listed ones are needed; 0 means all of them. */
  min_white_count: number;
  weight: number;
}

export interface StagedBudget {
  min_turn: number;
  max_turn: number;
  max_spend_pt: number | null;
  reserve_pt: number;
  allowed_skill_tiers: number[][];
  allow_fallback_skills: boolean;
}

export type UafModel = "shared_r83_search_fast" | "shared_r83_search";

export type OfficialPolicy = "balanced" | "stamina" | "sprint";

export type SkillBuyTiming = "after_inheritance" | "before_races" | "chosen_turns";
export type SkillBuyRule = "configured_only" | "best_value";
/** What a skill mainly does. */
export type SkillEffect =
  | "stat_speed" | "stat_stamina" | "stat_power" | "stat_guts" | "stat_wit" | "stats"
  | "speed" | "recovery" | "acceleration" | "lane" | "start" | "vision"
  | "slow" | "no_acceleration" | "restless" | "drain" | "blind" | "special";
export type SkillColor = "gold_blue" | "blue" | "green" | "gold_yellow" | "gold_red" | "yellow" | "red";
/** Which skills of a color to buy: without a condition, tied to a running style, tied to a distance. */
export interface SkillTypeRow {
  color: SkillColor;
  general: boolean;
  style: boolean;
  distance: boolean;
}
/** A missing green array stores the same rates as white, as in older schemes. */
export type StarRates = [number, number, number];
export type StarPercent = Record<"blue" | "red" | "white", StarRates> & { green?: StarRates };
export interface SkillTypes {
  order: SkillTypeRow[];
  /** Empty means any. */
  styles: Exclude<RunningStyle, "auto">[];
  distances: Extract<AptitudeTag, "sprint" | "mile" | "medium" | "long">[];
}

export interface AppConfig {
  device: {
    mumu_root: string;
    instance_index: number;
    instance_player_name: string | null;
    app_package: string;
    app_cloned_index: number;
    capture_fps: number;
  };
  server: { control_api_port: number };
  policy: { max_runs: number; allow_free_factor_reroll: boolean };
  prep: {
    trainee_id: number | null;
    borrow_card_id: number | null;
    fallback_borrow_card_ids: number[];
    deck_preset: number | null;
    preserve_current_parents_and_deck: boolean;
    tp_recovery: TpRecovery;
    require_mlb_friend: boolean;
    prefer_friend_only: boolean;
    max_friend_picker_refreshes: number;
    double_tp_event: boolean;
    event_difficulty_tier: number;
    stop_before_start: boolean;
    stop_before_skills: boolean;
    stop_before_factors: boolean;
    time_saver_mode: boolean;
    legacy_self_filter: ParentFilter;
    legacy_friend_filter: ParentFilter;
  };
  training: {
    groups: StatGroup[];
    deficit_penalty_x10: number;
    overflow_discount_pct: number;
    skill_pt_scale_pct: number | null;
  };
  scenario_extras: {
    /** Left out by the service while the original network is chosen. */
    uaf_model: UafModel;
    /** Null takes a quarter of the processor. */
    uaf_search_threads: number | null;
  };
  races: {
    enable_optional_g1: boolean;
    enable_fan_farming: boolean;
    target_fans: number;
    preferred_style: RunningStyle;
    max_alarms_per_run: number;
    /** Turn counted from 0 (as a string key) to race id. When not empty, no other optional race is run. */
    target_races_by_turn: Record<string, number>;
    /** Skip a scheduled race in the third year when the same race was won in the second. */
    skip_won_repeats: boolean;
    min_surface_aptitude_grade: string | null;
    min_distance_aptitude_grade: string | null;
    max_alarms_per_race: number;
    alarm_phase: "all" | "years1_to3" | "finals_only" | "g1_only";
    per_race_style_overrides: Record<string, RunningStyle>;
    single_front_style: RunningStyle | null;
    min_aptitude_grade: string | null;
    debut_style: RunningStyle | null;
    finals_style: RunningStyle | null;
    smart_optional_race: boolean;
    goal_check_lead_turns: number;
    follow_reservations: boolean;
    allow_consecutive: boolean | null;
  };
  events: {
    prefer_energy: boolean;
    overrides: Record<string, number>;
    pause_on_unknown: boolean;
    vitality_rules: boolean;
  };
  skill_prefs: {
    surface: "turf" | "dirt";
    avoid_double_circle: boolean;
    max_discount_only: boolean;
    must_buy_skill_ids: number[];
    banned_skill_ids: number[];
    /** The next six are left out by the service while they have their default. */
    buy_timing?: SkillBuyTiming;
    buy_rule?: SkillBuyRule;
    skill_types?: SkillTypes;
    /** How the points left after the list are spent. */
    leftover_rule?: "by_type" | "best_value";
    end_only_skill_ids?: number[];
    /** Which of the skills with the same rank is bought first. Those not in it come last. */
    skill_order?: number[];
    mid_run_buy_turns: number[];
    min_pt_to_buy: number;
    pre_race_min_sp: number | null;
    pre_race_spacing_turns: number;
    staged_budgets: StagedBudget[];
    skill_priorities: Record<string, number>;
    skip_unknown_skills: boolean;
    skip_skill_evolution: boolean;
  };
  factor_targets: {
    max_tp_per_reroll: number | null;
    stop_on_target_3star: boolean;
    blue_weights: FiveStats;
    red_weights: Record<string, number>;
    green_weight: number;
    /** By the name printed on the factor. */
    white_weights: Record<string, number>;
    /** Display order within each score, without any effect on scoring. */
    white_order?: string[];
    /** Every white factor without a weight of its own. */
    white_weight: number;
    /** Left out by the service while it has its default. */
    star_percent?: StarPercent;
    /** Factors to fix with 指定因子通行证, best first. Left out by the service while empty. */
    order?: string[];
    groups: FactorGroup[];
  };
  daily: DailyConfig;
  ops: {
    scheduled_break: { enabled: boolean; start_hhmm: string; end_hhmm: string };
    periodic_break: { enabled: boolean; run_minutes: number; rest_minutes: number };
    sleep_after_minutes: number | null;
    network_retry_delay_secs: number;
    post_run: {
      stop_at_unix_ms: number | null;
      max_consecutive_errors: number | null;
      action: "keep_open" | "idle" | "pause" | "close_app";
    };
    auto_relaunch_game: boolean;
    device_backend: "mu_mu_ipc" | "adb_fallback";
    notifications: {
      pushplus_token?: string | null;
      webhook_url: string | null;
      notify_3star_factor: boolean;
      notify_every_run_summary: boolean;
      notify_lifecycle: boolean;
    };
    active_profile: string;
    /** The pictures of the game, fetched once in the background. */
    download_pictures: boolean;
    /** Closing the window hides it behind an icon beside the clock. Left out while it is off. */
    close_to_tray?: boolean;
  };
  veteran_retain: {
    keep_blue_stats: number[];
    min_blue_stars: number;
    keep_red_tags: string[];
    min_red_stars: number;
    min_eval_rank: string | null;
    protect_favorited: boolean;
  };
  parity: {
    official_auto: boolean;
    /** `race_plan` is a plan stored in the game, from 1. Left out: keep the plan already there. */
    official: { policy: OfficialPolicy; load_race_plan: boolean; race_plan?: number | null };
    alarm_date_policy: {
      enabled: boolean;
      date_mode: "unlimited" | "denylist" | "allowlist";
      denylist_turns: (number | null)[];
      allowlist_turns: (number | null)[];
      denylist_uaf_tournament: boolean;
      allowlist_uaf_tournament: boolean;
    };
    daily: {
      legend_runner_sort: "keep_current" | "evaluation_desc";
      free_gacha_max_scans: number;
      team_trials_parfait: "off" | "on_boost_chance" | "always" | "on_gift_opponent" | "boost_or_gift";
      club_donate_unlimited: boolean;
      limited_shop_max_price: number | null;
      limited_shop_max_total_spend: number | null;
    };
    event_reward_mode: EventRewardMode;
  };
}

export type EventRewardMode = "smart" | "smart_avoid_skills" | "always_first" | "always_second";

/** Daily switches the user ticks. Presents and missions share one progress entry. */
export type DailySwitch =
  | "team_trials"
  | "daily_races"
  | "legend_race"
  | "club_shoes"
  | "limited_shop"
  | "free_gacha"
  | "claim_presents"
  | "claim_missions";

export interface DailyConfig extends Record<DailySwitch, boolean> {
  rp_recovery: RpRecovery;
  shop_whitelist: string[];
  team_trials_opponent: number;
  team_trials_rp_budget: number;
  daily_race_kind: "money" | "sp";
  difficulty: number | null;
  batch: number;
  legend_race_slot: number;
  limited_legend_race: boolean;
  club_request_shoes: boolean;
  club_donate_shoe_types: number[];
  club_request_shoe_type: number | null;
}

export type SessionRunStatus =
  | { state: "idle" | "running" | "complete" }
  | { state: "paused"; reason_code: string; detail: string; missing: MissingItem[] };

export interface CaptureSessionState {
  connected: boolean;
  instance_index: number;
  instance_id: string | null;
  backend: string | null;
  width: number;
  height: number;
  viewport_ver: number;
  last_frame_id: number | null;
  last_scene: string;
  last_frame_stable: boolean;
  last_error: string | null;
}

export interface GameSnapshot {
  identity: { instance_id: string; run_id: string; source_epoch: number; commit_seq: number };
  source: "vision" | "none";
  scene: string;
  turn: number;
  max_turn: number;
  input_rev: number;
  vital: number;
  mood: number;
  skill_pt: number;
  five_status: FiveStats;
  has_illness: boolean;
  conversion_phase: string;
  conversion_ready: boolean;
  fresh: boolean;
  /** A value may be shown only while its flag is true. */
  validity: {
    five_status: [boolean, boolean, boolean, boolean, boolean];
    vital: boolean;
    mood: boolean;
    turn: boolean;
    skill_pt: boolean;
    illness: boolean;
  } | null;
}

export interface DecisionAdvice {
  identity: GameSnapshot["identity"];
  input_rev: number;
  engine: string;
  source: "model";
  action: { train: number; kind: string; label: string };
  candidates: {
    action_key: string;
    label: string;
    train: number;
    score: number;
    stdev: number;
    raw_rating_mean: number | null;
  }[];
  elapsed_ms: number;
}

export type DailyTaskKind =
  | "team_trials"
  | "daily_races"
  | "legend_race"
  | "club_shoes"
  | "limited_shop"
  | "presents_and_missions"
  | "free_gacha";
export type DailyAction = "start" | "start_then_career" | "stop";

export type DailyTaskStatus =
  | { status: "pending" | "active" | "completed" }
  | { status: "skipped_no_work" | "skipped_no_tickets" | "skipped_closed"; reason_code: string; detail: string }
  | { status: "deferred"; due_ms: number; reason_code: string; detail: string }
  | { status: "paused" | "unavailable"; reason_code: string; detail: string };

export interface DailyTaskProgress {
  kind: DailyTaskKind;
  status: DailyTaskStatus;
  attempts: number;
  consumed_count: number;
}

export interface SkillPlanSummary {
  total_cost: number;
  score: number;
  purchase_order: { skill_id: number; cost: number }[];
  note: string;
  degradation_reason?: string;
  degradation_detail?: string;
  warnings?: string[];
}

export interface RecognitionStatus {
  solver_tier: string;
  swept_slots: number;
  target_slots: number;
  deck_identified: boolean;
  tracking_from_turn1: boolean;
  missing_fields: string[];
  missing_cards: { card_id: number; limit_break: number }[];
  degradation_reason?: string;
  degradation_detail?: string;
}

export type UafColor = "blue" | "red" | "yellow";

export interface UafTurnState {
  /** Color index * 5 + stat index; colors are blue, red, yellow. */
  sport_levels: (number | null)[];
  color_totals: (number | null)[];
  consultations_remaining: number | null;
  training_colors: (UafColor | null)[];
  heat_active: (boolean | null)[];
  input_rev: number;
}

export interface ConsumableTx {
  tx_id: number;
  kind: string;
  action_key: string;
  commit_seq: number;
  state: "intended" | "dispatched" | "reconciled";
  receipt_note: string | null;
}

export type PendingTxResolution = "confirmed_completed" | "confirmed_not_applied";

export interface PendingTxReviewRequest {
  tx_id: number;
  action_key: string;
  instance_id: string;
  account_id?: string;
  outcome: PendingTxResolution;
  evidence: string;
}

/** One thing the advice still needs. `slot` counts from 0. */
export interface MissingItem {
  code: string;
  slot?: number;
  /** Without it there is no training advice; otherwise the advice is only less accurate. */
  blocking: boolean;
}

/** Advice while the user plays. The script never taps in this state. */
export type FollowKind =
  | "train" | "consult" | "rest" | "outing" | "race" | "tournament"
  | "outing_friend" | "outing_alone" | "style" | "retry" | "give_up" | "close";
export interface FollowSwap {
  from: UafColor;
  to: UafColor;
}
export interface FollowReason {
  code: string;
  value?: number;
}
export interface FollowOption {
  kind: FollowKind;
  slot: number | null;
  label: string | null;
  swaps: FollowSwap[];
  /** Points the search puts it behind the advised one, below 0 for a race that is better. Null when it was never played out. */
  behind: number | null;
  chosen: boolean;
}
export interface FollowAdvice {
  kind: FollowKind;
  slot: number | null;
  label: string | null;
  swaps: FollowSwap[];
  reasons: FollowReason[];
  options: FollowOption[];
}
/** The one tap that brings the missing reading, or carries out the advice. */
export interface FollowStep {
  code: string;
  slot?: number;
}

/** One training of this turn. What has not been read is null. */
export interface FollowTile {
  color: UafColor | null;
  /** Levels its own sport gains. */
  level_gain: number | null;
  gains: (number | null)[];
  skill_points: number | null;
  failure_rate: number | null;
  /** Percent of the vitality bar. */
  vitality: number | null;
  partners: { card_type: number | null; bond: number | null; hint: boolean; friendship: boolean }[];
  open: boolean;
}
export interface FollowStatus {
  encounter_choices?: [FollowAdvice, FollowAdvice];
  phase: "waiting" | "collecting" | "searching" | "ready";
  turn: number | null;
  advice: FollowAdvice | null;
  next: FollowStep | null;
  missing: MissingItem[];
  /** The event on screen. `answer` is the place of the option among the choices of the CatalogEvent. */
  event: { id: number | null; name: string; options: { label: string; answer: number | null }[] } | null;
  goal: FollowGoal | null;
  /** The goal that few days are left for. The player decides whether to race for it. */
  goal_due: "first_win" | "fans" | "places" | null;
  /** She has a bad condition and the infirmary takes her. The player decides whether to go. */
  infirmary: boolean;
  /** Speed, stamina, power, guts and wit, on the pages where a turn is chosen. */
  board: FollowTile[] | null;
}
/** Finish `rank` or better `count` times in races of `grade` or higher, up to turn `deadline`. */
export interface FollowGoal {
  grade: RaceGrade;
  rank: number;
  count: number;
  /** Null while a turn that can have counted was not seen. */
  done: number | null;
  deadline: number;
}

export interface FactorPoints {
  kind: "blue" | "red" | "green" | "white";
  /** Stat or aptitude key for blue and red, the printed name otherwise. */
  name: string;
  stars: number;
  points: number;
}

export interface FactorChoiceRoll {
  index: number;
  title: string | null;
  total: number;
  qualified: boolean;
  group_points: number;
  factors: FactorPoints[];
}

export interface FactorChoice {
  chosen: number;
  rolls: FactorChoiceRoll[];
}

export interface LuckPoint {
  turn: number;
  /** Estimated ending score at the first completed search on this turn. */
  projected_score?: number;
  total: number;
  /** Starts a new segment if no previous result could be compared. */
  joined: boolean;
  /** Absent on the first point, measured intervals and older reports. */
  gap?: string;
}

export interface CareerReport {
  number: number | null;
  trainee_id: number | null;
  elapsed_ms: number | null;
  first_turn: number | null;
  finished_ms: number;
  stats: FiveStats | null;
  skills: { id: number; cost: number | null }[];
  skill_spent: number | null;
  factors: FactorChoice | null;
  luck: LuckPoint[];
}

export interface CareerView {
  luck: LuckPoint[];
  previous: CareerReport | null;
  today: [number, number] | null;
  scoring: boolean;
}

export interface EnginePublicSnapshot {
  /** Goes up with every change of the settings, whoever made it. */
  config_rev: number;
  active_source: "vision" | "none";
  source_epoch: number;
  target_instance_index: number;
  run_status: SessionRunStatus;
  capture: CaptureSessionState;
  game: GameSnapshot | null;
  active_consumable: ConsumableTx | null;
  active_consumable_instance_id?: string;
  active_consumable_unverified_endpoint: boolean;
  active_tool: string | null;
  latest_ai_advice: DecisionAdvice | null;
  /** What the script does right now. Only a declared wait is shown. */
  latest_flow_intent: { kind: string; reason?: string } | null;
  /** The long wait the session is in. It stays while the picture moves. */
  waiting: string | null;
  follow: FollowStatus | null;
  latest_skill_plan: SkillPlanSummary | null;
  latest_factor_choice: FactorChoice | null;
  career: CareerView;
  ops_decision: string | null;
  daily_active: boolean;
  daily_progress: DailyTaskProgress[];
  sidecars_ready: {
    ocr_engine: boolean;
    game_catalog: boolean;
    uaf_model: boolean;
    skill_models: boolean;
  };
  vision_parity: RecognitionStatus | null;
  uaf: UafTurnState | null;
  art_pack: ArtPackStatus;
  update: UpdateDownload;
}

/** A new version of the program, from the download to its first start. */
export interface UpdateDownload {
  /** installing: the program closes now. installed: this is the first start after an update. */
  state: "none" | "loading" | "ready" | "installing" | "installed" | "failed";
  version: string | null;
  received_bytes: number;
  total_bytes: number;
  reason_code: string | null;
  /** False for a copy that was not installed, and in the browser window. */
  can_install: boolean;
}

/** The pictures of the game that the program fetches by itself. */
export interface ArtPackStatus {
  /** none: this release has no address to fetch them from. */
  state: "none" | "loading" | "ready" | "failed" | "off";
  /** The installed pack, which can be an older one in every state. */
  version: number | null;
  received_bytes: number;
  total_bytes: number;
  reason_code: string | null;
}

export interface MuMuInstanceInfo {
  index: number;
  name: string;
  player_name: string | null;
  is_android_started: boolean;
}

export interface PreflightReport {
  elevated_admin: boolean;
  dpi_pmv2_enabled: boolean;
  webview2_detected: boolean;
  webview2_version: string | null;
  msvc_crt_loadable: boolean;
  ort_dll_found: boolean;
  ocr_models_found: boolean;
  game_data_found: boolean;
  scene_signatures_found: boolean;
  support_signatures_found: boolean;
  skill_models_found: boolean;
  uaf_model_found: boolean;
  resolved_paths: Record<string, string>;
  missing_hints: string[];
}

export interface BootstrapInfo {
  version: string;
  repository_url?: string;
  api_base_url: string;
  ws_control_url: string;
  ws_frames_url: string;
  control_token: string;
  preflight: PreflightReport;
}

export interface UpdateCheckState {
  state: "idle" | "checking" | "current" | "newer" | "failed";
  current: string;
  newer: string | null;
  releaseUrl: string | null;
}

export interface AppNotice {
  id: string;
  title: string;
  body: string;
  tone: "info" | "warn";
  url?: string | null;
  published_at?: string | null;
}

export type RaceSchedulesMap = Record<string, Record<string, number>>;

export interface FrameHeader {
  instance_id: string;
  mime: string;
}

export interface DiagnosticEvent {
  ts_ms: number;
  scene: string;
  action_summary: string;
  stall_level: string;
  note: string;
}

export interface CatalogCard {
  id: number;
  name: string;
  nickname: string;
  character_name?: string | null;
  /** Support cards only: 0 to 4 follow the stats, 5 is friend, 6 is group. */
  card_type?: number | null;
  /** 1 is R, 2 is SR, 3 is SSR. */
  rarity?: number | null;
}

export interface CatalogSkill {
  id: number;
  name: string;
}

/** A skill the shop can offer. Without styles and distances it works in every race. */
export interface CatalogShopSkill extends CatalogSkill {
  color: SkillColor;
  effect: SkillEffect;
  /** Its picture in the game. */
  icon: number;
  styles: SkillTypes["styles"];
  distances: SkillTypes["distances"];
}

export interface CatalogRace {
  id: number;
  name: string;
  grade: string;
  distance: number;
  distance_type?: string;
  surface: string;
  track?: string;
  required_fans?: number;
  /** Counted from 0. */
  turns?: number[];
}

/** A white factor by its printed name. It has no id of its own. */
export interface CatalogFactor {
  name: string;
  category: "skill" | "race" | "scenario";
}

/** What an answer brings. The numbers are 0 when it does not change them. */
export interface EventResult {
  energy_delta: number;
  mood_delta: number;
  skill_pt: number;
  stats_sum: number;
  stats: FiveStats;
  bond_delta: number;
  hint_lv: number;
  has_skill_hint: boolean;
  skill_names: string[];
  /** Learned on the spot, without skill points. */
  learned_skills: string[];
  /** Numbers of the client, named in lib/eventEffects.ts. */
  conditions: number[];
  /** It comes only sometimes; of two numbers one comes. */
  conditions_by_chance: boolean;
  has_good_buff: boolean;
  has_bad_buff: boolean;
  cures_illness: boolean;
  ends_chain: boolean;
  max_energy_delta: number;
  /** Levels of all sports of U.A.F. */
  sport_level_delta: number;
  /** The character can come along on outings from now on. */
  opens_outings: boolean;
  unique_lv_up: boolean;
  /** What the numbers cannot say, such as a random stat. */
  notes: string[];
}

export interface CatalogEvent {
  id: number;
  name: string;
  owner: "scenario" | "trainee" | "support";
  /** Empty for the scenario. */
  owner_name: string;
  /** From top to bottom, as in the game. */
  choices: (EventResult & { option: string; failure: EventResult | null })[];
}

export interface CatalogItemMap {
  events: CatalogEvent;
  trainees: CatalogCard;
  supports: CatalogCard;
  skills: CatalogSkill;
  shop_skills: CatalogShopSkill;
  courses: CatalogRace;
  factors: CatalogFactor;
}
export type CatalogKind = keyof CatalogItemMap;
/** Kinds that settings store by id. */
export type CatalogIdKind = Exclude<CatalogKind, "factors">;
