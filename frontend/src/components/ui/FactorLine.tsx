import { APTITUDE_LABELS, STATS } from "../../lib/labels";
import type { FactorPoints } from "../../types/studio";

const COLORS = {
  blue: "var(--cs-uaf-blue)",
  red: "var(--cs-uaf-red)",
  green: "var(--cs-mint)",
  white: "var(--cs-ink-soft)",
} as const;

export function factorLabel({ kind, name }: FactorPoints): string {
  if (kind === "blue") return STATS.find((stat) => stat.key === name)?.label ?? name;
  if (kind === "red") return (APTITUDE_LABELS as Record<string, string>)[name] ?? name;
  return kind === "green" && (!name || name === "unique") ? "固有技能" : name;
}

export const roundPoints = (value: number): number => Math.round(value * 100) / 100;

/** One factor of a roll with its stars and what it is worth. */
export function FactorLine({ factor }: { factor: FactorPoints }) {
  return (
    <span className="flex items-center gap-1.5 text-[12px]" style={{ color: "var(--cs-ink)" }}>
      <span className="h-2 w-2 shrink-0 rounded-full" style={{ backgroundColor: COLORS[factor.kind] }} />
      <span className="truncate">{factorLabel(factor)}</span>
      <span role="img" aria-label={`${factor.stars} 星`} style={{ color: "var(--cs-gold)" }}>
        {"★".repeat(factor.stars)}
      </span>
      <span className="ml-auto tabular-nums" style={{ color: "var(--cs-ink-muted)" }}>
        {roundPoints(factor.points)}
      </span>
    </span>
  );
}
