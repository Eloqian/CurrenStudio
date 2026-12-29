import type { ButtonHTMLAttributes } from "react";
import { Grip } from "../ui/DragParts";
import { NumberField } from "../ui/Primitives";

export const MAX_SCORE = 1000;

/** One factor and what it is worth with three stars. A higher score has a stronger tint. */
export function ScoreTile({ name, value, top, onCommit, move, held, over }: {
  name: string;
  value: number;
  /** The highest score of its color. */
  top: number;
  onCommit: (next: number) => void;
  move?: ButtonHTMLAttributes<HTMLButtonElement>;
  held?: boolean;
  over?: boolean;
}) {
  const strength = top > 0 ? Math.round((value / top) * 100) : 0;
  return (
    <div
      data-chip={move && name}
      className="flex items-center gap-1.5 rounded-xl py-1.5 pl-2 pr-1.5"
      style={{
        border: `1px solid ${value > 0 ? "var(--cs-primary-border)" : "var(--cs-border)"}`,
        background: `color-mix(in srgb, var(--cs-primary-soft) ${strength}%, var(--cs-surface))`,
        opacity: held ? 0.35 : value > 0 || over ? 1 : 0.6,
        outline: over ? "2px solid var(--cs-primary)" : undefined,
      }}
    >
      {move ? (
        <button
          type="button"
          {...move}
          className="flex min-w-0 flex-1 select-none items-center gap-0.5 text-[12.5px] font-bold cursor-grab active:cursor-grabbing"
          title={`拖动${name}和同色因子交换分数，也可以用方向键`}
          aria-label={`${name}，${value} 分，拖动或按方向键交换分数`}
        >
          <Grip visible />
          {name}
        </button>
      ) : <span className="min-w-0 flex-1 text-[12.5px] font-bold pl-1">{name}</span>}
      <NumberField label={`${name}的分数`} value={value} min={0} max={MAX_SCORE} className="w-[64px] !px-1 !text-center" onCommit={onCommit} />
    </div>
  );
}
