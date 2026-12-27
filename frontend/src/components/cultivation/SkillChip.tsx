import type { ButtonHTMLAttributes } from "react";
import { X } from "lucide-react";
import { SKILL_EFFECTS } from "../../lib/skillRanks";
import type { CatalogShopSkill } from "../../types/studio";
import { GapMark, Grip } from "../ui/DragParts";
import { SkillIcon } from "../icons/SkillIcon";

export const nameOf = (id: number, skill?: CatalogShopSkill) => skill?.name ?? `编号 ${id}`;

/** One chosen skill. `place` is its number in a rank with an order, `gap` the side where a dragged one would go in. */
export function SkillChip({ id, skill, place, gap, held, move, onRemove }: {
  id: number;
  skill?: CatalogShopSkill;
  place: number | null;
  gap: "before" | "after" | null;
  held: boolean;
  /** Left out for a list without an order. */
  move?: ButtonHTMLAttributes<HTMLButtonElement>;
  onRemove: () => void;
}) {
  const name = nameOf(id, skill);
  const icon = skill && <SkillIcon color={skill.color} effect={skill.effect} icon={skill.icon} size={20} />;
  const does = skill && SKILL_EFFECTS[skill.effect];
  return (
    <li
      data-chip={id}
      title={move ? undefined : does}
      className={`cs-inset relative inline-flex items-center pr-1 text-[12px] font-semibold ${move ? "" : "gap-1.5 py-1 pl-2"}`}
      style={held ? { opacity: 0.35, borderStyle: "dashed" } : undefined}
    >
      <GapMark side={gap} />
      {move ? (
        <button
          type="button"
          {...move}
          data-move={id}
          title={`${does ? `${does}。` : ""}拖动换位置，也可以用方向键`}
          aria-label={`${place === null ? "" : `第 ${place} 个，`}${name}，拖动或按方向键换位置`}
          className={`inline-flex select-none items-center gap-1.5 rounded-[11px] py-1 pl-2 pr-1.5 font-semibold ${held ? "cursor-grabbing" : "cursor-grab disabled:cursor-default"}`}
        >
          <Grip />
          {place !== null && (
            <span className="text-[11px] font-bold tabular-nums" style={{ color: "var(--cs-primary-text)" }}>{place}</span>
          )}
          {icon}
          {name}
        </button>
      ) : (
        <>
          {icon}
          {name}
        </>
      )}
      <button type="button" onClick={onRemove} className="cs-btn cs-btn-ghost p-0.5" aria-label={`移除${name}`}>
        <X className="w-3 h-3" />
      </button>
    </li>
  );
}
