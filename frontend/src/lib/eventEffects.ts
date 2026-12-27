import type { CatalogEvent, EventResult } from "../types/studio";
import { STATS } from "./labels";

export interface Effect {
  text: string;
  tone: "good" | "bad" | "plain";
  /** The color of a stat it raises. */
  color?: string;
  /** The skills it hints at or teaches. */
  skills?: readonly string[];
}

/** Names of the client. The bad ones are numbered 1 to 6. */
const CONDITIONS: Record<number, string> = {
  1: "熬夜倾向",
  2: "爱偷懒",
  4: "长胖倾向",
  6: "拙于练习",
  7: "才能出众",
  8: "惹人喜爱◯",
  9: "引人瞩目",
  10: "善于练习◯",
  25: "积极乐观",
  26: "幸运体质",
  27: "炽热誓言·短距离",
  28: "坚定不移的誓言·短距离",
  29: "炽热誓言·英里",
  30: "坚定不移的誓言·英里",
  32: "放松的心得",
  102: "热情领域：引领众人的始祖",
  103: "热情领域：不断缔造传奇的人们",
};
/** The two skills events teach that do harm. */
const HARMFUL = ["弯道恢复×", "竹篮打水"];

const quoted = (names: readonly string[], between = "") => names.map((name) => `“${name}”`).join(between);

const signed = (value: number) => (value > 0 ? `+${value}` : String(value));

/** Everything a result changes, in the order the game lists it. */
export function effectsOf(result: EventResult): Effect[] {
  const known = result.stats.reduce((sum, value) => sum + value, 0);
  const parts: [string, number, string?][] = [
    ["体力", result.energy_delta],
    ["体力上限", result.max_energy_delta],
    ["干劲", result.mood_delta],
    ...STATS.map((stat, i): [string, number, string] => [stat.label, result.stats[i]!, stat.color]),
    // The notes say which stats the rest is.
    [known ? "其他属性共" : "属性共", result.notes.length ? 0 : result.stats_sum - known],
    ["技能点", result.skill_pt],
    ["羁绊", result.bond_delta],
    ["全部竞技等级", result.sport_level_delta],
  ];
  const skills = result.skill_names.length ? `${quoted(result.skill_names)}提示` : result.has_skill_hint ? "技能提示" : "";
  const harmful = result.learned_skills.filter((name) => HARMFUL.includes(name));
  const learned = result.learned_skills.filter((name) => !HARMFUL.includes(name));
  const states = result.conditions.map((id) => CONDITIONS[id] ?? "其他状态");
  const state = result.conditions_by_chance ? `有可能获得${quoted(states, "或")}` : `获得${quoted(states)}`;
  const others: [string, Effect["tone"], (readonly string[])?][] = [
    [skills && result.hint_lv > 0 ? `${skills} +${result.hint_lv}` : skills, "good", result.skill_names],
    [learned.length ? `直接学会${quoted(learned)}` : "", "good", learned],
    [harmful.length ? `学会负面技能${quoted(harmful)}` : "", "bad", harmful],
    ...(states.length
      ? [[state, result.conditions.some((id) => id <= 6) ? "bad" : "good"] satisfies [string, Effect["tone"]]]
      : [
          [result.has_good_buff ? "好状态" : "", "good"] satisfies [string, Effect["tone"]],
          [result.has_bad_buff ? "坏状态" : "", "bad"] satisfies [string, Effect["tone"]],
        ]),
    ...result.notes.map((note): [string, Effect["tone"]] => [note, "plain"]),
    [result.unique_lv_up ? "固有技能等级 +1" : "", "good"],
    [result.cures_illness ? "治好坏状态" : "", "good"],
    [result.opens_outings ? "以后可以一起外出" : "", "good"],
    [result.ends_chain ? "后面的连续事件不再出现" : "", "plain"],
  ];
  return [
    ...parts.filter(([, value]) => value !== 0).map(([name, value, color]): Effect => ({
      text: `${name} ${signed(value)}`,
      tone: value > 0 ? "good" : "bad",
      ...(value > 0 && color ? { color } : {}),
    })),
    ...others.filter(([text]) => text).map(([text, tone, names]) => ({ text, tone, ...(names ? { skills: names } : {}) })),
  ];
}

const inLine = (result: EventResult) => effectsOf(result).map(({ text }) => text).join("，");

/** What an answer brings, in one line. */
export function answerEffect(choice: CatalogEvent["choices"][number]): string {
  const good = inLine(choice) || "没有记录效果";
  return choice.failure ? `${good}。失败时：${inLine(choice.failure) || "没有效果"}` : good;
}
