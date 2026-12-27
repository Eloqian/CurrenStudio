import { Dices, MessageCircleQuestion, Target } from "lucide-react";
import { statRank } from "../../lib/formatters";
import { STATS } from "../../lib/labels";
import { useSetting } from "../../lib/useSetting";
import type { FiveStats, StatGroup } from "../../types/studio";
import { StatEmblem } from "../icons/StudioIcons";
import { Card, ChoicePills, CollapsibleSection, NumberField, SectionTitle, SettingRow, StatRankSeal, ToggleRow } from "../ui/Primitives";
import { EventAnswers } from "./EventAnswers";
import { TrainedByGame } from "./TrainerCard";

const OVERFLOW = [
  { value: 100, label: "照样练" },
  { value: 50, label: "少练一点" },
  { value: 0, label: "基本不练" },
] as const;
const SKILL_POINTS = [
  { value: 100, label: "普通" },
  { value: 125, label: "看重" },
  { value: 150, label: "很看重" },
] as const;
/** What the engine uses when the setting is empty. */
const SKILL_PT_SCALE_DEFAULT = 135;
/** The engine divides by the average and stops at half and at double, so three steps are all there is. */
const WEIGHTS = [
  { value: 1, label: "低" },
  { value: 2, label: "中" },
  { value: 4, label: "高" },
] as const;

/** Older settings may lie between two choices. They stay as they are until one is clicked. */
const nearest = <T extends { value: number }>(options: readonly T[], value: number): T["value"] =>
  options.reduce((best, option) => (Math.abs(option.value - value) < Math.abs(best.value - value) ? option : best)).value;

const replaceAt = (stats: FiveStats, index: number, value: number): FiveStats =>
  stats.map((old, i) => (i === index ? value : old)) as FiveStats;

export function TargetsSection() {
  const [training, setTraining] = useSetting("training");
  const [events, setEvents] = useSetting("events");
  const [group, ...rest] = training.groups;
  const setGroup = (change: Partial<StatGroup>) => setTraining({ groups: [{ ...group, ...change }, ...rest] });
  const equal = group.priorities.every((weight) => weight === group.priorities[0]);
  const weights = group.priorities.map((weight) => (equal ? 2 : weight >= 4 ? 4 : weight >= 2 ? 2 : 1)) as FiveStats;
  /** Five equal steps are saved as the default, since events also read the plain numbers. */
  const setWeights = (next: FiveStats) =>
    setGroup({ priorities: next.every((weight) => weight === next[0]) ? [1, 1, 1, 1, 1] : next });

  return (
    <>
      <TrainedByGame>这一页不起作用。</TrainedByGame>
      <Card className="p-5 flex flex-col gap-4">
        <SectionTitle
          icon={Target}
          title="每项的目标"
          subtitle="AI 会尽量往这里练，不保证都能达到。填 0 就是不设目标。重要程度只比五项之间的高低"
        />
        <div className="grid grid-cols-2 md:grid-cols-5 gap-3">
          {STATS.map((stat, i) => (
            <div key={stat.key} className="cs-inset p-2.5 flex flex-col gap-3" style={{ borderTop: `3px solid ${stat.color}` }}>
              <div className="flex items-center gap-2 text-[13px] font-bold">
                <StatEmblem index={i} />
                {stat.label}
                <span className="ml-auto">{group.targets[i]! > 0 && <StatRankSeal rank={statRank(group.targets[i]!)} />}</span>
              </div>
              <NumberField
                label={`${stat.label}目标`}
                value={group.targets[i]!}
                min={0}
                max={2000}
                className="w-full !text-center text-[22px]"
                onCommit={(value) => setGroup({ targets: replaceAt(group.targets, i, value) })}
              />
              {group.targets[i]! > 0 && (
                <span className="flex flex-col items-center gap-1 text-[11.5px]" style={{ color: "var(--cs-ink-muted)" }}>
                  重要程度
                  <ChoicePills
                    label={`${stat.label}的重要程度`}
                    value={weights[i]!}
                    options={WEIGHTS}
                    onChange={(weight) => setWeights(replaceAt(weights, i, weight))}
                  />
                </span>
              )}
            </div>
          ))}
        </div>
      </Card>

      <Card className="p-5 flex flex-col gap-1">
        <SectionTitle icon={MessageCircleQuestion} tone="sky" title="遇到事件怎么选" />
        <ToggleRow
          title="看重体力和干劲"
          description="先挑不掉体力、干劲和属性的选项。关掉后只看属性、技能和羁绊"
          checked={events.prefer_energy}
          onChange={(prefer_energy) => setEvents({ prefer_energy })}
        />
        <ToggleRow
          title="新年和赛后按体力选"
          description="体力低就选回体力的，体力够就选另一项。这几个事件不看上面那个开关"
          checked={events.vitality_rules}
          onChange={(vitality_rules) => setEvents({ vitality_rules })}
        />
        <ToggleRow
          title="遇到不认识的事件时停下来"
          description="关掉时选第一个选项，继续跑"
          checked={events.pause_on_unknown}
          onChange={(pause_on_unknown) => setEvents({ pause_on_unknown })}
        />
        <EventAnswers answers={events.overrides} onChange={(overrides) => setEvents({ overrides })} />
      </Card>

      <CollapsibleSection icon={Dices} title="更多设置" subtitle="超过目标以后和技能点">
        <SettingRow
          title="属性超过目标以后"
          description="少练时会先补别的属性"
          control={
            <ChoicePills
              label="属性超过目标以后"
              value={nearest(OVERFLOW, training.overflow_discount_pct)}
              options={OVERFLOW}
              onChange={(overflow_discount_pct) => setTraining({ overflow_discount_pct })}
            />
          }
        />
        <SettingRow
          title="技能点"
          description="看重时更愿意拿技能点，不保证真能多拿"
          control={
            <ChoicePills
              label="技能点"
              value={nearest(SKILL_POINTS, training.skill_pt_scale_pct ?? SKILL_PT_SCALE_DEFAULT)}
              options={SKILL_POINTS}
              onChange={(skill_pt_scale_pct) => setTraining({ skill_pt_scale_pct })}
            />
          }
        />
      </CollapsibleSection>
    </>
  );
}
