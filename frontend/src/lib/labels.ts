import type {
  AppConfig,
  AptitudeTag,
  DailySwitch,
  DailyTaskKind,
  RunningStyle,
  UafColor,
} from "../types/studio";

export const STATS = [
  { key: "speed", label: "速度", short: "速", color: "#3b82f6" },
  { key: "stamina", label: "耐力", short: "耐", color: "#ef5372" },
  { key: "power", label: "力量", short: "力", color: "#f59e0b" },
  { key: "guts", label: "毅力", short: "毅", color: "#ec4899" },
  { key: "wit", label: "智力", short: "智", color: "#10b981" },
] as const;

/** Indexed by card_type. */
export const CARD_TYPES = [
  ...STATS.map(({ label, color }) => ({ label, color: color as string })),
  { label: "友人", color: "#8b5cf6" },
  { label: "团队", color: "#0ea5e9" },
];
export const RARITY_LABELS = ["", "R", "SR", "SSR"] as const;

export const MOOD_LABELS: Record<number, string> = {
  1: "极差",
  2: "不佳",
  3: "普通",
  4: "良好",
  5: "绝佳",
};

export const STYLE_LABELS: Record<RunningStyle, string> = {
  auto: "自动",
  runaway: "大逃",
  front: "领跑",
  pace: "跟前",
  late: "居中",
  end: "后追",
};

export const APTITUDE_LABELS: Record<AptitudeTag, string> = {
  turf: "草地",
  dirt: "泥地",
  sprint: "短距离",
  mile: "英里",
  medium: "中距离",
  long: "长距离",
  front: "领跑",
  pace: "跟前",
  late: "居中",
  end: "后追",
};

/** Names follow resources/vision_refs/uaf_cn_lexicon.json; index is stat order. */
export const UAF_COLORS: Record<UafColor, { label: string; cssVar: string; sports: readonly string[] }> = {
  blue: {
    label: "球类",
    cssVar: "var(--cs-uaf-blue)",
    sports: ["机枪接球", "魔鬼水球", "泰山扣篮", "无限颠球", "狙击掷球"],
  },
  red: {
    label: "格斗",
    cssVar: "var(--cs-uaf-red)",
    sports: ["神速空手道", "猛推巨石", "推掌击桩", "巨力投掷", "音速击剑"],
  },
  yellow: {
    label: "自由",
    cssVar: "var(--cs-uaf-yellow)",
    sports: ["究极跳远", "悬垂攀岩", "动感链球", "潜艇闭气", "特技弓箭"],
  },
};
export const UAF_COLOR_ORDER: readonly UafColor[] = ["blue", "red", "yellow"];

export const DAILY_TASK_LABELS: Record<DailyTaskKind, { label: string }> = {
  team_trials: { label: "团队竞技场" },
  daily_races: { label: "日常赛事" },
  legend_race: { label: "传奇赛事" },
  club_shoes: { label: "社团跑鞋" },
  limited_shop: { label: "限时特卖" },
  presents_and_missions: { label: "礼物和任务" },
  free_gacha: { label: "免费招募" },
};

/** In the order the engine runs them. The shop is left out: buying has not been verified on a device. */
export const DAILY_TASKS: readonly { key: DailySwitch; kind: DailyTaskKind; label: string; hint: string }[] = [
  { key: "team_trials", kind: "team_trials", label: "团队竞技场", hint: "把现有的 RP 打完，不喝恢复药，自动跳过比赛动画。游戏里的“缩短版”没开时会帮你打开，之后一直开着" },
  { key: "daily_races", kind: "daily_races", label: "日常赛事", hint: "用完当天的票，出场的是游戏里上次用的马" },
  { key: "legend_race", kind: "legend_race", label: "传奇赛事", hint: "用完当天的票，一直打你指定的对手最难的一场，出场的是上次用的马" },
  { key: "club_shoes", kind: "club_shoes", label: "社团跑鞋", hint: "求鞋和捐鞋，种类自己选" },
  { key: "free_gacha", kind: "free_gacha", label: "免费招募", hint: "只抽免费的，不用票也不花萝卜" },
  { key: "claim_presents", kind: "presents_and_missions", label: "领取礼物和任务奖励", hint: "领取礼物箱和已完成任务的奖励，放在最后做" },
];

/** The tasks that will do something. The two shoe settings are empty at first. */
export const pickedDailies = (daily: AppConfig["daily"]) =>
  DAILY_TASKS.filter(({ key }) => daily[key] && (key !== "club_shoes" || shoesChosen(daily)));

export const shoesChosen = (daily: AppConfig["daily"]): boolean =>
  daily.club_request_shoe_type !== null || daily.club_donate_shoe_types.length > 0;

/** Shoe n is entry n - 1. */
export const SHOE_TYPES = ["短距离", "英里", "中距离", "长距离", "泥地"] as const;

const CONSUMABLE_LABELS: Record<string, string> = {
  commit_training: "训练",
  purchase_skill: "购买技能",
  reroll_factor: "重抽因子",
  use_stamina_item: "使用恢复道具",
  buy_shop_item: "购买商店物品",
  use_alarm_clock: "使用闹钟",
  use_gacha_ticket: "免费招募",
};

export const consumableLabel = (kind: string): string => CONSUMABLE_LABELS[kind] ?? "使用道具";

export const CATALOG_MISSING = "缺少游戏名称数据，现在不能选。已经选好的仍然有效。";

/** The profile a new installation starts with has no name of its own. */
export const profileName = (name: string): string => (name === "default" ? "默认" : name);

const RESERVED_SLOT_NAMES = new Set(["AUX", "CON", "PRN", "NUL", "IMPORT", "EXPORT"]);
const FORBIDDEN_SLOT_CHARS = /[<>:"/\\|?*\u0000-\u001f]/;

/** Mirrors backend `valid_profile_slug` so Chinese and readable preset names work identically everywhere. */
export function isValidNamedSlot(name: string): boolean {
  if (!name || name !== name.trim() || name.endsWith(".") || name === "." || name.includes("..")) return false;
  const len = Array.from(name).length;
  if (len < 1 || len > 40) return false;
  if (FORBIDDEN_SLOT_CHARS.test(name)) return false;
  const upper = name.toUpperCase();
  if (RESERVED_SLOT_NAMES.has(upper)) return false;
  if (/^(COM|LPT)[1-9]$/.test(upper)) return false;
  return true;
}
