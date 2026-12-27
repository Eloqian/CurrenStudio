import { APTITUDE_LABELS, STATS } from "../../lib/labels";
import type { AptitudeTag, ParentFilter, StarFloor } from "../../types/studio";
import { ChipGroup } from "../ui/ChipGroup";
import { FieldBlock, SelectField } from "../ui/Primitives";

const STAR_OPTIONS: readonly { value: StarFloor; label: string }[] = [
  { value: "any", label: "不限星数" },
  { value: "at_least2", label: "2 星以上" },
  { value: "only3", label: "只要 3 星" },
];
const APTITUDE_OPTIONS = (Object.keys(APTITUDE_LABELS) as AptitudeTag[]).map((value) => ({
  value,
  label: APTITUDE_LABELS[value],
}));
const STAT_OPTIONS = STATS.map(({ key, label }) => ({ value: key, label }));

/** Uses the game's own parent filter: blue and red factors. */
export function ParentFilterRows({
  owner,
  filter,
  onChange,
}: {
  owner: string;
  filter: ParentFilter;
  onChange: (next: ParentFilter) => void;
}) {
  return (
    <>
      <FieldBlock title={`${owner}要有的蓝色因子`} description="一个都不选就是不限">
        <ChipGroup
          label={`${owner}的蓝色因子`}
          options={STAT_OPTIONS}
          value={filter.blue_stats}
          onChange={(blue_stats) => onChange({ ...filter, blue_stats, ...(!blue_stats.length && { blue_min_stars: "any" as const }) })}
        />
        {filter.blue_stats.length > 0 && (
        <SelectField
          label={`${owner}的蓝色因子星数`}
          value={filter.blue_min_stars}
          options={STAR_OPTIONS}
          onChange={(blue_min_stars) => onChange({ ...filter, blue_min_stars })}
        />
        )}
      </FieldBlock>
      <FieldBlock title={`${owner}要有的红色因子`} description="一个都不选就是不限">
        <ChipGroup
          label={`${owner}的红色因子`}
          options={APTITUDE_OPTIONS}
          value={filter.red_aptitudes}
          onChange={(red_aptitudes) => onChange({ ...filter, red_aptitudes, ...(!red_aptitudes.length && { red_min_stars: "any" as const }) })}
        />
        {filter.red_aptitudes.length > 0 && (
        <SelectField
          label={`${owner}的红色因子星数`}
          value={filter.red_min_stars}
          options={STAR_OPTIONS}
          onChange={(red_min_stars) => onChange({ ...filter, red_min_stars })}
        />
        )}
      </FieldBlock>
    </>
  );
}
