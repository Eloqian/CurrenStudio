import type { DailyTaskProgress, EnginePublicSnapshot, SessionRunStatus } from "../types/studio";
import { actionTitle } from "./followAdvice";
import { DAILY_TASK_LABELS } from "./labels";
import { describeReason } from "./messages";
import { turnLabel } from "./turnCalendar";

export type ActivityTone = "ok" | "info" | "warn";

export interface ActivityEntry {
  id: number;
  at: number;
  tone: ActivityTone;
  text: string;
}

type ActivityDraft = Pick<ActivityEntry, "tone" | "text">;

let nextId = 1;

function describeRunStatus(status: SessionRunStatus): ActivityDraft {
  switch (status.state) {
    case "running":
      return { tone: "ok", text: "开始运行" };
    case "paused":
      return { tone: "warn", text: `已暂停：${describeReason(status.reason_code)}` };
    case "complete":
      return { tone: "ok", text: "全部完成" };
    case "idle":
      return { tone: "info", text: "已停止" };
  }
}

function describeDaily(task: DailyTaskProgress): ActivityDraft | null {
  const name = DAILY_TASK_LABELS[task.kind].label;
  const { status } = task;
  switch (status.status) {
    case "active":
      return { tone: "info", text: `开始做：${name}` };
    case "completed":
      return { tone: "ok", text: `${name}：已完成` };
    case "skipped_no_tickets":
      return { tone: "info", text: `${name}：次数已用完，跳过` };
    case "skipped_no_work":
      return { tone: "info", text: `${name}：没有要做的，跳过` };
    case "skipped_closed":
      return { tone: "info", text: `${name}：每周统计段位，暂时没开放，跳过` };
    case "deferred":
      return { tone: "warn", text: `${name}：稍后再试，${describeReason(status.reason_code)}` };
    case "paused":
    case "unavailable":
      return { tone: "warn", text: `${name}：没做，${describeReason(status.reason_code)}` };
    case "pending":
      return null;
  }
}

/** Entries for what actually changed between two engine snapshots, newest first. */
export function diffActivity(
  prev: EnginePublicSnapshot,
  next: EnginePublicSnapshot,
  at = Date.now(),
): ActivityEntry[] {
  const drafts: ActivityDraft[] = [];

  if (prev.capture.connected !== next.capture.connected) {
    drafts.push(
      next.capture.connected
        ? { tone: "ok", text: "已连接模拟器" }
        : { tone: "warn", text: "模拟器连接已断开" },
    );
  }

  if (JSON.stringify(prev.run_status) !== JSON.stringify(next.run_status)) {
    drafts.push(describeRunStatus(next.run_status));
  }

  if ((prev.follow === null) !== (next.follow === null)) {
    drafts.push({ tone: "info", text: next.follow ? "开始跟随建议" : "结束跟随建议" });
  }

  const advice = next.latest_ai_advice;
  const before = prev.latest_ai_advice;
  if (
    advice &&
    (before?.action.kind !== advice.action.kind ||
      // While following, the same turn is worked out again whenever more of it becomes visible.
      (next.follow ? prev.game?.turn !== next.game?.turn : before.identity.commit_seq !== advice.identity.commit_seq))
  ) {
    const turn = next.game?.turn;
    drafts.push({
      tone: "info",
      text: [turn && turnLabel(turn), `${next.follow ? "建议：" : ""}${actionTitle(advice.action)}`].filter(Boolean).join("，"),
    });
  }

  const previousDaily = new Map(prev.daily_progress.map((task) => [task.kind, task.status.status]));
  for (const task of next.daily_progress) {
    if (previousDaily.get(task.kind) === task.status.status) continue;
    const draft = describeDaily(task);
    if (draft) drafts.push(draft);
  }

  return drafts.map((draft) => ({ ...draft, id: nextId++, at })).reverse();
}
