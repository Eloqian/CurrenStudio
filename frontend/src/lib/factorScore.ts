import { DEFAULT_STAR_PERCENT } from "./defaults.ts";
import { APTITUDE_LABELS, STATS } from "./labels.ts";
import type { AppConfig, FactorPoints, StarPercent, StarRates } from "../types/studio";

type FactorTargets = AppConfig["factor_targets"];
type Factor = Omit<FactorPoints, "points">;
const BLUE_SCORE = 100;
const RED_SCORE = 50;

/** A white factor is printed without the circle of the skill it comes from. */
export const factorName = (skill: string): string => skill.replace(/[○◎]+$/u, "").trim();

/** With nothing set, every factor of the color counts the same. */
export const blueScores = ({ blue_weights }: FactorTargets): readonly number[] =>
  blue_weights.some((weight) => weight > 0) ? blue_weights : blue_weights.map(() => BLUE_SCORE);
export const redScore = ({ red_weights }: FactorTargets, tag: string): number =>
  Object.keys(red_weights).length > 0 ? (red_weights[tag] ?? 0) : RED_SCORE;

/** Resolve the old shared rates before editing either colour. */
export function ratesFor(targets: FactorTargets, color: keyof StarPercent): StarRates {
  const rates = targets.star_percent ?? DEFAULT_STAR_PERCENT;
  return rates[color] ?? rates.white;
}

/** Fixed positions have separate save errors. Compare displayed values so materialising
 * the default scores or the old shared rates does not count as touching every field. */
export function factorFields(t: FactorTargets) {
  const rates = t.star_percent ?? DEFAULT_STAR_PERCENT;
  return {
    ...t,
    blue_weights: { ...blueScores(t) },
    red_weights: Object.fromEntries(Object.keys(APTITUDE_LABELS).map((tag) => [tag, redScore(t, tag)])),
    star_percent: {
      blue: { ...rates.blue }, red: { ...rates.red },
      green: { ...ratesFor(t, "green") }, white: { ...rates.white },
    },
  };
}

/** Replay one field on the latest settings, so changes to another colour survive a save conflict. */
export function setRate(targets: FactorTargets, color: keyof StarPercent, index: number, value: number): StarPercent {
  const current = targets.star_percent ?? DEFAULT_STAR_PERCENT;
  const next = { ...current, green: current.green ?? current.white };
  const rates: StarRates = [...next[color]];
  rates[index] = value;
  next[color] = rates;
  if (next.green.every((rate, i) => rate === next.white[i])) {
    return { blue: next.blue, red: next.red, white: next.white };
  }
  return next;
}

/** What a factor is worth, for trying out settings. The service decides with the same rule. */
export function factorScore(targets: FactorTargets, { kind, name, stars }: Factor): number {
  const percent = ratesFor(targets, kind)[stars - 1] ?? 0;
  if (kind === "blue") return (blueScores(targets)[STATS.findIndex((stat) => stat.key === name)] ?? 0) * percent / 100;
  if (kind === "red") return redScore(targets, name) * percent / 100;
  if (kind === "green") return targets.green_weight * percent / 100;
  const key = factorName(name);
  const own = Object.entries(targets.white_weights)
    .filter(([tag]) => factorName(tag) === key)
    .reduce<number | undefined>((best, [, score]) => Math.max(best ?? score, score), undefined);
  return own === undefined ? targets.white_weight : own * percent / 100;
}

/** Three stars in the best blue or the best red factor, as `is_top_of_its_colour` in the service. */
export function isTarget(targets: FactorTargets, { kind, name, stars }: Factor): boolean {
  if (stars !== 3 || (kind !== "blue" && kind !== "red")) return false;
  const weights = kind === "blue" ? targets.blue_weights : Object.values(targets.red_weights);
  const top = Math.max(0, ...weights);
  const own = kind === "blue" ? targets.blue_weights[STATS.findIndex((stat) => stat.key === name)] : targets.red_weights[name];
  return top > 0 ? own === top : targets.blue_weights.every((w) => w === 0) && Object.keys(targets.red_weights).length === 0;
}

/** Keep the three single colours visible and sort only the white rows by score. */
export function trialRoll(targets: FactorTargets, factors: Factor[]) {
  const scored = factors.map((factor) => ({ ...factor, points: factorScore(targets, factor) }));
  const whites = scored.filter((f) => f.kind === "white").sort((a, b) => b.points - a.points);
  const primary = scored.filter((f) => f.kind !== "white");
  // The engine compares whole hundredths, even for 0.1 + 0.2 versus 0.3.
  return {
    factors: [...primary, ...whites],
    total: scored.reduce((sum, f) => sum + Math.round(f.points * 100), 0) / 100,
    wanted: targets.stop_on_target_3star && factors.some((f) => isTarget(targets, f)),
    blue: primary.find((f) => f.kind === "blue")?.points ?? 0,
    red: primary.find((f) => f.kind === "red")?.points ?? 0,
  };
}

export function betterTrial(a: ReturnType<typeof trialRoll>, b: ReturnType<typeof trialRoll>): boolean {
  if (a.wanted !== b.wanted) return a.wanted;
  if (a.total !== b.total) return a.total > b.total;
  if (a.blue !== b.blue) return a.blue > b.blue;
  return a.red > b.red;
}
