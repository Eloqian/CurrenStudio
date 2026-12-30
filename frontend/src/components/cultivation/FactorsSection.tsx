import { Dices, Star } from "lucide-react";
import { useSetting } from "../../lib/useSetting";
import { Card, Notice, NumberField, SectionTitle, SettingRow, ToggleRow } from "../ui/Primitives";
import { FactorOrder } from "./FactorOrder";
import { FactorScores } from "./FactorScores";
import { FactorTrial } from "./FactorTrial";
import { ShareSettings } from "./ShareSettings";

export function FactorsSection() {
  const [factors, setFactors] = useSetting("factor_targets");
  const [policy, setPolicy] = useSetting("policy");
  const [prep, setPrep] = useSetting("prep");

  return (
    <>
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
        <ShareSettings page="factors" icon={Star} tone="gold" title="选因子" subtitle="得分 = 基础分 × 星级比例。蓝、红因子可以拖动交换同色分数。" />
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
