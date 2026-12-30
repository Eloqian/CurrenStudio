import type { ReactNode } from "react";
import type { SetSection } from "../../lib/useSetting";
import { blueScores, ratesFor, redScore, setRate } from "../../lib/factorScore";
import { APTITUDE_LABELS, STATS } from "../../lib/labels";
import { arrowOf, useChipDrag } from "../../lib/useChipDrag";
import type { AppConfig, AptitudeTag, FiveStats, StarPercent } from "../../types/studio";
import { roundPoints } from "../ui/FactorLine";
import { NumberField } from "../ui/Primitives";
import { DraggedChip } from "../ui/DragParts";
import { FactorWhites } from "./FactorWhites";
import { ScoreTile } from "./ScoreTile";

type FactorTargets = AppConfig["factor_targets"];
const RED_TAGS = Object.keys(APTITUDE_LABELS) as AptitudeTag[];

export function ColorBlock({ title, about, dot, action, children }: { title: string; about?: ReactNode; dot: string; action?: ReactNode; children: ReactNode }) {
  return (
    <div className="cs-row @container flex-col items-stretch gap-2.5">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <span className="inline-flex items-center gap-2 text-[13px] font-bold">
          <span className="h-2.5 w-2.5 rounded-full" style={{ backgroundColor: dot }} />
          {title}
        </span>
        <span className="flex-auto text-[11.5px]" style={{ color: "var(--cs-ink-muted)" }}>
          {about}
        </span>
        {action}
      </div>
      {children}
    </div>
  );
}

const TILES = "grid gap-2 grid-cols-1 @[290px]:grid-cols-2 @[438px]:grid-cols-3 @[732px]:grid-cols-5";

const NAMES: Record<keyof StarPercent, string> = { blue: "蓝色", red: "红色", green: "绿色", white: "白色" };
type FactorSetter = SetSection<"factor_targets">;

export function StarShare({ color, targets, onChange }: {
  color: keyof StarPercent;
  targets: FactorTargets;
  onChange: FactorSetter;
}) {
  const rates = ratesFor(targets, color);
  return (
    <span className="inline-flex flex-wrap items-center gap-x-3 gap-y-1.5">
      {rates.map((rate, i) => (
        <span key={i} className="inline-flex items-center gap-1 whitespace-nowrap">
          <span className="font-semibold">{i + 1} 星</span>
          <NumberField
            label={`${NAMES[color]}因子 ${i + 1} 星得百分之几`}
            value={rate}
            min={rates[i - 1] ?? 0}
            max={rates[i + 1] ?? 1000}
            className="w-[54px] !px-1 !py-0.5 !text-center"
            onCommit={(next) => onChange((current) => ({ star_percent: setRate(current, color, i, next) }))}
          />
          %
        </span>
      ))}
    </span>
  );
}

/** Blue and red have fixed positions. Dragging trades the two values within a color. */
function ScoreGrid({ labels, scores, save }: {
  labels: string[];
  scores: readonly number[];
  save: (edit: (values: readonly number[]) => number[]) => void;
}) {
  const swap = (from: number, to: number) => {
    if (to < 0 || to >= scores.length || scores[from] === scores[to]) return;
    save((current) => {
      const next = current.slice();
      [next[from], next[to]] = [next[to], next[from]];
      return next;
    });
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
          onCommit={(value) => save((current) => current.map((prev, j) => i === j ? value : prev))}
        />
      ))}
      {drag && <DraggedChip left={drag.left} top={drag.top}>{labels[drag.id]} · {scores[drag.id]} 分</DraggedChip>}
    </div>
  );
}

/** Every factor has a score of its own. */
export function FactorScores({ targets, onChange }: { targets: FactorTargets; onChange: FactorSetter }) {
  const redScores = (current: FactorTargets) => RED_TAGS.map((tag) => redScore(current, tag));
  return (
    <div className="flex flex-col">
      <ColorBlock title="蓝色" about={<StarShare color="blue" targets={targets} onChange={onChange} />} dot="var(--cs-uaf-blue)">
        <ScoreGrid
          labels={STATS.map((stat) => stat.label)}
          scores={blueScores(targets)}
          save={(edit) => onChange((current) => ({ blue_weights: edit(blueScores(current)) as FiveStats }))}
        />
      </ColorBlock>
      <ColorBlock title="红色" about={<StarShare color="red" targets={targets} onChange={onChange} />} dot="var(--cs-uaf-red)">
        <ScoreGrid
          labels={RED_TAGS.map((tag) => APTITUDE_LABELS[tag])}
          scores={redScores(targets)}
          save={(edit) => onChange((current) => {
            const values = edit(redScores(current));
            return { red_weights: Object.fromEntries(RED_TAGS.map((tag, i) => [tag, values[i]])) };
          })}
        />
      </ColorBlock>
      <ColorBlock title="绿色" about={<StarShare color="green" targets={targets} onChange={onChange} />} dot="var(--cs-mint)">
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
          <div className="w-[188px]">
            <ScoreTile name="固有技能因子" value={targets.green_weight} top={targets.green_weight} onCommit={(green_weight) => onChange({ green_weight })} />
          </div>
          <span className="inline-flex flex-wrap items-center gap-x-4 gap-y-1 text-[12px] tabular-nums" style={{ color: "var(--cs-ink-muted)" }}>
            {ratesFor(targets, "green").map((rate, i) => (
              <span key={i} className="inline-flex items-center gap-1">
                <span role="img" aria-label={`${i + 1} 星`} style={{ color: "var(--cs-gold)" }}>{"★".repeat(i + 1)}</span>
                {roundPoints(targets.green_weight * rate / 100)} 分
              </span>
            ))}
          </span>
        </div>
      </ColorBlock>
      <FactorWhites targets={targets} onChange={onChange} />
    </div>
  );
}
