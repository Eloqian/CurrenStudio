import { Dna, Layers3, Repeat2, UserRound } from "lucide-react";
import { useSetting } from "../../lib/useSetting";
import type { TpRecovery } from "../../types/studio";
import { CatalogPicker } from "../ui/CatalogPicker";
import { Card, ChoicePills, FieldBlock, NumberField, SectionTitle, SettingRow, ToggleRow } from "../ui/Primitives";
import { ParentFilterRows } from "./ParentFilterRows";
import { TrainerCard } from "./TrainerCard";

const DECK_OPTIONS = [
  { value: 0, label: "用当前的" },
  ...Array.from({ length: 10 }, (_, i) => ({ value: i + 1, label: String(i + 1) })),
];

/** The same limit as policy.max_runs in the backend. */
const MAX_RUNS = 999;

const TP_HINTS: Record<TpRecovery, string> = {
  wait: "不用药也不花萝卜",
  drink_only: "药用完后等自然恢复，不花萝卜",
};

export function TeamSection() {
  const [prep, setPrep] = useSetting("prep");
  const [policy, setPolicy] = useSetting("policy");
  const keep = prep.preserve_current_parents_and_deck;

  return (
    <>
      <Card className="px-5 py-2">
        <ToggleRow
          title="用游戏里现在选好的"
          description="角色、种马和自己的卡组都不改，请先在游戏里配好。借的卡每局结束会被收回，按下面的设置再借"
          checked={keep}
          onChange={(next) => setPrep({ preserve_current_parents_and_deck: next })}
        />
      </Card>

      {!keep && (
        <Card className="p-5 flex flex-col gap-3">
          <SectionTitle icon={UserRound} title="养成角色" subtitle="不选就用游戏里当前选中的那位" />
          <CatalogPicker
            kind="trainees"
            value={prep.trainee_id === null ? [] : [prep.trainee_id]}
            onChange={([trainee_id = null]) => setPrep({ trainee_id })}
            max={1}
            placeholder="输入角色名字"
          />
        </Card>
      )}

      <Card className="p-5 flex flex-col gap-1">
        <SectionTitle icon={Layers3} tone="gold" title={keep ? "借的卡" : "协助卡"} />
        {!keep && (
          <FieldBlock title="自己的卡组">
            <ChoicePills
              label="自己的卡组"
              value={prep.deck_preset ?? 0}
              options={DECK_OPTIONS}
              onChange={(n) => setPrep({ deck_preset: n || null })}
            />
          </FieldBlock>
        )}
        <FieldBlock title="要借的卡">
          <CatalogPicker
            kind="supports"
            value={prep.borrow_card_id === null ? [] : [prep.borrow_card_id]}
            onChange={([borrow_card_id = null]) => setPrep({ borrow_card_id })}
            max={1}
            placeholder="输入协助卡名字"
          />
        </FieldBlock>
        <FieldBlock title="借不到时换这些" description="列表里没有上面那张时，按编号依次借。想换顺序就移除后重新添加">
          <CatalogPicker
            kind="supports"
            value={prep.fallback_borrow_card_ids}
            onChange={(fallback_borrow_card_ids) => setPrep({ fallback_borrow_card_ids })}
            placeholder="输入协助卡名字"
          />
        </FieldBlock>
        <div className="grid lg:grid-cols-2 gap-x-8">
          <ToggleRow
            title="只借满破的卡"
            checked={prep.require_mlb_friend}
            onChange={(require_mlb_friend) => setPrep({ require_mlb_friend })}
          />
          <ToggleRow
            title="只借好友的卡"
            checked={prep.prefer_friend_only}
            onChange={(prefer_friend_only) => setPrep({ prefer_friend_only })}
          />
          <SettingRow
            title="借卡列表最多刷新几次"
            description="列表里主选和备选都没有时才刷新。刷完还没有就停下来，不开局"
            control={
              <NumberField
                label="借卡列表最多刷新几次"
                value={prep.max_friend_picker_refreshes}
                min={0}
                max={30}
                onCommit={(max_friend_picker_refreshes) => setPrep({ max_friend_picker_refreshes })}
              />
            }
          />
        </div>
      </Card>

      {!keep && (
        <Card className="p-5 flex flex-col gap-1">
          <SectionTitle icon={Dna} tone="coral" title="种马" subtitle="不设条件就用游戏里现在的那两位。没有好友的种马可借时，第二位也用自己的" />
          <div className="grid lg:grid-cols-2 gap-x-8">
            <ParentFilterRows
              owner="自己的种马"
              filter={prep.legacy_self_filter}
              onChange={(legacy_self_filter) => setPrep({ legacy_self_filter })}
            />
            <ParentFilterRows
              owner="借来的种马"
              filter={prep.legacy_friend_filter}
              onChange={(legacy_friend_filter) => setPrep({ legacy_friend_filter })}
            />
          </div>
        </Card>
      )}

      <TrainerCard />

      <Card className="p-5 flex flex-col gap-1">
        <SectionTitle icon={Repeat2} tone="mint" title="连续养成" subtitle="跑完一局自动开下一局" />
        <SettingRow
          title="跑几局"
          control={
            <NumberField label="跑几局" value={policy.max_runs} min={1} max={MAX_RUNS} onCommit={(max_runs) => setPolicy({ max_runs })} />
          }
        />
        <SettingRow
          title="养成模式"
          description="只在“训练员技能考试”活动期间有得选，平时都是普通"
          control={
            <ChoicePills
              label="养成模式"
              value={prep.event_difficulty_tier === 0 ? 0 : 1}
              options={[
                { value: 0, label: "普通" },
                { value: 1, label: "训练员技能考试" },
              ]}
              onChange={(event_difficulty_tier) => setPrep({ event_difficulty_tier })}
            />
          }
        />
        <SettingRow
          title="TP 不够时"
          description={TP_HINTS[prep.tp_recovery]}
          control={
            <ChoicePills
              label="TP 不够时"
              value={prep.tp_recovery}
              options={[
                { value: "wait", label: "等它恢复" },
                { value: "drink_only", label: "用恢复药" },
              ]}
              onChange={(tp_recovery) => setPrep({ tp_recovery })}
            />
          }
        />
        <ToggleRow
          title="双倍 TP 活动"
          description="活动期间每局花双倍 TP，拿双倍奖励。活动结束后不起作用，不用关"
          checked={prep.double_tp_event}
          onChange={(double_tp_event) => setPrep({ double_tp_event })}
        />
      </Card>
    </>
  );
}
