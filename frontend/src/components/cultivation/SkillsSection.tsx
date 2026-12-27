import { CalendarClock, CircleSlash, Flag, SlidersHorizontal } from "lucide-react";
import type { ReactNode } from "react";
import { DEFAULT_SKILL_TYPES } from "../../lib/defaults";
import { GUIDE_SKILLS } from "../../lib/guidePreset";
import { APTITUDE_LABELS, STYLE_LABELS } from "../../lib/labels";
import { useSetting } from "../../lib/useSetting";
import type { SkillTypes } from "../../types/studio";
import { ChipGroup } from "../ui/ChipGroup";
import { Card, ChoicePills, CollapsibleSection, Notice, SectionTitle, ToggleRow } from "../ui/Primitives";
import { GuideCard } from "./GuideCard";
import { LeftoverColors } from "./LeftoverColors";
import { SkillList } from "./SkillList";
import { SkillWhen } from "./SkillWhen";
import { TrainedByGame } from "./TrainerCard";

const STYLES = (["end", "late", "pace", "front", "runaway"] as const).map((value) => ({ value, label: STYLE_LABELS[value] }));
const DISTANCES = (["sprint", "mile", "medium", "long"] as const).map((value) => ({ value, label: APTITUDE_LABELS[value] }));

const SURFACES = (["turf", "dirt"] as const).map((value) => ({ value, label: APTITUDE_LABELS[value] }));

const LEFTOVER = [
  { value: "by_type", label: "按颜色买" },
  { value: "best_value", label: "软件自己挑" },
] as const;

function BackButton({ onClick, children }: { onClick: () => void; children: string }) {
  return (
    <button type="button" onClick={onClick} className="cs-btn cs-btn-secondary py-1.5">
      {children}
    </button>
  );
}

/** What a row is about on the left, its setting on the right. */
function Line({ title, off = false, children }: { title: string; off?: boolean; children: ReactNode }) {
  return (
    <fieldset disabled={off} style={off ? { opacity: 0.5 } : undefined} className="cs-row flex-col items-stretch gap-2 md:flex-row md:items-start md:gap-4">
      <b className="w-[84px] shrink-0 pt-1 text-[12.5px]" style={{ color: "var(--cs-ink)" }}>{title}</b>
      <div className="min-w-0 flex-1">{children}</div>
    </fieldset>
  );
}

export function SkillsSection() {
  const [skills, setSkills] = useSetting("skill_prefs");
  const types = skills.skill_types ?? DEFAULT_SKILL_TYPES;
  const setTypes = (change: Partial<SkillTypes>) => setSkills({ skill_types: { ...types, ...change } });
  const auto = skills.buy_rule === "best_value";
  const leftover = skills.leftover_rule ?? "by_type";
  const [prep, setPrep] = useSetting("prep");
  const wished = Object.keys(skills.skill_priorities).length + skills.must_buy_skill_ids.length + skills.banned_skill_ids.length;

  return (
    <>
      <GuideCard
        title="按攻略一键设好技能"
        replaces="技能单子、不买的技能、颜色顺序、跑法和距离"
        untouched={wished === 0}
        onApply={() => setSkills(GUIDE_SKILLS)}
      />
      {prep.stop_before_skills && (
        <Notice action={<BackButton onClick={() => setPrep({ stop_before_skills: false })}>改回自动买</BackButton>}>
          到买技能的时候会停下来等你自己买，下面的设置都不起作用。
        </Notice>
      )}
      {auto && !prep.stop_before_skills && (
        <Notice action={<BackButton onClick={() => setSkills({ buy_rule: "configured_only" })}>改回按单子买</BackButton>}>
          现在由软件自己挑技能，下面除了“不买”、“优先适合”和买的时间，都不起作用。
        </Notice>
      )}

      <Card className="p-5 flex flex-col gap-1">
        <SectionTitle icon={CalendarClock} title="养成途中" subtitle="只买单子里的，从高到低买" />
        <TrainedByGame>途中不会买技能。</TrainedByGame>
        <Line title="什么时候买">
          <SkillWhen prefs={skills} onChange={setSkills} />
        </Line>
        <Line title="买哪些" off={auto}>
          <SkillList offer={["must", "high", "mid", "low"]} prefs={skills} onChange={setSkills} empty="还没选，养成途中不买技能" />
        </Line>
      </Card>

      <Card className="p-5 flex flex-col gap-1">
        <SectionTitle icon={Flag} tone="gold" title="养成结束后" subtitle="把点数用完：途中没买到的先补上，再买这里的" />
        <Line title="再买这些" off={auto}>
          <SkillList offer={["end"]} prefs={skills} onChange={setSkills} empty="没有单独选。途中不想买、结束后才买的放这里" />
        </Line>
        <Line title="还有剩" off={auto}>
          <ChoicePills label="剩下的点数怎么买" value={leftover} options={LEFTOVER} onChange={(leftover_rule) => setSkills({ leftover_rule })} />
          <p className="py-2 text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>
            {leftover === "by_type"
              ? "按颜色从 1 开始买，拖动换顺序。点颜色可以只买其中一部分"
              : "上面的都买完后，剩下的点数按因子分数和价格挑最划算的，不看颜色、跑法和距离。“不买”的照样不买"}
          </p>
          {leftover === "by_type" && <LeftoverColors types={types} onChange={setTypes} />}
        </Line>
        <Line title="优先适合">
          <div className="flex flex-col items-start gap-2">
            <ChoicePills label="场地" value={skills.surface} options={SURFACES} onChange={(surface) => setSkills({ surface })} />
            <ChipGroup label="跑法" options={STYLES} value={types.styles} onChange={(styles) => setTypes({ styles })} />
            <ChipGroup label="距离" options={DISTANCES} value={types.distances} onChange={(distances) => setTypes({ distances })} />
          </div>
          <p className="py-2 text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>
            一个金技能有两种进化时，也选适合这些的。跑法或距离都不选，就是哪种都行
          </p>
        </Line>
      </Card>

      <Card className="p-5 flex flex-col gap-1">
        <SectionTitle icon={CircleSlash} title="不买" subtitle="途中和结束后都不买" />
        <Line title="不买这些">
          <SkillList offer={["ban"]} prefs={skills} onChange={setSkills} empty="没有禁用的技能" />
        </Line>
      </Card>

      <CollapsibleSection icon={SlidersHorizontal} title="更多设置" subtitle="双圈、打折、进化，或者交给软件和自己买">
        <div className="flex flex-col gap-1">
          <ToggleRow
            title="不买双圈（◎）技能"
            checked={skills.avoid_double_circle}
            onChange={(avoid_double_circle) => setSkills({ avoid_double_circle })}
          />
          <ToggleRow
            title="途中只买打折打满的技能"
            description="养成结束后不管打折，照样把点数用完"
            checked={skills.max_discount_only}
            onChange={(max_discount_only) => setSkills({ max_discount_only })}
          />
          <ToggleRow
            title="不进化技能"
            checked={skills.skip_skill_evolution}
            onChange={(skip_skill_evolution) => setSkills({ skip_skill_evolution })}
          />
          <ToggleRow
            title="全程让软件自己挑"
            description="途中和结束后都不按单子买。只想让它花剩下的点数，不用开这个，在上面“还有剩”里选"
            checked={auto}
            onChange={(on) => setSkills({ buy_rule: on ? "best_value" : "configured_only" })}
          />
          <ToggleRow
            title="技能由我自己买"
            description="途中到了买技能的日子、进化技能时和养成结束后，都会停下来等你，弄好后点继续"
            checked={prep.stop_before_skills}
            onChange={(stop_before_skills) => setPrep({ stop_before_skills })}
          />
        </div>
      </CollapsibleSection>
    </>
  );
}
