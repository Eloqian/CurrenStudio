import { Flag } from "lucide-react";
import type { ReactNode } from "react";
import { STYLE_LABELS } from "../../lib/labels";
import { useSetting } from "../../lib/useSetting";
import { useStudioStore } from "../../store/useStudioStore";
import type { AppConfig, RunningStyle } from "../../types/studio";
import { Card, NumberField, SectionTitle, SelectField, SettingRow, ToggleRow } from "../ui/Primitives";
import { RaceCalendar } from "./RaceCalendar";
import { TrainedByGame } from "./TrainerCard";

const STYLE_OPTIONS = (Object.keys(STYLE_LABELS) as RunningStyle[]).map((value) => ({ value, label: STYLE_LABELS[value] }));
const STYLE_OR_DEFAULT = [{ value: "", label: "和默认一样" }, ...STYLE_OPTIONS] as const;

type Consecutive = "ask" | "skip" | "run";
const CONSECUTIVE_VALUES: Record<Consecutive, boolean | null> = { ask: null, skip: false, run: true };

const FLOOR_OPTIONS = [
  { value: "", label: "不限" },
  ...["A", "B", "C", "D", "E", "F"].map((grade) => ({ value: grade, label: `${grade} 以上` })),
];
const counted = (none: string, unit: string) =>
  Array.from({ length: 6 }, (_, value) => ({ value, label: value === 0 ? none : `${value} ${unit}` }));

function Part({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="pt-3">
      <h4 className="text-[12.5px] font-extrabold" style={{ color: "var(--cs-primary-text)" }}>
        {title}
      </h4>
      <div className="grid md:grid-cols-2 gap-x-8">{children}</div>
    </section>
  );
}

export function RacesSection() {
  const [races, setRaces] = useSetting("races");
  const updateConfig = useStudioStore((s) => s.updateConfig);

  // The engine uses alarms only while the date policy is on, so one number drives both.
  const setAlarms = (max_alarms_per_run: number) =>
    void updateConfig(
      (c): AppConfig => ({
        ...c,
        races: { ...c.races, max_alarms_per_run },
        parity: { ...c.parity, alarm_date_policy: { ...c.parity.alarm_date_policy, enabled: max_alarms_per_run > 0 } },
      }),
    );

  const hasSchedule = Object.keys(races.target_races_by_turn).length > 0;
  const consecutive: Consecutive = races.allow_consecutive === null ? "ask" : races.allow_consecutive ? "run" : "skip";
  const floor = (title: string, key: "min_surface_aptitude_grade" | "min_distance_aptitude_grade", description: string) => (
    <SettingRow
      title={title}
      description={description}
      control={
        <SelectField label={title} value={races[key] ?? ""} options={FLOOR_OPTIONS} onChange={(grade) => setRaces({ [key]: grade || null })} />
      }
    />
  );

  return (
    <>
      <TrainedByGame>这一页不起作用。比赛按游戏里的“我的参赛计划”来。</TrainedByGame>
      <RaceCalendar />
      <Card className="p-5">
        <SectionTitle icon={Flag} tone="sky" title="怎么跑" />
        <Part title="选比赛">
          {hasSchedule ? (
            <>
              <ToggleRow
                title="赢过的比赛不再跑"
                description="第二年赢了的比赛，第三年同一场就跳过，回合留给训练"
                checked={races.skip_won_repeats}
                onChange={(skip_won_repeats) => setRaces({ skip_won_repeats })}
              />
              {floor("场地适性不够就跳过", "min_surface_aptitude_grade", "草地或泥地适性低于这个等级时，不去赛程里的这场")}
              {floor("距离适性不够就跳过", "min_distance_aptitude_grade", "距离适性低于这个等级时，不去赛程里的这场")}
            </>
          ) : (
            <>
              <ToggleRow
                title="有 G1 就参加"
                description="当天有 G1 就报名，不看场地和距离适性。会占用训练回合"
                checked={races.enable_optional_g1}
                onChange={(enable_optional_g1) => setRaces({ enable_optional_g1 })}
              />
              <ToggleRow
                title="粉丝不够时多参加比赛"
                description="挑粉丝最多的报名，不看适性"
                checked={races.enable_fan_farming}
                onChange={(enable_fan_farming) => setRaces({ enable_fan_farming })}
              />
              {races.enable_fan_farming && (
                <SettingRow
                  title="粉丝到多少为止"
                  control={
                    <NumberField
                      label="粉丝到多少为止"
                      value={races.target_fans}
                      min={0}
                      max={9_999_999}
                      className="w-[110px]"
                      onCommit={(target_fans) => setRaces({ target_fans })}
                    />
                  }
                />
              )}
            </>
          )}
          <SettingRow
            title="连续参赛太多次的提醒"
            description="连续跑第 3 场起，游戏会提醒状态可能变差。养成目标当天需要的比赛总会参加"
            control={
              <SelectField
                label="连续参赛太多次的提醒"
                value={consecutive}
                options={[
                  { value: "ask", label: "停下来等我决定" },
                  { value: "skip", label: "不参加这场" },
                  { value: "run", label: "继续参加" },
                ]}
                onChange={(next: Consecutive) => setRaces({ allow_consecutive: CONSECUTIVE_VALUES[next] })}
              />
            }
          />
        </Part>
        <Part title="跑法">
          <SettingRow
            title="默认"
            control={
              <SelectField
                label="默认跑法"
                value={races.preferred_style}
                options={STYLE_OPTIONS}
                onChange={(preferred_style) => setRaces({ preferred_style })}
              />
            }
          />
          <SettingRow
            title="出道战"
            control={
              <SelectField
                label="出道战的跑法"
                value={races.debut_style ?? ""}
                options={STYLE_OR_DEFAULT}
                onChange={(style) => setRaces({ debut_style: style || null })}
              />
            }
          />
          <SettingRow
            title="决赛"
            control={
              <SelectField
                label="决赛的跑法"
                value={races.finals_style ?? ""}
                options={STYLE_OR_DEFAULT}
                onChange={(style) => setRaces({ finals_style: style || null })}
              />
            }
          />
        </Part>
        <Part title="闹钟">
          <SettingRow
            title="每局最多用几个"
            description="没拿第 1 就重赛。先用当天免费的，免费的不算在这里。不会花萝卜买闹钟"
            control={<SelectField label="每局最多用几个闹钟" value={races.max_alarms_per_run} options={counted("不用", "个")} onChange={setAlarms} />}
          />
          {races.max_alarms_per_run > 0 && (
            <>
              <SettingRow
                title="同一场最多重赛几次"
                control={
                  <SelectField
                    label="同一场最多重赛几次"
                    value={races.max_alarms_per_race}
                    options={counted("不限", "次")}
                    onChange={(max_alarms_per_race) => setRaces({ max_alarms_per_race })}
                  />
                }
              />
              <SettingRow
                title="用在哪些比赛"
                description={races.alarm_phase === "g1_only" ? "决赛不算 G1，输了不会重赛。认不出等级的比赛也不会" : undefined}
                control={
                  <SelectField
                    label="闹钟用在哪些比赛"
                    value={races.alarm_phase}
                    options={[
                      { value: "all", label: "所有比赛" },
                      { value: "g1_only", label: "只在 G1" },
                      { value: "years1_to3", label: "决赛以外" },
                      { value: "finals_only", label: "只在决赛" },
                    ]}
                    onChange={(alarm_phase) => setRaces({ alarm_phase })}
                  />
                }
              />
            </>
          )}
        </Part>
      </Card>
    </>
  );
}
