import { APTITUDE_LABELS, STATS } from "./labels.ts";
import { SKILL_COLORS, mergeRanks, ranksFromText, skillRanks } from "./skillRanks.ts";
import type { AppConfig, CatalogShopSkill, FactorGroup, SkillTypeRow, SkillTypes, StagedBudget, StarPercent } from "../types/studio";

export type SharedPage = "skills" | "factors";
type Skills = AppConfig["skill_prefs"];
type Factors = AppConfig["factor_targets"];

export interface PageImport {
  description: string;
  confirmLabel: string;
  apply: (config: AppConfig) => AppConfig;
}

/** Only these fields travel with a page. In particular, prep and policy have many unrelated settings. */
export function pageToText(page: SharedPage, { skill_prefs, factor_targets, prep, policy }: AppConfig): string {
  return JSON.stringify(page === "skills"
    ? { 卡莲技能: 1, skill_prefs, stop_before_skills: prep.stop_before_skills }
    : { 卡莲因子: 1, factor_targets, stop_before_factors: prep.stop_before_factors, allow_free_factor_reroll: policy.allow_free_factor_reroll });
}

// The store renders an edit before the save reaches the service. Check the whole page before changing it.
type Check = (value: unknown) => boolean;
const record = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const fields = <T>(checks: { [K in keyof T]-?: Check }) => (v: unknown): v is T =>
  record(v) && Object.keys(v).every((k) => Object.hasOwn(checks, k)) &&
  Object.keys(checks).every((k) => checks[k as keyof T](v[k]));
const optional = (check: Check): Check => (v) => v === undefined || check(v);
const flag = (v: unknown): v is boolean => typeof v === "boolean";
const num = (max: number, min = 0): Check => (v) => typeof v === "number" && Number.isInteger(v) && v >= min && v <= max;
const uint = num(0xffffffff);
const turns = num(0xffff);
const oneOf = (...choices: string[]): Check => (v) => typeof v === "string" && choices.includes(v);
const list = (check: Check): Check => (v) => Array.isArray(v) && v.every(check);
const distinct = (check: Check): Check => (v) => Array.isArray(v) && new Set(v).size === v.length && v.every(check);
const dict = (key: Check, value: Check): Check => (v) => record(v) && Object.entries(v).every(([k, n]) => key(k) && value(n));
const ids = distinct(num(0xffffffff, 1));
const colors = Object.keys(SKILL_COLORS);
const color = fields<SkillTypeRow>({ color: oneOf(...colors), general: flag, style: flag, distance: flag });
const types = fields<SkillTypes>({
  order: (v) => Array.isArray(v) && v.length === colors.length && v.every(color) && new Set(v.map((r) => r.color)).size === colors.length,
  styles: distinct(oneOf("front", "pace", "late", "end", "runaway")),
  distances: distinct(oneOf("sprint", "mile", "medium", "long")),
});
const budget = fields<StagedBudget>({
  min_turn: turns, max_turn: turns, max_spend_pt: (v) => v === null || uint(v),
  reserve_pt: uint, allowed_skill_tiers: list(ids), allow_fallback_skills: flag,
});
const skills = fields<Skills>({
  buy_timing: optional(oneOf("after_inheritance", "before_races", "chosen_turns")),
  buy_rule: optional(oneOf("configured_only", "best_value")),
  skill_types: optional(types), leftover_rule: optional(oneOf("by_type", "best_value")),
  end_only_skill_ids: optional(ids), skill_order: optional(ids),
  surface: oneOf("turf", "dirt"), avoid_double_circle: flag, max_discount_only: flag,
  must_buy_skill_ids: ids, banned_skill_ids: ids, mid_run_buy_turns: distinct(num(78, 1)),
  min_pt_to_buy: uint, pre_race_min_sp: (v) => v === null || uint(v), pre_race_spacing_turns: turns,
  staged_budgets: list(budget),
  skill_priorities: dict((k) => typeof k === "string" && /^[1-9]\d*$/.test(k) && uint(Number(k)), num(3, -4)),
  skip_unknown_skills: flag, skip_skill_evolution: flag,
});

const red = Object.keys(APTITUDE_LABELS);
const name: Check = (v) => typeof v === "string" && !!v.trim() && !Object.hasOwn(Object.prototype, v);
const group = fields<FactorGroup>({
  // Older condition groups also use the in-game number of a red factor.
  min_blue_stars: num(3), blue_stats: list(num(4)), min_red_stars: num(3), red_tags: list(name),
  required_white_tags: list(name), min_white_stars: num(3), min_white_count: num(255), weight: uint,
});
const percent: Check = (v) => Array.isArray(v) && v.length === 3 && v.every(num(1000)) && v[0] <= v[1] && v[1] <= v[2];
const score = num(1000);
const order = distinct(oneOf(...STATS.map((s) => s.key), ...red));
const factors = fields<Factors>({
  max_tp_per_reroll: (v) => v === null || num(100)(v), stop_on_target_3star: flag,
  blue_weights: (v) => Array.isArray(v) && v.length === 5 && v.every(score),
  red_weights: dict(oneOf(...red), score), green_weight: score, white_weight: score,
  white_weights: dict(name, score), white_order: optional(distinct(name)),
  star_percent: optional(fields<StarPercent>({ blue: percent, red: percent, green: optional(percent), white: percent })),
  groups: list(group), order: optional((v) => Array.isArray(v) && v.length <= 3 && order(v)),
});

/** A single exported profile is also a source. Only take the page the player asked for. */
export function pageFromText(page: SharedPage, text: string, catalog?: readonly CatalogShopSkill[] | null): PageImport | null {
  let data: unknown;
  try {
    data = JSON.parse(text.trim());
  } catch {
    if (page !== "skills" || !catalog || text.trimStart().startsWith("{")) return null;
    const { found, unknown } = ranksFromText(text, catalog);
    const count = new Set(found.flatMap(({ ids }) => ids)).size;
    if (!count) return null;
    return {
      description: `旧版技能名单里认出了 ${count} 个技能。${unknown.length ? `另有 ${unknown.length} 个没认出，会跳过。` : ""}只改这些技能的档位和先后，其他设置保留。`,
      confirmLabel: "合并名单",
      apply: (cfg) => ({ ...cfg, skill_prefs: mergeRanks(cfg.skill_prefs, found) }),
    };
  }
  if (!record(data)) return null;
  const profile = record(data.bundle) && Object.keys(data.bundle).length === 1 ? Object.values(data.bundle)[0] : null;
  if ("bundle" in data && !record(profile)) return null;
  const source = record(profile) ? profile : data;
  const prep = profile ? source.prep : data;
  const policy = profile ? source.policy : data;
  if (!record(prep)) return null;
  if (page === "skills") {
    const { skill_prefs: prefs } = source;
    const { stop_before_skills: manual } = prep;
    if ((!profile && data.卡莲技能 !== 1) || !skills(prefs) || !flag(manual)) return null;
    const mode = manual ? "自己买技能" : prefs.buy_rule === "best_value" ? "全程让卡莲挑技能" : "按单子买";
    return {
      description: `技能名单共 ${skillRanks(prefs).size} 个，${mode}。将替换本页的名单、购买和进化设置，其他页面不变。`,
      confirmLabel: "导入技能",
      apply: (cfg) => ({ ...cfg, skill_prefs: prefs, prep: { ...cfg.prep, stop_before_skills: manual } }),
    };
  }
  const { factor_targets: targets } = source;
  const { stop_before_factors: manual } = prep;
  if ((!profile && data.卡莲因子 !== 1) || !factors(targets) || !flag(manual) || !record(policy)) return null;
  const { allow_free_factor_reroll: free } = policy;
  if (!flag(free)) return null;
  const tp = targets.max_tp_per_reroll;
  const roll = tp ? `每次最多花 ${tp} TP 重抽` : "不用 TP 重抽";
  const mode = manual ? "自己选因子。改回自动选择后" : "自动选因子";
  return {
    description: `将替换本页的分数、指定因子和重抽设置，其他页面不变。单独打分的白因子有 ${Object.keys(targets.white_weights).length} 个。${mode}，${free ? "用" : "不用"}免费重抽，${roll}。`,
    confirmLabel: tp ? `导入（每次最多 ${tp} TP）` : "导入因子",
    apply: (cfg) => ({
      ...cfg, factor_targets: targets, prep: { ...cfg.prep, stop_before_factors: manual },
      policy: { ...cfg.policy, allow_free_factor_reroll: free },
    }),
  };
}
