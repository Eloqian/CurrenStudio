import { careerShown, pictureLost, trainedByGame } from "../../lib/runSummary";
import { useStudioStore } from "../../store/useStudioStore";
import { PlanStrip } from "../cultivation/PlanStrip";
import { PaddockArt } from "../icons/StudioIcons";
import { LiveScreen } from "../ui/LiveScreen";
import { Card } from "../ui/Primitives";
import { ActivityCard } from "./ActivityCard";
import { AdviceCard } from "./AdviceCard";
import { CareerReportCard } from "./CareerReportCard";
import { CareerCard } from "./CareerCard";
import { FactorChoiceCard } from "./FactorChoiceCard";
import { FollowPanel } from "./FollowPanel";
import { StatusCard } from "./StatusCard";

function ScreenCard() {
  const capture = useStudioStore((s) => s.snapshot.capture);
  return (
    <Card className="p-4 flex flex-col gap-3">
      <div className="cs-phone relative w-full max-w-[280px] mx-auto">
        <LiveScreen
          className="w-full h-full object-cover"
          fallback={
            <>
              <PaddockArt />
              <div className="absolute inset-x-5 top-[29%] flex flex-col items-center gap-2 text-center">
                <img src="/curren-icon.png" alt="" className="w-[74px] h-[74px] object-contain" draggable={false} />
                <p className="text-[12.5px] font-semibold leading-relaxed" style={{ color: "var(--cs-ink-muted)" }}>
                  {!capture.connected ? "连上模拟器后，这里会显示游戏画面" : pictureLost(capture) ? "看不到模拟器画面" : "正在等游戏画面"}
                </p>
              </div>
            </>
          }
        />
      </div>
    </Card>
  );
}

/** What is going on comes first, then the plan or the career it belongs to. */
export function HomeTab() {
  const follow = useStudioStore((s) => s.snapshot.follow);
  const scoring = useStudioStore((s) => s.snapshot.career.scoring);
  const career = useStudioStore((s) => careerShown(s.snapshot));
  const byGame = useStudioStore((s) => trainedByGame(s.snapshot));
  const idle = useStudioStore((s) => !s.snapshot.follow && ["idle", "complete"].includes(s.snapshot.run_status.state));
  return (
    <div className="grid grid-cols-1 lg:grid-cols-[minmax(0,1fr)_310px] gap-4 items-start">
      <div className="flex flex-col gap-4 min-w-0">
        <StatusCard />
        {follow && <FollowPanel follow={follow} />}
        {career && !byGame && !follow && <AdviceCard />}
        {career && !byGame && <CareerCard compact={follow !== null} />}
        {idle && <PlanStrip />}
        {career && scoring && <FactorChoiceCard />}
        {(career || idle) && <CareerReportCard />}
      </div>
      <div className="flex flex-col-reverse lg:flex-col gap-4 min-w-0">
        <ScreenCard />
        <ActivityCard />
      </div>
    </div>
  );
}
