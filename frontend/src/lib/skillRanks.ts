import type { AppConfig, CatalogShopSkill, SkillColor, SkillEffect } from "../types/studio";

type SkillPrefs = AppConfig["skill_prefs"];
/** What the player decided for one skill. */
export type SkillRank = "must" | "high" | "mid" | "low" | "end" | "ban";

export const SKILL_RANKS: readonly { value: SkillRank; label: string; about: string }[] = [
  { value: "must", label: "必买", about: "最先买，买不到就跳过" },
  { value: "high", label: "高", about: "先买" },
  { value: "mid", label: "中", about: "其次" },
  { value: "low", label: "低", about: "再次" },
  { value: "end", label: "结束后", about: "养成途中不买，结束后才买" },
  { value: "ban", label: "不买", about: "什么时候都不买" },
];
const LEVEL = { high: 3, mid: 2, low: 1 } as const;

export const SKILL_COLORS: Record<SkillColor, { label: string; about: string; icon: string; picture: number; gold?: boolean }> = {
  gold_blue: { label: "金蓝", about: "回体力", icon: "#3b9be8", picture: 20022, gold: true },
  blue: { label: "蓝色", about: "回体力", icon: "#3b9be8", picture: 20021 },
  green: { label: "绿色", about: "场地、季节", icon: "#4cab4a", picture: 10011 },
  gold_yellow: { label: "金黄", about: "提速、加速、换位", icon: "#f29a38", picture: 20012, gold: true },
  gold_red: { label: "金红", about: "干扰对手", icon: "#ea6157", picture: 30052, gold: true },
  yellow: { label: "黄色", about: "提速、加速、换位", icon: "#f29a38", picture: 20011 },
  red: { label: "红色", about: "干扰对手", icon: "#ea6157", picture: 30051 },
};

export const SKILL_EFFECTS: Record<SkillEffect, string> = {
  stat_speed: "提高速度属性",
  stat_stamina: "提高耐力属性",
  stat_power: "提高力量属性",
  stat_guts: "提高毅力属性",
  stat_wit: "提高智力属性",
  stats: "提高多项属性",
  speed: "提速",
  recovery: "回体力",
  acceleration: "加速",
  lane: "换位",
  start: "出闸更快",
  vision: "视野",
  slow: "让对手减速",
  no_acceleration: "让对手难加速",
  restless: "让对手更久焦躁",
  drain: "消耗对手体力",
  blind: "挡住对手视野",
  special: "特殊",
};

/** With what the color does, for filters. */
export const colorName = (color: SkillColor): string => `${SKILL_COLORS[color].label}（${SKILL_COLORS[color].about}）`;

/** Each skill has one rank. A ban wins over a priority, as it does when buying. Skills with a place come first, in their order. */
export function skillRanks(prefs: SkillPrefs): Map<number, SkillRank> {
  const ranks = new Map<number, SkillRank>();
  for (const [id, level] of Object.entries(prefs.skill_priorities)) {
    if (level > 0) ranks.set(Number(id), level >= 3 ? "high" : level === 2 ? "mid" : "low");
  }
  for (const id of prefs.end_only_skill_ids ?? []) ranks.set(id, "end");
  for (const id of prefs.must_buy_skill_ids) ranks.set(id, "must");
  for (const id of prefs.banned_skill_ids) ranks.set(id, "ban");
  const placed = new Map<number, SkillRank>();
  for (const id of prefs.skill_order ?? []) {
    const rank = ranks.get(id);
    if (rank) placed.set(id, rank);
  }
  return new Map([...placed, ...ranks]);
}

/** Put these skills in this order, before those of the same rank without a place. */
export function withOrder(prefs: SkillPrefs, ids: readonly number[]): Pick<SkillPrefs, "skill_order"> {
  return { skill_order: [...(prefs.skill_order ?? []).filter((id) => !ids.includes(id)), ...ids] };
}

/** Take their place from these skills. */
export function withoutOrder(prefs: SkillPrefs, ids: readonly number[]): Pick<SkillPrefs, "skill_order"> {
  return { skill_order: (prefs.skill_order ?? []).filter((id) => !ids.includes(id)) };
}

/** Give these skills one rank, or none with null. In a rank with an order the new ones come last. */
export function withRank(prefs: SkillPrefs, ids: readonly number[], rank: SkillRank | null): Partial<SkillPrefs> {
  const changed = new Set(ids);
  const list = (old: readonly number[], own: SkillRank) => [
    ...old.filter((id) => !changed.has(id)),
    ...(rank === own ? changed : []),
  ];
  const skill_priorities = Object.fromEntries(
    Object.entries(prefs.skill_priorities).filter(([id]) => !changed.has(Number(id))),
  );
  if (rank === "high" || rank === "mid" || rank === "low") {
    for (const id of changed) skill_priorities[id] = LEVEL[rank];
  }
  const ranks = skillRanks(prefs);
  const moved = ids.filter((id) => ranks.get(id) !== rank);
  const { skill_order: order = [] } = withoutOrder(prefs, moved);
  const ordered = order.some((id) => ranks.get(id) === rank);
  return {
    skill_order: ordered ? [...order, ...moved] : order,
    must_buy_skill_ids: list(prefs.must_buy_skill_ids, "must"),
    end_only_skill_ids: list(prefs.end_only_skill_ids ?? [], "end"),
    banned_skill_ids: list(prefs.banned_skill_ids, "ban"),
    skill_priorities,
  };
}

/** One line per rank, such as "高：深呼吸，直线恢复", to share with others. Those with a place are "高：深呼吸＞直线恢复". */
export function ranksToText(prefs: SkillPrefs, skills: readonly CatalogShopSkill[]): string {
  const nameOf = new Map(skills.map((skill) => [skill.id, skill.name]));
  const ranks = [...skillRanks(prefs)];
  return SKILL_RANKS.map(({ value, label }) => {
    const ids = ranks.filter(([id, rank]) => rank === value && nameOf.has(id)).map(([id]) => id);
    const names = (placed: boolean) => ids.filter((id) => !!prefs.skill_order?.includes(id) === placed).map((id) => nameOf.get(id)!);
    const [placed, others] = [names(true), names(false)];
    // The mark behind a single one tells that it has a place.
    const first = placed.length === 1 ? `${placed[0]}＞` : placed.join("＞");
    return ids.length ? `${label}：${[first, ...others].filter(Boolean).join("，")}` : "";
  })
    .filter(Boolean)
    .join("\n");
}

/** The names of a line that is cut at each ，. A few skills have one in their name. */
function namesIn(text: string, known: ReadonlyMap<string, unknown>, longest: number): string[] {
  const parts = text.split("，").map((part) => part.trim());
  const names: string[] = [];
  for (let i = 0; i < parts.length; ) {
    let end = Math.min(i + longest, parts.length);
    while (end > i + 1 && !known.has(parts.slice(i, end).join("，"))) end--;
    names.push(parts.slice(i, end).join("，"));
    i = end;
  }
  return names;
}

/** Reads what `ranksToText` wrote. `placed` are those beside a ＞, `unknown` are names no skill has. */
export function ranksFromText(text: string, skills: readonly CatalogShopSkill[]) {
  const byName = new Map<string, number[]>();
  for (const { id, name } of skills) byName.set(name, [...(byName.get(name) ?? []), id]);
  const longest = Math.max(1, ...skills.map(({ name }) => name.split("，").length));
  const found: { rank: SkillRank; ids: number[]; placed: number[] }[] = [];
  const unknown: string[] = [];
  for (const line of text.split(/\r?\n/)) {
    const [, label, names] = line.match(/^([^：:]+)[：:](.*)$/) ?? [];
    const rank = SKILL_RANKS.find((r) => r.label === label?.trim())?.value;
    if (!rank) continue;
    const ids: number[] = [];
    const placed: number[] = [];
    const parts = names.split("＞").map((part) => namesIn(part, byName, longest));
    parts.forEach((part, p) => part.forEach((name, n) => {
      if (!name) return;
      const known = byName.get(name);
      if (!known) return void unknown.push(name);
      ids.push(...known);
      if ((p > 0 && n === 0) || (p < parts.length - 1 && n === part.length - 1)) placed.push(...known);
    }));
    found.push({ rank, ids: [...new Set(ids)], placed: [...new Set(placed)] });
  }
  return { found, unknown };
}

/** Older copies are a list, not a whole page. Keep the ranks and settings they do not mention. */
export function mergeRanks(prefs: SkillPrefs, rows: ReturnType<typeof ranksFromText>["found"]): SkillPrefs {
  let next = prefs;
  for (const { rank, ids, placed } of rows) {
    if (!ids.length) continue;
    next = { ...next, ...withRank(next, ids, rank) };
    if (placed.length) next = { ...next, ...withOrder(next, ids.filter((id) => placed.includes(id) || next.skill_order?.includes(id))) };
  }
  return next;
}
