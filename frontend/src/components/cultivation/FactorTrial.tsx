import { Trophy } from "lucide-react";
import { factorScore, isTarget } from "../../lib/factorScore";
import { useStudioStore } from "../../store/useStudioStore";
import type { AppConfig, FactorPoints } from "../../types/studio";
import { FactorLine, roundPoints } from "../ui/FactorLine";

type Factor = Omit<FactorPoints, "points">;
const white = (name: string, stars: number): Factor => ({ kind: "white", name, stars });
/** Made-up rolls, for a player without a finished career. */
const SAMPLE: { title: string; factors: Factor[] }[] = [
  {
    title: "第 1 组",
    factors: [
      { kind: "blue", name: "wit", stars: 2 },
      { kind: "red", name: "long", stars: 3 },
      white("回避失速优俊少女", 2), white("菊花奖", 3), white("我行我素", 2), white("锐利脚步", 2), white("中距离直线", 2),
    ],
  },
  {
    title: "第 2 组",
    factors: [
      { kind: "blue", name: "stamina", stars: 2 },
      { kind: "red", name: "medium", stars: 2 },
      white("登山家", 1), white("深呼吸", 2), white("逆时针", 2), white("向前抢位", 1), white("标准距离", 2), white("领跑直线", 2), white("天王奖（春）", 2), white("翻涌的热情", 2),
    ],
  },
  {
    title: "第 3 组",
    factors: [
      { kind: "blue", name: "power", stars: 3 },
      { kind: "red", name: "mile", stars: 1 },
      white("晴天", 1), white("孤狼", 1),
    ],
  },
];

/** The rolls of the last career under the settings on this page, so a change shows what it does. */
export function FactorTrial({ targets }: { targets: AppConfig["factor_targets"] }) {
  const last = useStudioStore((s) => s.snapshot.latest_factor_choice);
  const real = last && last.rolls.length > 1;
  const rolls = (real ? last.rolls.map((roll, i) => ({ title: roll.title ?? `第 ${i + 1} 组`, factors: roll.factors as Factor[] })) : SAMPLE).map(
    ({ title, factors }) => {
      const scored = factors.map((factor) => ({ ...factor, points: factorScore(targets, factor) }));
      return { title, factors: scored.sort((a, b) => b.points - a.points), total: scored.reduce((sum, f) => sum + f.points, 0), wanted: targets.stop_on_target_3star && factors.some((f) => isTarget(targets, f)) };
    },
  );
  const better = (a: (typeof rolls)[number], b: (typeof rolls)[number]) => (a.wanted === b.wanted ? a.total > b.total : a.wanted);
  const best = rolls.reduce((top, roll, i) => (better(roll, rolls[top]!) ? i : top), 0);
  return (
    <div className="flex flex-col gap-2.5 pt-3">
      <div>
        <span className="text-[13px] font-bold">试算</span>
        <span className="ml-2 text-[11.5px]" style={{ color: "var(--cs-ink-muted)" }}>
          {real ? "上一局抽到的几组" : "三组示例"}，按现在的设置会留哪组
        </span>
      </div>
      <ul className="grid gap-2.5 [grid-template-columns:repeat(auto-fit,minmax(200px,1fr))]">
        {rolls.map((roll, i) => (
          <li
            key={i}
            className="cs-inset flex flex-col gap-1.5 p-3"
            style={{ outline: i === best ? "2px solid var(--cs-primary)" : undefined }}
          >
            <span className="flex items-baseline justify-between gap-2 text-[12.5px] font-bold">
              <span className="inline-flex items-center gap-1.5">
                {roll.title}
                {i === best && (
                  <span className="inline-flex items-center gap-1 text-[11.5px]" style={{ color: "var(--cs-primary-text)" }}>
                    <Trophy className="w-3.5 h-3.5" />
                    留这组
                  </span>
                )}
              </span>
              <span className="text-[17px] tabular-nums">{roundPoints(roll.total)}</span>
            </span>
            {roll.factors.slice(0, 6).map((factor, j) => (
              <FactorLine key={j} factor={factor} />
            ))}
            {roll.factors.length > 6 && (
              <span className="text-[11.5px]" style={{ color: "var(--cs-ink-muted)" }}>
                还有 {roll.factors.length - 6} 个，共 {roundPoints(roll.factors.slice(6).reduce((sum, f) => sum + f.points, 0))} 分
              </span>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}
