import { Maximize2 } from "lucide-react";
import { STATS } from "../../lib/labels";
import { actionTitle, historyNote } from "../../lib/followAdvice";
import { careerShown, currentTask, trainedByGame } from "../../lib/runSummary";
import { turnLabel } from "../../lib/turnCalendar";
import { useStudioStore } from "../../store/useStudioStore";
import { FollowPanel } from "../home/FollowPanel";
import { LuckRibbon } from "../home/LuckRibbon";
import { RunNotes } from "../home/RunNotes";
import { ConnectionBanner } from "./ConnectionStates";
import { PendingActionBanner } from "./PendingActionBanner";
import { RunControls } from "./RunControls";

const IDLE_TEXT = { idle: "没有在运行", complete: "都做完了" } as const;

/** Narrow view kept beside the emulator while the script works. */
export function CompactHudView() {
  const snapshot = useStudioStore((s) => s.snapshot);
  const latest = useStudioStore((s) => s.activity[0]);
  const setCompactHud = useStudioStore((s) => s.setCompactHud);
  const setFollow = useStudioStore((s) => s.setFollow);
  const { game, run_status: run, latest_ai_advice: advice, follow } = snapshot;
  const note = historyNote(snapshot.vision_parity?.solver_tier);
  const career = careerShown(snapshot) && !trainedByGame(snapshot);

  return (
    <main className="min-h-screen p-3 flex flex-col gap-3 text-[12.5px]" style={{ color: "var(--cs-ink)" }}>
      <header className="min-h-[32px] pr-[var(--cs-window-controls-space,0px)] flex items-center justify-between gap-2">
        <strong className="text-[14px]">
          {run.state === "running" || run.state === "paused"
            ? `${run.state === "paused" ? "已暂停：" : ""}${currentTask(snapshot)}`
            : follow
              ? "你来玩，我给建议"
              : IDLE_TEXT[run.state]}
        </strong>
        {follow && (
          <button type="button" onClick={() => void setFollow(false)} className="cs-btn cs-btn-secondary ml-auto py-1 px-2 text-[12px]">
            结束跟随
          </button>
        )}
        <button
          type="button"
          onClick={() => setCompactHud(false)}
          className="cs-btn cs-btn-ghost p-2"
          aria-label="恢复大窗"
          title="恢复大窗"
        >
          <Maximize2 className="w-4 h-4" />
        </button>
      </header>
      <ConnectionBanner />
      <PendingActionBanner />
      <RunControls compact />
      {!follow && <RunNotes />}
      {!follow && (run.state === "idle" || run.state === "complete") && (
        <button type="button" onClick={() => void setFollow(true)} className="cs-btn cs-btn-primary py-1.5 text-[12px]">
          跟随建议
        </button>
      )}
      {follow && <FollowPanel follow={follow} />}
      {career && <LuckRibbon compact points={snapshot.career.luck} />}
      {game && career && (
        <section className="cs-card p-3 flex flex-col gap-2">
          {!follow && (
            <div className="flex justify-between">
              <span>{game.validity?.turn ? turnLabel(game.turn) : "还没看到日期"}</span>
              <span>体力 {game.validity?.vital ? game.vital : "—"}</span>
            </div>
          )}
          <div className="grid grid-cols-5 text-center">
            {STATS.map((stat, i) => (
              <div key={stat.key}>
                <div className="text-[11px]" style={{ color: "var(--cs-ink-muted)" }}>
                  {stat.label}
                </div>
                <div className="cs-score-num font-bold">
                  {game.validity?.five_status[i] ? game.five_status[i] : "—"}
                </div>
              </div>
            ))}
          </div>
        </section>
      )}
      {advice && !follow && career && (
        <section className="cs-card p-3">
          <div className="text-[11.5px]" style={{ color: "var(--cs-ink-muted)" }}>
            这回合的选择
          </div>
          <div className="text-[15px] font-bold mt-0.5">{actionTitle(advice.action)}</div>
          {note && <p className="text-[12px] mt-1" style={{ color: "var(--cs-ink-muted)" }}>{note}</p>}
        </section>
      )}
      {latest && run.state !== "paused" && !follow && <p style={{ color: "var(--cs-ink-muted)" }}>{latest.text}</p>}
    </main>
  );
}
