import { NumberField } from "../ui/Primitives";

export const MAX_SCORE = 1000;

/** One factor and what it is worth with three stars. A higher score has a stronger tint. */
export function ScoreTile({ name, value, top, onCommit }: {
  name: string;
  value: number;
  /** The highest score of its color. */
  top: number;
  onCommit: (next: number) => void;
}) {
  const strength = top > 0 ? Math.round((value / top) * 100) : 0;
  return (
    <label
      className="flex items-center gap-2 rounded-xl py-1.5 pl-3 pr-1.5"
      style={{
        border: `1px solid ${value > 0 ? "var(--cs-primary-border)" : "var(--cs-border)"}`,
        background: `color-mix(in srgb, var(--cs-primary-soft) ${strength}%, var(--cs-surface))`,
        opacity: value > 0 ? 1 : 0.6,
      }}
    >
      <span className="min-w-0 flex-1 truncate text-[12.5px] font-bold" title={name}>
        {name}
      </span>
      <NumberField label={`${name}的分数`} value={value} min={0} max={MAX_SCORE} className="w-[64px] !px-1 !text-center" onCommit={onCommit} />
    </label>
  );
}
