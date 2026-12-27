import { describePause } from "../../lib/messages";
import { unspentNote, waitNote } from "../../lib/runSummary";
import { useStudioStore } from "../../store/useStudioStore";
import { Notice } from "../ui/Primitives";
import { MissingItems } from "./MissingItems";

/** Why nothing seems to happen, and what to do about it. */
export function RunNotes() {
  const snapshot = useStudioStore((s) => s.snapshot);
  const { run_status: run } = snapshot;
  const notes = [waitNote(snapshot), unspentNote(snapshot)].filter((note) => note !== null);
  return (
    <>
      {notes.map((note) => (
        <p key={note} className="text-[12.5px]" style={{ color: "var(--cs-ink-muted)" }}>
          {note}
        </p>
      ))}
      {run.state === "paused" && (
        <Notice>
          {run.reason_code === "user_paused"
            ? "你点了暂停。可以自己操作，弄好后点“继续”。"
            : describePause(run.reason_code, run.detail)}
          {run.detail && run.reason_code !== "user_paused" && (
            <details className="mt-1 text-[11.5px]">
              <summary className="cursor-pointer">查看详情</summary>
              <code className="break-words">{run.detail}</code>
            </details>
          )}
        </Notice>
      )}
      {run.state === "paused" && run.missing.length > 0 && (
        <MissingItems missing={run.missing} trainingNote="没打勾的训练没读到：" />
      )}
    </>
  );
}
