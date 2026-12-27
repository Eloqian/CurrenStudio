import type { FollowAdvice, FollowTile, UafColor, UafTurnState } from "../types/studio";
import { UAF_COLORS, UAF_COLOR_ORDER } from "./labels";

/** Turns of the five U.A.F. tournaments and the level every sport needs, as in uma-core. */
const TOURNAMENTS = [
  { turn: 24, level: 10 },
  { turn: 36, level: 20 },
  { turn: 48, level: 30 },
  { turn: 60, level: 40 },
  { turn: 72, level: 50 },
] as const;

/** Every 50 levels of a color start its heat. */
const HEAT_STEP = 50;

export interface TileView extends FollowTile {
  /** The color once the advised consultations are done, when that changes it. */
  after: UafColor | null;
  total: number | null;
  /** All trainings of this color rise together. */
  linked: number;
  linkedLevels: number | null;
  startsHeat: boolean;
  /** Points behind the advised choice. */
  behind: number | null;
  picked: boolean;
  seen: boolean;
}

export function boardView(board: readonly FollowTile[], advice: FollowAdvice | null, totals: readonly (number | null)[]): TileView[] {
  const picked = advice?.kind === "train" || advice?.kind === "consult" ? advice.slot : null;
  return board.map((tile, slot) => {
    const color = (advice?.swaps ?? []).reduce((now, { from, to }) => (now === from ? to : now), tile.color);
    const same = tile.color === null ? [] : board.filter((other) => other.color === tile.color);
    const levels = same.map((other) => other.level_gain);
    const linkedLevels = same.length > 0 && levels.every((n) => n !== null) ? levels.reduce<number>((sum, n) => sum + n, 0) : null;
    const total = tile.color === null ? null : (totals[UAF_COLOR_ORDER.indexOf(tile.color)] ?? null);
    const read = tile.gains.filter((gain) => gain !== null);
    return {
      ...tile,
      after: color === tile.color ? null : color,
      total: read.length > 0 ? read.reduce((sum, gain) => sum + gain, 0) : null,
      linked: same.length,
      linkedLevels,
      startsHeat: total !== null && linkedLevels !== null && Math.floor((total + linkedLevels) / HEAT_STEP) > Math.floor(total / HEAT_STEP),
      behind: advice?.options.find((option) => option.slot === slot)?.behind ?? null,
      picked: picked === slot,
      seen: read.length > 0,
    };
  });
}

export interface LevelsView {
  /** Null after the last tournament. */
  next: { number: number; turnsLeft: number; level: number; reached: number } | null;
  /** Levels in stat order. What has not been read is null. */
  colors: { color: UafColor; total: number | null; toHeat: number | null; levels: (number | null)[] }[];
}

/** The level of every sport, and what the next tournament asks for. */
export function levelsView(turn: number, uaf: UafTurnState): LevelsView {
  const index = TOURNAMENTS.findIndex((t) => t.turn >= turn);
  const next = TOURNAMENTS[index];
  return {
    next: next
      ? {
          number: index + 1,
          turnsLeft: next.turn - turn,
          level: next.level,
          reached: uaf.sport_levels.filter((level) => level !== null && level >= next.level).length,
        }
      : null,
    colors: UAF_COLOR_ORDER.map((color, c) => {
      const total = uaf.color_totals[c] ?? null;
      return {
        color,
        total,
        toHeat: total === null ? null : HEAT_STEP - (total % HEAT_STEP),
        levels: UAF_COLORS[color].sports.map((_, i) => uaf.sport_levels[c * 5 + i] ?? null),
      };
    }),
  };
}
