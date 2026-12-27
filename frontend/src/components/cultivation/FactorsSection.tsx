import { Dices, Star } from "lucide-react";
import { GUIDE_FACTORS } from "../../lib/guidePreset";
import { useSetting } from "../../lib/useSetting";
import { Card, Notice, NumberField, SectionTitle, SettingRow, ToggleRow } from "../ui/Primitives";
import { FactorOrder } from "./FactorOrder";
import { FactorScores } from "./FactorScores";
import { FactorTrial } from "./FactorTrial";
import { GuideCard } from "./GuideCard";

export function FactorsSection() {
  const [factors, setFactors] = useSetting("factor_targets");
  const [policy, setPolicy] = useSetting("policy");
  const [prep, setPrep] = useSetting("prep");
  const { blue_weights, red_weights, white_weights } = factors;

  return (
    <>
      <GuideCard
        title="按攻略一键设好因子"
        replaces="所有因子分数和白因子"
        untouched={blue_weights.every((w) => w === 0) && !Object.keys(red_weights).length && !Object.keys(white_weights).length}
        onApply={() => setFactors(GUIDE_FACTORS)}
      />
      {factors.groups.length > 0 && (
        <Notice
          action={
            <button type="button" onClick={() => setFactors({ groups: [] })} className="cs-btn cs-btn-secondary py-1.5">
              去掉这些条件
            </button>
          }
        >
          以前设过 {factors.groups.length} 个因子条件，符合条件的会先留，分数排在后面。这里已经不能改它。
        </Notice>
      )}

      <Card className="p-5 flex flex-col gap-1">
        <SectionTitle icon={Star} tone="gold" title="选因子" subtitle="给每个因子打分，留总分最高的那一组" />
        <FactorScores targets={factors} onChange={setFactors} />
        <FactorTrial targets={factors} />
      </Card>

      <Card className="p-5 flex flex-col gap-1">
        <SectionTitle icon={Dices} title="养成结束后" subtitle="指定因子、重抽，和抽到之后做什么" />
        <FactorOrder targets={factors} onChange={setFactors} />
        <ToggleRow
          title="用免费次数重抽"
          description="免费次数会全部用完，再从所有结果里留最好的一组。不花萝卜"
          checked={policy.allow_free_factor_reroll}
          onChange={(allow_free_factor_reroll) => setPolicy({ allow_free_factor_reroll })}
        />
        <SettingRow
          title="用 TP 重抽，每次最多花多少 TP"
          description="填 0 就不用 TP 重抽"
          control={
            <NumberField
              label="重抽因子每次最多花多少 TP"
              value={factors.max_tp_per_reroll ?? 0}
              min={0}
              max={100}
              onCommit={(tp) => setFactors({ max_tp_per_reroll: tp || null })}
            />
          }
        />
        <ToggleRow
          title="抽到想要的 3 星后停下来"
          description="蓝色里分最高的，或红色里分最高的，抽到 3 星就优先留那一组，这一局结束后停下"
          checked={factors.stop_on_target_3star}
          onChange={(stop_on_target_3star) => setFactors({ stop_on_target_3star })}
        />
        <ToggleRow
          title="因子由我自己选"
          description="停在因子页面，不重抽也不确认"
          checked={prep.stop_before_factors}
          onChange={(stop_before_factors) => setPrep({ stop_before_factors })}
        />
      </Card>
    </>
  );
}
