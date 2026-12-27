import { DEFAULT_STAR_PERCENT } from "./defaults";
import { STATS } from "./labels";
import type { AppConfig, FactorPoints } from "../types/studio";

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

/** What a factor is worth, for trying out settings. The service decides with the same rule. */
export function factorScore(targets: FactorTargets, { kind, name, stars }: Factor): number {
  const percent = targets.star_percent ?? DEFAULT_STAR_PERCENT;
  const part = (color: keyof typeof percent) => (percent[color][stars - 1] ?? 0) / 100;
  if (kind === "blue") return (blueScores(targets)[STATS.findIndex((stat) => stat.key === name)] ?? 0) * part("blue");
  if (kind === "red") return redScore(targets, name) * part("red");
  if (kind === "green") return targets.green_weight * part("white");
  const own = targets.white_weights[factorName(name)] ?? targets.white_weights[name];
  return own === undefined ? targets.white_weight : own * part("white");
}

/** Three stars in the best blue or the best red factor, as `is_top_of_its_colour` in the service. */
export function isTarget(targets: FactorTargets, { kind, name, stars }: Factor): boolean {
  if (stars !== 3 || (kind !== "blue" && kind !== "red")) return false;
  const weights = kind === "blue" ? targets.blue_weights : Object.values(targets.red_weights);
  const top = Math.max(0, ...weights);
  const own = kind === "blue" ? targets.blue_weights[STATS.findIndex((stat) => stat.key === name)] : targets.red_weights[name];
  return top > 0 ? own === top : targets.blue_weights.every((w) => w === 0) && Object.keys(targets.red_weights).length === 0;
}
