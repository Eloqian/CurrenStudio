import { CalendarDays, Sparkles, Star, Target, UsersRound } from "lucide-react";
import { useStudioStore, type CultivationSection } from "../../store/useStudioStore";
import { SegmentedTabs } from "../ui/Primitives";
import { FactorsSection } from "./FactorsSection";
import { ProfileQuickBar } from "./ProfileQuickBar";
import { RacesSection } from "./RacesSection";
import { SkillsSection } from "./SkillsSection";
import { TargetsSection } from "./TargetsSection";
import { TeamSection } from "./TeamSection";

const VIEWS: Record<CultivationSection, () => React.JSX.Element> = {
  team: TeamSection,
  targets: TargetsSection,
  races: RacesSection,
  skills: SkillsSection,
  factors: FactorsSection,
};

export function CultivationTab() {
  const section = useStudioStore((s) => s.cultivationSection);
  const openTab = useStudioStore((s) => s.openTab);
  const races = useStudioStore((s) => Object.keys(s.config.races.target_races_by_turn).length);
  const View = VIEWS[section];
  return (
    <>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <SegmentedTabs
          value={section}
          onChange={(next) => openTab("cultivation", next)}
          items={[
            { id: "team", label: "角色与协助卡", icon: UsersRound },
            { id: "targets", label: "训练和事件", icon: Target },
            { id: "races", label: "赛程", icon: CalendarDays, count: races },
            { id: "skills", label: "技能", icon: Sparkles },
            { id: "factors", label: "因子", icon: Star },
          ]}
        />
        <div className="flex flex-wrap items-center gap-3">
          <ProfileQuickBar />
          <p className="text-[12px]" style={{ color: "var(--cs-ink-soft)" }}>
            改动会自动保存
          </p>
        </div>
      </div>
      <View />
    </>
  );
}
