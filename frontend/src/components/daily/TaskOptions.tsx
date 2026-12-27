import { SHOE_TYPES, shoesChosen } from "../../lib/labels";
import { useSetting } from "../../lib/useSetting";
import type { DailySwitch } from "../../types/studio";
import { ChipGroup } from "../ui/ChipGroup";
import { FieldBlock, Notice, NumberField, SelectField, SettingRow } from "../ui/Primitives";

const DIFFICULTIES = ["简单", "普通", "困难", "高难"] as const;
const SHOE_OPTIONS = SHOE_TYPES.map((label, i) => ({ value: i + 1, label }));

function TeamTrialsOptions() {
  const [daily, setDaily] = useSetting("daily");
  return (
    <>
      <SettingRow
        title="选第几个对手"
        description="从上往下数"
        control={
          <SelectField
            label="选第几个对手"
            value={daily.team_trials_opponent}
            options={[1, 2, 3].map((value) => ({ value, label: `第 ${value} 个` }))}
            onChange={(team_trials_opponent) => setDaily({ team_trials_opponent })}
          />
        }
      />
    </>
  );
}

function DailyRaceOptions() {
  const [daily, setDaily] = useSetting("daily");
  return (
    <>
      <SettingRow
        title="打哪种比赛"
        control={
          <SelectField
            label="打哪种比赛"
            value={daily.daily_race_kind}
            options={[
              { value: "money", label: "月光奖（金币）" },
              { value: "sp", label: "木星杯（支援点）" },
            ]}
            onChange={(daily_race_kind) => setDaily({ daily_race_kind })}
          />
        }
      />
      <SettingRow
        title="难度"
        control={
          <SelectField
            label="日常赛事难度"
            value={daily.difficulty ?? 0}
            options={[
              { value: 0, label: "能打的最高难度" },
              ...DIFFICULTIES.map((label, i) => ({ value: i + 1, label })),
            ]}
            onChange={(difficulty) => setDaily({ difficulty: difficulty || null })}
          />
        }
      />
    </>
  );
}

function LegendRaceOptions() {
  const [daily, setDaily] = useSetting("daily");
  return (
    <>
      <SettingRow
        title="打第几个对手"
        description="按游戏列表的顺序数，从左到右、从上到下"
        control={
          <NumberField
            label="打第几个对手"
            value={daily.legend_race_slot}
            min={1}
            max={98}
            onCommit={(legend_race_slot) => setDaily({ legend_race_slot })}
          />
        }
      />
    </>
  );
}

function ClubShoeOptions() {
  const [daily, setDaily] = useSetting("daily");
  return (
    <>
      {!shoesChosen(daily) && <Notice>还没选要求哪种、捐哪些，这一项不会做任何事。</Notice>}
      <SettingRow
        title="求哪种跑鞋"
        control={
          <SelectField
            label="求哪种跑鞋"
            value={daily.club_request_shoe_type ?? 0}
            options={[{ value: 0, label: "不求" }, ...SHOE_OPTIONS]}
            onChange={(shoe) => setDaily({ club_request_shoes: shoe > 0, club_request_shoe_type: shoe || null })}
          />
        }
      />
      <FieldBlock title="愿意捐哪些跑鞋" description="每次只捐给一个人，一种都不选就不捐">
        <ChipGroup
          label="愿意捐哪些跑鞋"
          options={SHOE_OPTIONS}
          value={daily.club_donate_shoe_types}
          onChange={(club_donate_shoe_types) => setDaily({ club_donate_shoe_types })}
        />
      </FieldBlock>
    </>
  );
}

/** Extra settings for the tasks that have any. */
export const TASK_OPTIONS: Partial<Record<DailySwitch, () => React.JSX.Element>> = {
  team_trials: TeamTrialsOptions,
  daily_races: DailyRaceOptions,
  legend_race: LegendRaceOptions,
  club_shoes: ClubShoeOptions,
};
