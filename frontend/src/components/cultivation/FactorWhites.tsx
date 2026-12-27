import { useMemo, useState } from "react";
import { ListChecks, X } from "lucide-react";
import { factorName } from "../../lib/factorScore";
import { CATALOG_MISSING } from "../../lib/labels";
import { colorName } from "../../lib/skillRanks";
import { useSkillByName } from "../../lib/useSkillByName";
import { useWholeCatalog } from "../../lib/useCatalog";
import type { AppConfig } from "../../types/studio";
import { SkillIcon } from "../icons/SkillIcon";
import { ChipGroup } from "../ui/ChipGroup";
import { NumberField, SearchField } from "../ui/Primitives";
import { ColorBlock, StarShare, TILES } from "./FactorScores";
import { MAX_SCORE, ScoreTile } from "./ScoreTile";

type FactorTargets = AppConfig["factor_targets"];
type Filter = "green" | "blue" | "yellow" | "red" | "race" | "scenario";

const FILTERS: readonly { value: Filter; label: string }[] = [
  ...(["green", "blue", "yellow", "red"] as const).map((value) => ({ value, label: colorName(value) })),
  { value: "race", label: "比赛" },
  { value: "scenario", label: "剧本" },
];

export function FactorWhites({ targets, onChange }: { targets: FactorTargets; onChange: (change: Partial<FactorTargets>) => void }) {
  const [open, setOpen] = useState(false);
  const skillOf = useSkillByName();
  const weights = targets.white_weights;
  // One row for each score in use, the highest first.
  const groups = [...new Set(Object.values(weights))].sort((a, b) => b - a)
    .map((score) => ({ score, names: Object.keys(weights).filter((name) => weights[name] === score) }));
  const top = Math.max(targets.white_weight, targets.green_weight, ...Object.values(weights));
  const give = (names: readonly string[], score: number | null) => {
    const next = { ...weights };
    for (const name of names) {
      if (score === null) delete next[name];
      else next[name] = score;
    }
    onChange({ white_weights: next });
  };
  return (
    <ColorBlock
      title="白色和绿色"
      about={<StarShare color="white" targets={targets} onChange={onChange} />}
      dot="var(--cs-ink-soft)"
      action={
        <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="cs-btn cs-btn-secondary py-1.5 px-3 text-[12.5px]">
          <ListChecks className="w-4 h-4" />
          {open ? "选好了，收起" : "加白因子"}
        </button>
      }
    >
      {open && <WhiteTable weights={weights} onGive={give} />}
      {groups.map(({ score, names }) => (
        <div key={score} className="flex items-start gap-3">
          <NumberField
            label={`这一行的分数，共 ${names.length} 个因子`}
            value={score}
            min={0}
            max={MAX_SCORE}
            className="w-[64px] shrink-0 !px-1 !text-center"
            onCommit={(next) => give(names, next)}
          />
          <ul className="flex flex-wrap gap-1.5 pt-0.5">
            {names.map((name) => {
              const skill = skillOf(name);
              return (
                <li key={name} className="cs-inset inline-flex items-center gap-1.5 py-1 pl-2 pr-1 text-[12px] font-semibold">
                  {skill && <SkillIcon color={skill.color} effect={skill.effect} icon={skill.icon} size={20} />}
                  {name}
                  <button type="button" onClick={() => give([name], null)} className="cs-btn cs-btn-ghost p-0.5" aria-label={`移除${name}`}>
                    <X className="w-3 h-3" />
                  </button>
                </li>
              );
            })}
          </ul>
        </div>
      ))}
      <div className={TILES}>
        <ScoreTile name="其他白" value={targets.white_weight} top={top} onCommit={(white_weight) => onChange({ white_weight })} />
        <ScoreTile name="绿色" value={targets.green_weight} top={top} onCommit={(green_weight) => onChange({ green_weight })} />
        <span className="self-center text-[11.5px]" style={{ color: "var(--cs-ink-muted)" }}>
          其他白就是上面没列的，几星都是这个分
        </span>
      </div>
    </ColorBlock>
  );
}

/** Set a score, then click the factors that get it. */
function WhiteTable({
  weights,
  onGive,
}: {
  weights: Record<string, number>;
  onGive: (names: readonly string[], score: number | null) => void;
}) {
  const { items: factors, missing } = useWholeCatalog("factors");
  const skillOf = useSkillByName();
  const [filters, setFilters] = useState<Filter[]>(["green"]);
  const [query, setQuery] = useState("");
  const [score, setScore] = useState(() => Math.max(40, ...Object.values(weights)));
  const text = query.trim();
  const names = useMemo(() => [...new Map((factors ?? []).map(({ name, category }) => [factorName(name), category]))], [factors]);
  const rows = names.map(([label, category]) => {
    const skill = category === "skill" ? skillOf(label) : undefined;
    return { label, skill, kind: (category === "skill" ? skill?.color.replace("gold_", "") : category) as Filter | undefined };
  });
  const shown = rows.filter(({ label, kind }) =>
    text ? label.includes(text) : filters.length === 0 || (kind !== undefined && filters.includes(kind)),
  );
  /** Scores in use, to pick with one click. */
  const used = [...new Set([...Object.values(weights), 0])].sort((x, y) => y - x).slice(0, 6);
  const labels = shown.map((row) => row.label);

  if (missing) {
    return <p className="text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>{CATALOG_MISSING}</p>;
  }
  return (
    <div className="cs-inset flex flex-col gap-3 p-3">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <ChipGroup label="看哪些因子" options={FILTERS} value={filters} onChange={setFilters} disabled={!!text} />
        <SearchField label="在全部因子里找" value={query} onChange={setQuery} className="ml-auto w-[180px]" />
      </div>
      <div className="flex flex-wrap items-center gap-2 text-[12.5px]">
        <span className="font-semibold">点因子，给</span>
        <NumberField label="点因子给多少分" value={score} min={0} max={1000} className="w-[70px] text-center" onCommit={setScore} />
        <span className="font-semibold">分</span>
        {used.map((value) => (
          <button
            key={value}
            type="button"
            aria-pressed={value === score}
            onClick={() => setScore(value)}
            className="rounded-lg px-2.5 py-1 text-[12px] font-bold tabular-nums cursor-pointer"
            style={{
              backgroundColor: value === score ? "var(--cs-primary-soft)" : "var(--cs-inset-hover)",
              color: value === score ? "var(--cs-primary-text)" : "var(--cs-ink-soft)",
            }}
          >
            {value}
          </button>
        ))}
        <button type="button" disabled={!shown.length} onClick={() => onGive(labels, score)} className="cs-btn cs-btn-secondary py-1 px-2.5 text-[12px]">
          这 {shown.length} 个都给 {score} 分
        </button>
        <span className="text-[11.5px]" style={{ color: "var(--cs-ink-muted)" }}>再点一次取消</span>
      </div>
      {shown.length === 0 ? (
        <p className="py-4 text-center text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>没有符合的因子</p>
      ) : (
        <ul className="grid max-h-[360px] gap-1.5 overflow-y-auto pr-1 [grid-template-columns:repeat(auto-fill,minmax(200px,1fr))]">
          {shown.map(({ label, skill }) => {
            const own = weights[label];
            return (
              <li key={label}>
                <button
                  type="button"
                  aria-pressed={own !== undefined}
                  onClick={() => onGive([label], own === score ? null : score)}
                  className="flex min-h-[36px] w-full items-center gap-2 rounded-lg px-2 py-1 text-left text-[12.5px] font-semibold cursor-pointer"
                  style={{ border: `1px solid ${own === undefined ? "var(--cs-border)" : "var(--cs-primary-border)"}`, backgroundColor: "var(--cs-surface)" }}
                >
                  {skill && <SkillIcon color={skill.color} effect={skill.effect} icon={skill.icon} size={22} />}
                  <span className="min-w-0 flex-1 truncate">{label}</span>
                  {own !== undefined && <span className="shrink-0 text-[12px] font-bold tabular-nums" style={{ color: "var(--cs-primary-text)" }}>{own}</span>}
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
