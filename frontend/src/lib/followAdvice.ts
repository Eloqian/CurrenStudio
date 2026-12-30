import type { DecisionAdvice, FollowAdvice, FollowGoal, FollowOption, FollowReason, FollowStatus, FollowStep, FollowSwap } from "../types/studio";
import { MOOD_LABELS, STATS, STYLE_LABELS, UAF_COLORS } from "./labels";

const stat = (slot: number | null | undefined) => (slot === null || slot === undefined ? "" : (STATS[slot]?.label ?? ""));
const color = (key: FollowSwap["from"]) => UAF_COLORS[key].label;

export const swapText = ({ from, to }: FollowSwap) => `${color(from)}换成${color(to)}`;

/** After a swap the advice is ready, but comparing linked trainings may still need previews. */
export function luckPreviewHint({ phase, advice, board }: FollowStatus): string | null {
  if (phase !== "ready" || advice?.kind !== "train" || advice.slot === null || !board ||
      !advice.reasons.some((r) => r.code === "chosen_with_swap")) return null;
  const target = board[advice.slot]?.color;
  if (!target) return null;
  const unseen = board.flatMap((tile, i) =>
    i !== advice.slot && tile.open && tile.color === target && tile.gains.includes(null) ? [stat(i)] : []);
  return unseen.length ? `换色后还没读全${unseen.join("、")}的收益，这段胡度可能留空。` : null;
}

const styleName = (key: string | null) => (key && key in STYLE_LABELS ? STYLE_LABELS[key as keyof typeof STYLE_LABELS] : "");

/** What the script chose, in the words of the advice. `train_2_xt1` swaps colors before it trains. */
export function actionTitle({ kind, train }: DecisionAdvice["action"]): string {
  if (kind.startsWith("train_")) return adviceTitle({ kind: kind.includes("_xt") ? "consult" : "train", slot: train, label: null });
  return adviceTitle({ kind: kind as FollowAdvice["kind"], slot: null, label: null });
}

/** The move in one line. Kinds are listed in docs/API_CONTRACT.md. */
export function adviceTitle({ kind, slot, label }: Pick<FollowAdvice, "kind" | "slot" | "label">): string {
  switch (kind) {
    case "train":
      return `练${stat(slot)}`;
    case "consult":
      return `先商量，再练${stat(slot)}`;
    case "rest":
      return "休息";
    case "outing":
      return "外出";
    case "race":
      return label ? `参加${label}` : "参加比赛";
    case "tournament":
      return "参加 U.A.F. 大会";
    case "outing_friend":
      return "和友人外出";
    case "outing_alone":
      return "和担当外出";
    case "style":
      return `跑法改成${styleName(label)}`;
    case "retry":
      return "用闹钟重赛";
    case "give_up":
      return "接受这个结果";
    case "close":
      return "不用这一页，关掉";
  }
}

/** The same turn searched again moves by about this much, so a smaller gap decides nothing. */
const CLOSE_POINTS = 30;

export const isClose = (points: number) => Math.abs(points) <= CLOSE_POINTS;

export const behindText = (points: number) => (isClose(points) ? "差不多" : (points < 0 ? `多 ${Math.round(-points)} 分` : `差 ${Math.round(points)} 分`));

/** What is as good as the advice. */
export const closeOptions = ({ options }: FollowAdvice): FollowOption[] =>
  options.filter(({ chosen, behind }) => !chosen && behind !== null && isClose(behind));

/** What a race today costs. Only given when one can be entered. */
export const raceLoss = ({ options }: FollowAdvice): number | null => options.find(({ kind }) => kind === "race")?.behind ?? null;

const GRADES: Record<FollowGoal["grade"], string> = { g1: "G1", g2: "G2 以上", g3: "G3 以上", op: "OP 以上", pre_op: "Pre-OP 以上", maiden: "任何" };

/** The goal that counts finishes, and how far it is. */
export function goalText({ grade, rank, count, done, deadline }: FollowGoal): string {
  const place = rank === 1 ? "拿第 1 名" : `进前 ${rank} 名`;
  const progress = done === null ? "有回合没看到，已达成几次不确定" : `已达成 ${done} 次`;
  return `养成目标：第 ${deadline} 回合前，${GRADES[grade]}比赛${place} ${count} 次，${progress}`;
}

/** A reminder beside the advice, which stays what it is. */
export const GOAL_DUE: Record<NonNullable<FollowStatus["goal_due"]>, string> = {
  first_win: "还没赢过比赛，下个目标前要先赢一场。要不要比赛由你定",
  fans: "粉丝数可能赶不上目标。要不要比赛由你定",
  places: "名次目标剩下能跑的日期不多了。要不要比赛由你定",
};

export const INFIRMARY = "身上有坏状态，可以去保健室治，最多回 20 体力，但要用掉这回合。去不去由你定";

const REASONS: Record<string, string | ((value: number) => string)> = {
  encounter_agrees: "还没确认是否和凉花一起训练过，两种情况都建议这样选",
  stat_gain: (v) => `五维 +${v}`,
  failure_rate: (v) => `失败率 ${v}%`,
  friendship: "友情训练",
  linked: (v) => (v > 1 ? `${v} 项同色一起升级` : "只有它是这个颜色"),
  heat: "热血中",
  consultations_left: (v) => `还能商量 ${v} 次`,
  chosen_with_swap: "和商量一起选定的",
  vitality: (v) => `体力 ${v}%`,
  least_failure_rate: (v) => `最稳的训练也有 ${v}% 失败率`,
  rested_gain: "下回合训练时，每项多升 3 级",
  mood: (v) => `干劲${MOOD_LABELS[v] ?? ""}`,
  goal_race: "目标比赛",
  tournament: "大会回合",
  no_consultation: "这回合不用商量",
  free_retry: "这次免费",
  stored_clock: "用库存闹钟",
  alarm_disabled: "设置里没开闹钟",
  alarm_race_date_unknown: "没看清是哪场比赛",
  alarm_race_usage_unknown: "没看清已经重赛几次",
  alarm_race_cap_reached: "这场重赛次数用完了",
  alarm_not_a_g1: "不是 G1，不用闹钟",
  alarm_denied_by_phase: "这个阶段不用闹钟",
  alarm_no_retry_left: "没有闹钟了",
  alarm_no_retry_button: "这场不能重赛",
  alarm_run_cap_reached: "这一局的闹钟用完了",
  alarm_denied_by_date_or_stage: "设置里这回合不用闹钟",
  alarm_allowlist_empty: "设置里没选可用闹钟的回合",
  alarm_not_in_allowlist: "设置里没选这回合",
  paid_prompt: "要花萝卜，不用",
};

export const reasonText = ({ code, value }: FollowReason): string | null => {
  const text = REASONS[code];
  if (typeof text === "function") return value === undefined ? null : text(value);
  return text ?? null;
};

const STEPS: Record<string, string | ((advice: FollowAdvice | null, slot?: number) => string)> = {
  open_training: "打开训练页",
  back_to_lobby: "回到养成主界面",
  view_training: (_, slot) => `点一下${stat(slot)}，只看不确认`,
  hold: (_, slot) => (slot === undefined ? "先停在这一页，正在读" : `先停在${stat(slot)}上，正在读`),
  open_details: "打开“能力详情”",
  open_overview: "打开项目总览",
  open_formation: "打开菜单里的“编成信息”",
  open_outing: "打开外出，看一下名单",
  scroll_down: "继续往下翻",
  close_page: "关掉这一页",
  select_swap: (advice) => (advice?.swaps[0] ? `选“${swapText(advice.swaps[0])}”` : "选要换的颜色"),
  confirm_swap: "颜色选对了，点确定",
  cancel_swap: "颜色选错了，先取消",
  select_race: (advice) => (advice?.label ? `在列表里选中${advice.label}` : "在列表里选中这场比赛"),
  enter_race: "点参赛",
  confirm_race: "点确认",
  open_retry: "点重赛，下一页会显示还剩几次",
};

export function stepText(step: FollowStep, advice: FollowAdvice | null): string | null {
  const text = STEPS[step.code];
  return typeof text === "function" ? text(advice, step.slot) : (text ?? null);
}
