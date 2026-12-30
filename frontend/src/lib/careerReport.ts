import type { CareerReport, LuckPoint } from "../types/studio";

export const signed = (score: number) => score > 0 ? `+${score}` : score < 0 ? `−${-score}` : "0";
export const formatScore = (score: number) => score.toLocaleString("zh-CN");

export function duration(ms: number | null): string {
  if (ms === null) return "—";
  const seconds = Math.floor(ms / 1000);
  const parts = [Math.floor(seconds / 60) % 60, seconds % 60];
  if (seconds >= 3600) parts.unshift(Math.floor(seconds / 3600));
  return parts.map((n) => String(n).padStart(2, "0")).join(":");
}

export function keptRoll(report: CareerReport) {
  const { factors } = report;
  return factors?.rolls.find((roll) => roll.index === factors.chosen);
}

/** Five changes require six points. A new baseline never counts as a zero change. */
export function luckView(points: LuckPoint[]) {
  const first = points[0];
  const measured = points.filter((p) => p.joined);
  const last = measured.at(-1);
  const before = points.at(-6);
  return {
    start: first?.turn,
    score: last?.total,
    through: last?.turn,
    broken: points.slice(1).some((p) => !p.joined),
    recent: last && before && points.slice(-5).every((p) => p.joined) ? last.total - before.total : undefined,
    high: measured.reduce<LuckPoint | undefined>((a, p) => !a || p.total > a.total ? p : a, undefined),
    low: measured.reduce<LuckPoint | undefined>((a, p) => !a || p.total < a.total ? p : a, undefined),
  };
}

/** The prediction belongs to the turn itself. Only luck needs proof of the previous action. */
export function forecastView(points: LuckPoint[]) {
  const samples = points.filter((p): p is LuckPoint & { projected_score: number } => Number.isFinite(p.projected_score));
  if (!samples.length) return undefined;
  const first = samples[0];
  const last = samples.at(-1)!;
  const before = samples.at(-6);
  return {
    points: samples,
    start: first.turn,
    through: last.turn,
    score: last.projected_score,
    change: samples.length > 1 ? last.projected_score - first.projected_score : undefined,
    recent: before && last.projected_score - before.projected_score,
    high: samples.reduce((a, b) => b.projected_score > a.projected_score ? b : a),
    low: samples.reduce((a, b) => b.projected_score < a.projected_score ? b : a),
    uncertainSpend: samples.some((p) => p.gap === "skill_points"),
  };
}

/** Keep the scale close to the actual scores, including a single point or a flat run. */
export function forecastAxis(values: number[]) {
  const low = Math.min(...values);
  const high = Math.max(...values);
  const span = Math.max(100, high - low);
  const step = 10 ** Math.floor(Math.log10(span / 3));
  const mid = (high + low) / 2;
  const top = Math.ceil((mid + span * 0.58) / step) * step;
  const bottom = Math.floor((mid - span * 0.58) / step) * step;
  return [top, Math.round((top + bottom) / 2), bottom];
}

type XY = [number, number];

/** Horizontal tangents at peaks and troughs keep the curve within the measured range. */
export function curve(points: XY[]): string {
  const slopes = points.slice(1).map(([x, y], i) => (y - points[i][1]) / (x - points[i][0]));
  const tangent = points.map((_, i) => {
    if (!i) return slopes[0];
    if (i === points.length - 1) return slopes[i - 1];
    const a = slopes[i - 1];
    const b = slopes[i];
    return a * b <= 0 ? 0 : (2 * a * b) / (a + b);
  });
  return `M${points[0].join(" ")}` + points.slice(1).map(([x, y], i) => {
    const [left, prev] = points[i];
    const dx = (x - left) / 3;
    return `C${left + dx},${prev + dx * tangent[i]} ${x - dx},${y - dx * tangent[i + 1]} ${x},${y}`;
  }).join("");
}

export function segments(points: LuckPoint[]) {
  const groups: LuckPoint[][] = [];
  for (const point of points) {
    if (!point.joined || !groups.length) groups.push([]);
    groups.at(-1)!.push(point);
  }
  return groups;
}

/** A dashed interval belongs to its right endpoint. Do not invent a score inside it. */
export function luckAt(points: LuckPoint[], turn: number, projected = false) {
  const right = points.findIndex((point) => point.turn >= turn);
  if (right < 0) return points.at(-1);
  const next = points[right];
  const prev = points[right - 1];
  return prev && (projected || next.joined) && turn - prev.turn <= next.turn - turn ? prev : next;
}
