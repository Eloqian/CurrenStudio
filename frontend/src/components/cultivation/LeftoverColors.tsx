import { useState } from "react";
import { Plus, X } from "lucide-react";
import { SKILL_COLORS } from "../../lib/skillRanks";
import { arrowOf, gapSide, useChipDrag } from "../../lib/useChipDrag";
import type { SkillColor, SkillTypeRow, SkillTypes } from "../../types/studio";
import { ChipGroup } from "../ui/ChipGroup";
import { DraggedChip, GapMark, Grip } from "../ui/DragParts";
import { SkillIcon } from "../icons/SkillIcon";

type Kind = "general" | "style" | "distance";
const KINDS: readonly { value: Kind; label: string }[] = [
  { value: "general", label: "通用的" },
  { value: "style", label: "限定跑法的" },
  { value: "distance", label: "限定距离的" },
];
const kindsOf = (row: SkillTypeRow) => KINDS.map(({ value }) => value).filter((kind) => row[kind]);
const used = (row: SkillTypeRow) => row.general || row.style || row.distance;
/** Green skills for one course or season are cheap and rarely wanted. */
const added = (row: SkillTypeRow): SkillTypeRow => ({ ...row, general: row.color !== "green", style: true, distance: row.color !== "green" });

/** The colors the last points go to, from left to right. */
export function LeftoverColors({ types, onChange }: { types: SkillTypes; onChange: (change: Partial<SkillTypes>) => void }) {
  const [picked, setPicked] = useState<SkillColor | null>(null);
  const on = types.order.filter(used);
  const open = on.find((row) => row.color === picked);
  const off = types.order.filter((row) => !used(row));
  const save = (next: SkillTypeRow[], rest = off) => onChange({ order: [...next, ...rest] });
  const colors = on.map((row) => row.color);
  const move = (color: SkillColor, at: number) => {
    const row = on.find((row) => row.color === color);
    if (!row || at < 0 || at >= on.length || on[at] === row) return;
    const next = on.filter((other) => other !== row);
    next.splice(at, 0, row);
    save(next);
  };
  const { box, drag, handlers } = useChipDrag<"on", SkillColor>((color, { at }) => move(color, at));
  const others = colors.filter((color) => color !== drag?.id);
  const gap = drag?.over && drag.over.at !== colors.indexOf(drag.id) ? drag.over.at : null;
  return (
    <div ref={box} className="flex flex-col gap-2 text-[12.5px]">
      <ol data-row="on" className="flex flex-wrap items-center gap-1.5" aria-label="剩下的点数按这个顺序买">
        {on.map((row, i) => {
          const { label } = SKILL_COLORS[row.color];
          return (
            <li
              key={row.color}
              data-chip={row.color}
              className="cs-inset relative inline-flex items-center pr-1 font-semibold"
              style={drag?.id === row.color ? { opacity: 0.35, borderStyle: "dashed" } : undefined}
            >
              <GapMark side={gapSide(others, row.color, gap)} />
              <button
                type="button"
                {...handlers(row.color)}
                onKeyDown={(event) => {
                  const along = arrowOf(event)?.along;
                  if (!along) return;
                  event.preventDefault();
                  move(row.color, i + along);
                }}
                title={`${SKILL_COLORS[row.color].about}。拖动换顺序，也可以用方向键`}
                aria-expanded={picked === row.color}
                onClick={() => setPicked(picked === row.color ? null : row.color)}
                className={`inline-flex select-none items-center gap-1.5 rounded-[11px] py-1 pl-2 pr-1.5 ${drag?.id === row.color ? "cursor-grabbing" : "cursor-grab"}`}
                style={{ textDecoration: picked === row.color ? "underline" : undefined, textUnderlineOffset: 4 }}
              >
                <Grip />
                <span className="text-[11px] font-bold tabular-nums" style={{ color: "var(--cs-primary-text)" }}>{i + 1}</span>
                <SkillIcon color={row.color} size={16} />
                {label}
                {kindsOf(row).length < KINDS.length && (
                  <span className="text-[11px] font-normal" style={{ color: "var(--cs-ink-muted)" }}>
                    只买{kindsOf(row).map((kind) => KINDS.find(({ value }) => value === kind)!.label).join("、")}
                  </span>
                )}
              </button>
              <button
                type="button"
                onClick={() => save(on.filter((old) => old !== row), [...off, { ...row, general: false, style: false, distance: false }])}
                className="cs-btn cs-btn-ghost p-0.5"
                aria-label={`${label}放到最后`}
              >
                <X className="w-3 h-3" />
              </button>
            </li>
          );
        })}
      </ol>
      {drag && (
        <DraggedChip left={drag.left} top={drag.top}>
          <SkillIcon color={drag.id} size={16} />
          {SKILL_COLORS[drag.id].label}
        </DraggedChip>
      )}
      {open && (
        <div className="flex flex-wrap items-center gap-2">
          {SKILL_COLORS[open.color].label}买哪些
          <ChipGroup
            label={`${SKILL_COLORS[open.color].label}买哪些`}
            options={KINDS}
            value={kindsOf(open)}
            onChange={(kinds) =>
              save(on.map((row) => row === open
                ? { ...row, general: kinds.includes("general"), style: kinds.includes("style"), distance: kinds.includes("distance") }
                : row))
            }
          />
        </div>
      )}
      {off.length > 0 && (
        <p className="flex flex-wrap items-center gap-1.5" style={{ color: "var(--cs-ink-muted)" }}>
          这些最后才买
          {off.map((row) => (
            <button
              key={row.color}
              type="button"
              onClick={() => save([...on, added(row)], off.filter((old) => old !== row))}
              className="inline-flex items-center gap-1 rounded-lg px-2 py-0.5 cursor-pointer"
              style={{ border: "1px dashed var(--cs-border-strong)" }}
              aria-label={`把${SKILL_COLORS[row.color].label}排进来`}
            >
              <Plus className="w-3 h-3" />
              <SkillIcon color={row.color} size={14} />
              {SKILL_COLORS[row.color].label}
            </button>
          ))}
        </p>
      )}
    </div>
  );
}
