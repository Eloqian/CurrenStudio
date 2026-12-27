import { Hourglass } from "lucide-react";
import { useSetting } from "../../lib/useSetting";
import { useStudioStore } from "../../store/useStudioStore";
import type { OfficialPolicy } from "../../types/studio";
import { Card, ChoicePills, Notice, SectionTitle, SelectField, SettingRow } from "../ui/Primitives";

export const POLICIES: readonly { value: OfficialPolicy; label: string }[] = [
  { value: "balanced", label: "重视平衡" },
  { value: "stamina", label: "重视耐力" },
  { value: "sprint", label: "重视短途赛" },
];

const PLANS = [
  { value: 0, label: "不换，用当前的" },
  ...Array.from({ length: 8 }, (_, i) => ({ value: i + 1, label: `我的参赛计划${i + 1}` })),
];

/** The AI plays every turn, or the game does it by itself and the script does what comes after. */
export function TrainerCard() {
  const [parity, setParity] = useSetting("parity");
  const { official, official_auto: byGame } = parity;
  const setOfficial = (change: Partial<typeof official>) => setParity({ official: { ...official, ...change } });
  return (
    <Card className="p-5 flex flex-col gap-1">
      <SectionTitle
        icon={Hourglass}
        tone="gold"
        title="谁来训练"
        subtitle={
          byGame
            ? "一局约 50 分钟。目标、赛程、事件和途中买技能都不起作用；结束后的技能、因子、补 TP 和局数照常"
            : "按你的目标、赛程和技能设置跑完整局"
        }
        action={
          <ChoicePills
            label="谁来训练"
            value={byGame ? "game" : "ai"}
            options={[
              { value: "ai", label: "AI 训练" },
              { value: "game", label: "游戏自主训练" },
            ]}
            onChange={(who) => setParity({ official_auto: who === "game" })}
          />
        }
      />
      {byGame && (
        <>
          <SettingRow
            title="训练方针"
            control={<ChoicePills label="训练方针" value={official.policy} options={POLICIES} onChange={(policy) => setOfficial({ policy })} />}
          />
          <SettingRow
            title="参赛计划"
            description="开局前自动启用游戏里存好的这一套。计划和“优先技能”要先在游戏里设好"
            control={
              <SelectField
                label="用哪一套参赛计划"
                value={official.race_plan ?? 0}
                options={PLANS}
                onChange={(plan) => setOfficial({ race_plan: plan || null })}
              />
            }
          />
        </>
      )}
    </Card>
  );
}

/** On the pages that do nothing while the game trains by itself. */
export function TrainedByGame({ children }: { children: string }) {
  const byGame = useStudioStore((s) => s.config.parity.official_auto);
  const openTab = useStudioStore((s) => s.openTab);
  if (!byGame) return null;
  return (
    <Notice
      action={
        <button type="button" onClick={() => openTab("cultivation", "team")} className="cs-btn cs-btn-secondary py-1.5">
          去修改
        </button>
      }
    >
      现在由游戏自主训练，{children}
    </Notice>
  );
}
