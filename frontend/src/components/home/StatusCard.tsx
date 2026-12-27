import { CalendarCheck2, Compass, PanelRightClose, Play } from "lucide-react";
import { pickedDailies } from "../../lib/labels";
import { checkBeforeStart, currentTask } from "../../lib/runSummary";
import { useStudioStore } from "../../store/useStudioStore";
import { RunControls } from "../layout/RunControls";
import { Card, Notice } from "../ui/Primitives";
import { RunNotes } from "./RunNotes";
import { SearchDepth } from "./SearchDepth";

/** Start buttons while idle; the current task and why it stopped otherwise. */
export function StatusCard() {
  const snapshot = useStudioStore((s) => s.snapshot);
  const config = useStudioStore((s) => s.config);
  const startCareer = useStudioStore((s) => s.startCareer);
  const startDaily = useStudioStore((s) => s.startDaily);
  const setFollow = useStudioStore((s) => s.setFollow);
  const setCompactHud = useStudioStore((s) => s.setCompactHud);
  const openTab = useStudioStore((s) => s.openTab);
  const preflight = useStudioStore((s) => s.bootstrap?.preflight);
  const { run_status: run } = snapshot;
  // The game decides by itself in its own automatic career.
  const ownAi = !config.parity.official_auto;

  if (run.state === "running" || run.state === "paused") {
    return (
      <Card hero className="p-5 flex flex-col gap-3">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h2 className="text-[20px] font-extrabold" style={{ color: "var(--cs-ink)" }}>
            {run.state === "running" ? "正在做" : "已暂停"}：{currentTask(snapshot)}
          </h2>
          <RunControls />
        </div>
        <RunNotes />
        {ownAi && <SearchDepth />}
      </Card>
    );
  }

  if (snapshot.follow) {
    return (
      <Card hero className="p-5 flex flex-col gap-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="text-[20px] font-extrabold" style={{ color: "var(--cs-ink)" }}>
              你来玩，我给建议
            </h2>
            <p className="text-[12.5px] mt-1" style={{ color: "var(--cs-ink-muted)" }}>
              在模拟器里照常操作就行。切到小窗可以放在模拟器旁边看。
            </p>
          </div>
          <div className="flex gap-2">
            <button type="button" onClick={() => setCompactHud(true)} className="cs-btn cs-btn-primary">
              <PanelRightClose className="w-3.5 h-3.5" />
              切到小窗
            </button>
            <button type="button" onClick={() => void setFollow(false)} className="cs-btn cs-btn-secondary">
              结束跟随
            </button>
          </div>
        </div>
        <SearchDepth />
      </Card>
    );
  }

  const checks = checkBeforeStart(config, snapshot, preflight);
  const daily = pickedDailies(config.daily).length > 0;
  const blocked = checks.some((check) => check.blocking);
  const nothingRuns = checks.some((check) => check.blocking && !check.careerOnly);
  return (
    <Card hero className="p-5 flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-[20px] font-extrabold" style={{ color: "var(--cs-ink)" }}>
            {run.state === "complete" ? "都做完了" : blocked ? "还差几步就能开始" : "可以开始了"}
          </h2>
          <p className="text-[12.5px] mt-1" style={{ color: "var(--cs-ink-muted)" }}>
            运行时请不要动模拟器，想自己操作就先暂停。
          </p>
        </div>
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            disabled={daily && nothingRuns}
            onClick={() => (daily ? void startDaily("start") : openTab("daily"))}
            className="cs-btn cs-btn-secondary px-5 py-2.5 text-[13.5px]"
          >
            <CalendarCheck2 className="w-4 h-4" />
            {daily ? "做日常" : "选日常项目"}
          </button>
          <button
            type="button"
            disabled={nothingRuns}
            onClick={() => void setFollow(true)}
            className="cs-btn cs-btn-secondary px-5 py-2.5 text-[13.5px]"
            title="你自己养成，软件看着画面给建议，不会替你点"
          >
            <Compass className="w-4 h-4" />
            跟随建议
          </button>
          <button
            type="button"
            disabled={blocked}
            onClick={() => void startCareer()}
            className="cs-btn cs-btn-primary px-5 py-2.5 text-[13.5px]"
          >
            <Play className="w-4 h-4 fill-current" />
            开始养成
          </button>
        </div>
      </div>
      <SearchDepth />
      {checks.map((check) => (
        <Notice
          key={check.text}
          tone={check.blocking ? "danger" : "gold"}
          action={
            check.open && (
              <button type="button" onClick={() => openTab(check.open!.tab, check.open!.section)} className="cs-btn cs-btn-secondary py-1.5">
                去处理
              </button>
            )
          }
        >
          {check.text}
        </Notice>
      ))}
    </Card>
  );
}
