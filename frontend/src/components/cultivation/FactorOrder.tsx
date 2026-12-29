import { moveItem } from "../../lib/factorMoves";
import { APTITUDE_LABELS, STATS } from "../../lib/labels";
import { arrowOf, gapSide, useChipDrag } from "../../lib/useChipDrag";
import type { AppConfig } from "../../types/studio";
import { DraggedChip, GapMark, Grip } from "../ui/DragParts";
import { FieldBlock, SelectField } from "../ui/Primitives";

type FactorTargets = AppConfig["factor_targets"];

const FACTORS = [
  ...STATS.map(({ key, label }) => ({ value: key as string, label: label as string })),
  ...Object.entries(APTITUDE_LABELS).map(([value, label]) => ({ value, label })),
];
const PLACES = ["首选", "备选 1", "备选 2"];

/** The factor fixed with 指定因子通行证 when a career ends. */
export function FactorOrder({ targets, onChange }: { targets: FactorTargets; onChange: (change: Partial<FactorTargets>) => void }) {
  const order = targets.order ?? [];
  const move = (key: string, at: number) => {
    const next = moveItem(order, key, at);
    if (next) onChange({ order: next });
  };
  const { box, drag, handlers } = useChipDrag<"order", string>((key, { at }) => move(key, at));
  const gap = drag?.over && drag.over.at !== order.indexOf(drag.id) ? drag.over.at : null;
  const others = order.filter((value) => value !== drag?.id);
  const name = (key: string) => FACTORS.find((f) => f.value === key)?.label;
  const pick = (place: number, key: string) => {
    const others = order.filter((old, i) => i !== place && old !== key);
    onChange({ order: key ? [...others.slice(0, place), key, ...others.slice(place)] : others });
  };
  return (
    <FieldBlock
      title="指定因子"
      description="指定因子通行证生效时，养成结束会指定这个因子。适性不到 A 的不能指定，会改用备选。不花宝石；没有通行证就照常结束"
    >
      <div ref={box} className="flex flex-wrap items-center gap-2">
        <div data-row="order" className="flex flex-wrap gap-2">
          {PLACES.slice(0, order.length + 1).map((place, i) => {
            const key = order[i];
            return (
              <div
                key={key ?? "add"}
                data-chip={key}
                className="cs-inset relative inline-flex items-center gap-2 px-3 py-1.5 text-[12.5px]"
                style={key && drag?.id === key ? { opacity: 0.35, borderStyle: "dashed" } : undefined}
              >
                {key && order.length > 1 ? (
                  <>
                    <GapMark side={gapSide(others, key, gap)} />
                    <button
                      type="button"
                      {...handlers(key)}
                      aria-label={`${place}${name(key)}，拖动或按方向键换顺序`}
                      className="inline-flex select-none items-center gap-1 font-bold cursor-grab active:cursor-grabbing"
                      onKeyDown={(event) => {
                        const arrow = arrowOf(event);
                        if (!arrow) return;
                        event.preventDefault();
                        move(key, i + (arrow.along || arrow.across));
                      }}
                    >
                      <Grip visible />
                      {place}
                    </button>
                  </>
                ) : <b>{place}</b>}
                <SelectField
                  label={`指定因子${place}`}
                  value={key ?? ""}
                  options={[{ value: "", label: i === 0 ? "不指定" : "没有" }, ...FACTORS.filter(({ value }) => !order.slice(0, i).includes(value))]}
                  onChange={(next) => pick(i, next)}
                />
              </div>
            );
          })}
        </div>
        {order.length > 1 && <span className="text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>拖动换顺序</span>}
        {drag && <DraggedChip left={drag.left} top={drag.top}>{name(drag.id)}</DraggedChip>}
      </div>
    </FieldBlock>
  );
}
