import { useState } from "react";
import { Star } from "lucide-react";
import { useStudioStore } from "../../store/useStudioStore";
import type { FactorChoice, FactorChoiceRoll } from "../../types/studio";
import { FactorLine, roundPoints } from "../ui/FactorLine";
import { Card, SectionTitle } from "../ui/Primitives";

const rollTitle = (roll: FactorChoiceRoll): string => roll.title ?? `第 ${roll.index + 1} 组`;

/** Which roll of factors won, and where its points came from. */
export function FactorChoiceCard() {
  const choice = useStudioStore((s) => s.snapshot.latest_factor_choice);
  if (!choice || choice.rolls.length === 0) return null;
  // A new result starts at its own choice again.
  return <Rolls key={choice.rolls.map((roll) => roll.total).join()} choice={choice} />;
}

function Rolls({ choice }: { choice: FactorChoice }) {
  const [picked, setPicked] = useState(choice.chosen);
  const shown = choice.rolls.find((roll) => roll.index === picked) ?? choice.rolls[0]!;
  return (
    <Card className="p-5 flex flex-col gap-3">
      <SectionTitle icon={Star} tone="gold" title="最近一次的因子得分" subtitle="按你在因子页设的分数算" />
      {choice.rolls.length === 1 ? (
        <p className="text-[12.5px] font-semibold">这一组 {roundPoints(shown.total)} 分</p>
      ) : (
        <div className="flex flex-wrap gap-2">
          {choice.rolls.map((roll) => (
            <button
              key={roll.index}
              type="button"
              aria-pressed={roll.index === shown.index}
              onClick={() => setPicked(roll.index)}
              className="cs-inset px-3 py-1.5 text-[12.5px] font-semibold cursor-pointer tabular-nums"
              style={roll.index === shown.index ? { outline: "2px solid var(--cs-primary)" } : undefined}
            >
              {rollTitle(roll)} · {roundPoints(roll.total)} 分{roll.index === choice.chosen && " · 选这组"}
            </button>
          ))}
        </div>
      )}
      <ul className="grid grid-cols-1 sm:grid-cols-2 gap-x-5 gap-y-1">
        {[...shown.factors]
          .sort((a, b) => b.points - a.points)
          .map((factor, i) => (
            <li key={`${factor.kind}-${factor.name}-${i}`}>
              <FactorLine factor={factor} />
            </li>
          ))}
      </ul>
      {(shown.group_points > 0 || !shown.qualified) && (
        <p className="text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>
          {shown.qualified
            ? `符合以前设的因子条件，另加 ${shown.group_points} 分。`
            : "不符合以前设的因子条件，可以到“养成 > 因子”去掉。"}
        </p>
      )}
    </Card>
  );
}
