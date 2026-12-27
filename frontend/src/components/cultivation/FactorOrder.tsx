import { APTITUDE_LABELS, STATS } from "../../lib/labels";
import type { AppConfig } from "../../types/studio";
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
  const pick = (place: number, key: string) => {
    const others = order.filter((old, i) => i !== place && old !== key);
    onChange({ order: key ? [...others.slice(0, place), key, ...others.slice(place)] : others });
  };
  return (
    <FieldBlock
      title="指定因子"
      description="指定因子通行证生效时，养成结束会指定这个因子。适性不到 A 的不能指定，会改用备选。不花宝石；没有通行证就照常结束"
    >
      {PLACES.slice(0, order.length + 1).map((place, i) => (
        <label key={place} className="cs-inset inline-flex items-center gap-2 px-3 py-1.5 text-[12.5px]">
          <b>{place}</b>
          <SelectField
            label={`指定因子${place}`}
            value={order[i] ?? ""}
            options={[{ value: "", label: i === 0 ? "不指定" : "没有" }, ...FACTORS.filter(({ value }) => !order.slice(0, i).includes(value))]}
            onChange={(key) => pick(i, key)}
          />
        </label>
      ))}
    </FieldBlock>
  );
}
