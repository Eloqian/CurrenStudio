import type { ReactNode } from "react";
import { DEFAULT_STAR_PERCENT } from "../../lib/defaults";
import { blueScores, redScore } from "../../lib/factorScore";
import { APTITUDE_LABELS, STATS } from "../../lib/labels";
import { arrowOf, useChipDrag } from "../../lib/useChipDrag";
import type { AppConfig, AptitudeTag, FiveStats, StarPercent } from "../../types/studio";
import { NumberField } from "../ui/Primitives";
import { DraggedChip } from "../ui/DragParts";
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

/** Blue and red have fixed positions. Dragging trades the two values within a color. */
function ScoreGrid({ labels, scores, save }: {
  labels: string[];
  scores: readonly number[];
  save: (values: number[]) => void;
}) {
  const swap = (from: number, to: number) => {
    if (to < 0 || to >= scores.length || scores[from] === scores[to]) return;
    const next = scores.slice();
    [next[from], next[to]] = [next[to], next[from]];
    save(next);
  };
  const { box, drag, handlers } = useChipDrag<"scores", number>((i, { at }) => swap(i, at), "swap");
  const top = Math.max(...scores);
  return (
    <div ref={box} data-row="scores" className={TILES}>
      {labels.map((name, i) => (
        <ScoreTile
          key={name}
          name={name}
          value={scores[i]}
          top={top}
          held={drag?.id === i}
          over={drag?.over?.at === i && drag.id !== i}
          move={{
            ...handlers(i),
            onKeyDown: (event) => {
              const arrow = arrowOf(event);
              if (!arrow || !box.current) return;
              event.preventDefault();
              const grid = box.current;
              const columns = getComputedStyle(grid).gridTemplateColumns.split(" ").length;
              const to = i + arrow.along + columns * arrow.across;
              swap(i, to);
              grid.querySelectorAll("button")[to]?.focus();
            },
          }}
          onCommit={(value) => save(scores.map((prev, j) => i === j ? value : prev))}
        />
      ))}
      {drag && <DraggedChip left={drag.left} top={drag.top}>{labels[drag.id]} · {scores[drag.id]} 分</DraggedChip>}
    </div>
  );
}

/** Every factor has a score of its own. */
export function FactorScores({ targets, onChange }: { targets: FactorTargets; onChange: (change: Partial<FactorTargets>) => void }) {
  const blue = blueScores(targets);
  const red = RED_TAGS.map((tag) => redScore(targets, tag));
  return (
    <div className="flex flex-col">
      <ColorBlock title="蓝色" about={<StarShare color="blue" targets={targets} onChange={onChange} />} dot="var(--cs-uaf-blue)">
        <ScoreGrid labels={STATS.map((stat) => stat.label)} scores={blue} save={(values) => onChange({ blue_weights: values as FiveStats })} />
      </ColorBlock>
      <ColorBlock title="红色" about={<StarShare color="red" targets={targets} onChange={onChange} />} dot="var(--cs-uaf-red)">
        <ScoreGrid
          labels={RED_TAGS.map((tag) => APTITUDE_LABELS[tag])}
          scores={red}
          save={(values) => onChange({ red_weights: Object.fromEntries(RED_TAGS.map((tag, i) => [tag, values[i]])) })}
        />
      </ColorBlock>
      <FactorWhites targets={targets} onChange={onChange} />
    </div>
  );
}
