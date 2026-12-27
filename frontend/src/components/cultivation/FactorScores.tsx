import type { ReactNode } from "react";
import { DEFAULT_STAR_PERCENT } from "../../lib/defaults";
import { blueScores, redScore } from "../../lib/factorScore";
import { APTITUDE_LABELS, STATS } from "../../lib/labels";
import type { AppConfig, AptitudeTag, FiveStats, StarPercent } from "../../types/studio";
import { NumberField } from "../ui/Primitives";
import { FactorWhites } from "./FactorWhites";
import { ScoreTile } from "./ScoreTile";

type FactorTargets = AppConfig["factor_targets"];
const RED_TAGS = Object.keys(APTITUDE_LABELS) as AptitudeTag[];

export function ColorBlock({ title, about, dot, action, children }: { title: string; about?: ReactNode; dot: string; action?: ReactNode; children: ReactNode }) {
  return (
    <div className="cs-row flex-col items-stretch gap-2.5">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <span className="inline-flex items-center gap-2 text-[13px] font-bold">
          <span className="h-2.5 w-2.5 rounded-full" style={{ backgroundColor: dot }} />
          {title}
        </span>
        <span className="min-w-0 flex-1 text-[11.5px]" style={{ color: "var(--cs-ink-muted)" }}>
          {about}
        </span>
        {action}
      </div>
      {children}
    </div>
  );
}

export const TILES = "grid gap-2 [grid-template-columns:repeat(auto-fill,minmax(140px,1fr))]";

/** The scores of a color are those of three stars. What two and one are worth is set here. */
export function StarShare({ color, targets, onChange }: {
  color: keyof StarPercent;
  targets: FactorTargets;
  onChange: (change: Partial<FactorTargets>) => void;
}) {
  const percent = targets.star_percent ?? DEFAULT_STAR_PERCENT;
  const [one, two, three] = percent[color];
  const set = (next: StarPercent["blue"]) => onChange({ star_percent: { ...percent, [color]: next } });
  const field = "w-[48px] !px-1 !py-0.5 !text-center";
  return (
    <span className="inline-flex flex-wrap items-center gap-x-1.5 gap-y-1">
      填的是 3 星的分，2 星得
      <NumberField label={`${NAMES[color]}因子 2 星得百分之几`} value={two} min={one} max={three} className={field} onCommit={(next) => set([one, next, three])} />
      %，1 星得
      <NumberField label={`${NAMES[color]}因子 1 星得百分之几`} value={one} min={0} max={two} className={field} onCommit={(next) => set([next, two, three])} />%
    </span>
  );
}

const NAMES: Record<keyof StarPercent, string> = { blue: "蓝色", red: "红色", white: "白色和绿色" };

/** Every factor has a score of its own. */
export function FactorScores({ targets, onChange }: { targets: FactorTargets; onChange: (change: Partial<FactorTargets>) => void }) {
  const blue = blueScores(targets);
  const red = RED_TAGS.map((tag) => redScore(targets, tag));
  return (
    <div className="flex flex-col">
      <ColorBlock title="蓝色" about={<StarShare color="blue" targets={targets} onChange={onChange} />} dot="var(--cs-uaf-blue)">
        <div className={TILES}>
          {STATS.map((stat, i) => (
            <ScoreTile
              key={stat.key}
              name={stat.label}
              value={blue[i]!}
              top={Math.max(...blue)}
              onCommit={(score) => onChange({ blue_weights: blue.map((old, j) => (j === i ? score : old)) as FiveStats })}
            />
          ))}
        </div>
      </ColorBlock>
      <ColorBlock title="红色" about={<StarShare color="red" targets={targets} onChange={onChange} />} dot="var(--cs-uaf-red)">
        <div className={TILES}>
          {RED_TAGS.map((tag, i) => (
            <ScoreTile
              key={tag}
              name={APTITUDE_LABELS[tag]}
              value={red[i]!}
              top={Math.max(...red)}
              onCommit={(score) =>
                onChange({ red_weights: Object.fromEntries(RED_TAGS.map((other, j) => [other, j === i ? score : red[j]!])) })
              }
            />
          ))}
        </div>
      </ColorBlock>
      <FactorWhites targets={targets} onChange={onChange} />
    </div>
  );
}
