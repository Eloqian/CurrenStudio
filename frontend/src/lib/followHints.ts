import type { FollowTile, MissingItem } from "../types/studio";
import { STATS, UAF_COLORS, UAF_COLOR_ORDER } from "./labels.ts";

/** Parts of one training's details. They are read together when that training is selected. */
const TRAINING_CODES = new Set(["training_slot", "training_gain", "training_skill_points", "training_failure_rate", "training_preview"]);

type Hint = string | ((slots: number[]) => string);

const list = (slots: number[], name: (slot: number) => string) => slots.map(name).join("、");
const stats = (slots: number[]) => list(slots, (slot) => STATS[slot]?.label ?? "");
const cards = (slots: number[]) => `第 ${list(slots, (slot) => String(slot + 1))} 张卡`;
const colors = (slots: number[]) => list(slots, (slot) => UAF_COLORS[UAF_COLOR_ORDER[slot]]?.label ?? "");

const REREAD_DECK = "打开“编成信息”看一下";

/** What is missing and what the user can open to supply it. Codes are listed in docs/API_CONTRACT.md. */
const HINTS: Record<string, Hint> = {
  turn_date: "没看到现在的日期，回到养成主界面",
  vitality: "没看到体力，回到养成主界面",
  mood: "没看到干劲，回到养成主界面",
  stat_value: (s) => `没看清${stats(s)}的数值，回到养成主界面`,
  skill_points: "没看到技能点，回到养成主界面",
  training_restriction: "没看清哪些训练能选，打开训练页",
  training_person: (s) => `${stats(s)}训练的伙伴头像还没确认`,
  training_color: (s) => `没看清${stats(s)}训练是什么项目，打开训练页`,
  consultation_count: "没看到还能商量几次，打开训练页",
  trainee_identity: "还不知道是哪个角色，打开“编成信息”看一次，这一局都会记住",
  deck_overview: "还不知道用了哪些卡，打开“编成信息”看一次，这一局都会记住",
  career_changed: "和记住的角色或卡组对不上，打开“编成信息”核对一下",
  support_card_id: (s) => `没认出${cards(s)}，${REREAD_DECK}`,
  support_limit_break: (s) => `没看清${cards(s)}突破了几次，${REREAD_DECK}`,
  support_card_effects: (s) => `${cards(s)}还没有数据，需要等卡莲更新`,
  trainee_growth: "还没有这个角色的成长数据，需要等卡莲更新",
  race_calendar: "还没有这个角色的目标赛程，需要等卡莲更新",
  model_unavailable: "推演文件缺失或损坏，请查看“设置 > 诊断信息”",
  model_inference_failed: "AI 模型运行出错，详情在“设置 > 诊断信息”",
  no_legal_actions: "这回合没有能选的行动",
  max_vitality: "体力上限，在养成主界面",
  stat_cap: (s) => s.length ? `${stats(s)}的上限，在养成主界面` : "五项属性上限对不上，回养成主界面再看一下",
  sport_level: (s) => (s.length ? `${s.length} 个项目的等级，打开项目总览` : "项目等级和三色总等级对不上，打开项目总览"),
  heat_charges: (s) => `${colors(s)}的热血次数，在训练页`,
  previous_turn_action: "上回合是否训练过还不确定，看完可选训练后会比较两种情况",
  tournament_wins: "之前大会的胜负，打开一次项目总览",
  tournament_wins_lost: "之前大会的胜负记录不全，读完本回合后会比较不同胜场下的选择",
  training_vital_change: (s) => `${stats(s)}训练会用多少体力，点开它看一下`,
  training_level_gain: (s) => `${stats(s)}训练的项目等级增量还需核对`,
  training_partner_multiplier: (s) => `${stats(s)}训练的伙伴加成，点开它看一下`,
  support_bond: (s) => `${cards(s)}的羁绊，点开有它在的训练`,
  npc_bonds: (s) => `点开${stats(s)}训练，查看理事长或记者的羁绊。没带都留岐凉花的协助卡时，也要看她的羁绊`,
  aptitudes: "角色适性，打开能力详情看一下，用来算目标还剩几天能跑",
  conditions: "身上的状态，打开“能力详情”翻到底",
  blue_factors: "蓝色因子还不确定，会按可能的组合推演",
  friend_stage: "还没确认都留岐凉花的外出进度",
  friend_encounter: "还没确认是否和都留岐凉花一起训练过。她出现时，停在她所在的训练格看羁绊。",
  color_totals: "三种颜色的总等级，在养成主界面",
  race_list_unread: "没看清比赛列表，先停一下",
  retry_count: "不知道已经重赛几次，打开重赛页看一下",
  game_data_missing: "缺少游戏数据，请再运行一次安装程序",
};

/** Trainings whose details have not been read this turn, counted from 0. */
const TILE_DETAILS = new Set([...TRAINING_CODES, "training_person", "training_level_gain", "training_vital_change", "training_partner_multiplier", "npc_bonds"]);

export const unseenTrainings = (missing: readonly MissingItem[]): Set<number> =>
  new Set(missing.flatMap(({ code, slot }) => TILE_DETAILS.has(code) && slot !== undefined ? [slot] : []));

/** One line per kind of missing item. Trainings have their own checklist. */
export function missingHints(missing: readonly MissingItem[], board?: readonly FollowTile[] | null): string[] {
  const slots = new Map<string, number[]>();
  const identifying = missing.some(({ code }) => code === "trainee_identity");
  const checkingCaps = missing.some(({ code }) => code === "stat_cap");
  for (const { code, slot } of missing) {
    if (identifying && (code === "trainee_growth" || code === "race_calendar")) continue;
    if (TRAINING_CODES.has(code) || (checkingCaps && code === "blue_factors")) continue;
    const found = slots.get(code) ?? [];
    if (slot !== undefined) found.push(slot);
    slots.set(code, found);
  }
  const gains = STATS.flatMap((stat, i) => {
    const tiles = missing.flatMap(({ code, slot }) =>
      code === "training_gain" && slot !== undefined && board?.[slot]?.gains[i] === null ? [slot] : []);
    return tiles.length ? [`没看清${stats(tiles)}训练的${stat.label}增量`] : [];
  });
  return gains.concat([...slots].map(([code, found]) => {
    const hint = HINTS[code] ?? `有一项没读到（${code}）`;
    return typeof hint === "string" ? hint : hint(found);
  }));
}
