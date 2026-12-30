import {
  CalendarCheck2,
  Crown,
  Flag,
  Footprints,
  Gift,
  Play,
  RotateCcw,
  Swords,
  Ticket,
  type LucideIcon,
} from "lucide-react";
import { formatClock } from "../../lib/formatters";
import { DAILY_TASKS, pickedDailies } from "../../lib/labels";
import { describeDaily } from "../../lib/messages";
import { checkBeforeStart } from "../../lib/runSummary";
import { useSetting } from "../../lib/useSetting";
import { useStudioStore } from "../../store/useStudioStore";
import type { DailySwitch, DailyTaskStatus } from "../../types/studio";
import { Badge, Card, IconTile, Notice, SectionTitle, Toggle, type BadgeTone } from "../ui/Primitives";
import { TASK_OPTIONS } from "./TaskOptions";

const TASK_LOOKS: Partial<Record<DailySwitch, { icon: LucideIcon; tone: BadgeTone }>> = {
  claim_presents: { icon: Gift, tone: "coral" },
  free_gacha: { icon: Ticket, tone: "gold" },
  team_trials: { icon: Swords, tone: "sky" },
  daily_races: { icon: Flag, tone: "mint" },
  legend_race: { icon: Crown, tone: "gold" },
  club_shoes: { icon: Footprints, tone: "coral" },
};

const FINISHED = ["completed", "skipped_no_tickets", "skipped_no_work", "skipped_closed"];

function describeStatus(status: DailyTaskStatus, session: "running" | "paused" | "stopped"): { tone: BadgeTone; text: string; why?: string } {
  switch (status.status) {
    case "pending":
      return { tone: "neutral", text: "还没做" };
    case "active":
      if (session === "paused") return { tone: "gold", text: "已暂停" };
      return session === "running" ? { tone: "coral", text: "正在做" } : { tone: "neutral", text: "已停止" };
    case "completed":
      return { tone: "mint", text: "已完成" };
    case "skipped_no_tickets":
      return { tone: "neutral", text: "次数已用完" };
    case "skipped_no_work":
      return { tone: "neutral", text: "没有要做的" };
    case "skipped_closed":
      return { tone: "neutral", text: "暂时没开放", why: describeDaily(status) };
    case "deferred":
      return {
        tone: "gold",
        text: session === "stopped" ? "这次没做" : `${formatClock(status.due_ms)} 再试`,
        why: describeDaily(status),
      };
    case "paused":
      return { tone: "gold", text: "停下来了", why: describeDaily(status) };
    case "unavailable":
      return { tone: "gold", text: "这次没做", why: describeDaily(status) };
  }
}

export function DailyTab() {
  const [daily, setDaily] = useSetting("daily");
  const config = useStudioStore((s) => s.config);
  const snapshot = useStudioStore((s) => s.snapshot);
  const startDaily = useStudioStore((s) => s.startDaily);
  const resetDaily = useStudioStore((s) => s.resetDaily);
  const requestConfirm = useStudioStore((s) => s.requestConfirm);
  const preflight = useStudioStore((s) => s.bootstrap?.preflight);

  const progress = new Map(snapshot.daily_progress.map((task) => [task.kind, task.status]));
  const { state } = snapshot.run_status;
  const busy = state === "running" || state === "paused";
  const session = snapshot.daily_active && busy ? state : "stopped";
  const picked = pickedDailies(daily);
  const finished = picked.filter(({ kind }) => FINISHED.includes(progress.get(kind)?.status ?? "")).length;
  const checks = checkBeforeStart(config, snapshot, preflight).filter((check) => check.blocking);
  const blocker = checks.find((check) => !check.careerOnly);
  const careerBlocker = checks[0];
  const canStart = picked.length > 0 && !busy && !blocker;

  return (
    <>
      <Card hero className="p-5 flex flex-col gap-4">
        <SectionTitle
          icon={CalendarCheck2}
          tone="mint"
          title="每天要做的事"
          subtitle="打开的会从左到右、从上到下做，做完的今天不会重复做"
          action={
            <>
              <button
                type="button"
                disabled={busy}
                onClick={() =>
                  requestConfirm({
                    title: "重新做今天的日常？",
                    description: "会忘掉今天已经做完哪些，下次开始时从头再检查一遍。",
                    confirmLabel: "重新做",
                    onConfirm: () => void resetDaily(),
                  })
                }
                className="cs-btn cs-btn-ghost"
              >
                <RotateCcw className="w-3.5 h-3.5" />
                重新做
              </button>
              <button
                type="button"
                disabled={!canStart || careerBlocker !== undefined}
                onClick={() => void startDaily("start_then_career")}
                className="cs-btn cs-btn-secondary"
              >
                做完接着养成
              </button>
              <button
                type="button"
                disabled={!canStart}
                onClick={() => void startDaily("start")}
                className="cs-btn cs-btn-primary"
              >
                <Play className="w-3.5 h-3.5 fill-current" />
                开始
              </button>
            </>
          }
        />
        {blocker && !busy && <Notice>{blocker.text}，现在不能开始。</Notice>}
        {!blocker && careerBlocker && !busy && <Notice>{careerBlocker.text}现在只能做日常，不能接着养成。</Notice>}
        {busy && <Notice tone="sky">任务还没结束，停止后才能改这里的设置。</Notice>}
        {picked.length > 0 && (
          <div className="flex items-center gap-3 text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>
            <div className="cs-track h-2.5 flex-1" aria-hidden="true">
              <div
                className="h-full"
                style={{ width: `${(finished / picked.length) * 100}%`, background: "var(--cs-silk-bar)" }}
              />
            </div>
            今天做完 {finished} 项，共 {picked.length} 项
          </div>
        )}
        <fieldset disabled={busy} className="grid md:grid-cols-2 gap-3 items-start">
          {DAILY_TASKS.map(({ key, kind, label, hint }) => {
            const on = daily[key];
            const status = on ? progress.get(kind) : undefined;
            const shown = status && describeStatus(status, session);
            const Options = on ? TASK_OPTIONS[key] : undefined;
            const { icon, tone } = TASK_LOOKS[key]!;
            return (
              <section
                key={key}
                className="cs-inset px-3.5 py-3"
                style={on ? { backgroundColor: "var(--cs-surface)", borderColor: "var(--cs-primary-border)" } : undefined}
              >
                <div className="flex items-center gap-3">
                  <IconTile icon={icon} tone={on ? tone : "neutral"} />
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2 text-[13.5px] font-bold" style={{ color: "var(--cs-ink)" }}>
                      {label}
                      {shown && <Badge tone={shown.tone}>{shown.text}</Badge>}
                    </div>
                    <div className="text-[11.5px]" style={{ color: "var(--cs-ink-muted)" }}>
                      {shown?.why ?? hint}
                    </div>
                  </div>
                  <Toggle
                    label={label}
                    checked={on}
                    disabled={busy}
                    onChange={(next) => setDaily(key === "claim_presents" ? { claim_presents: next, claim_missions: next } : { [key]: next })}
                  />
                </div>
                {Options && (
                  <div className="mt-2.5 pt-1.5 border-t cs-divider">
                    <Options />
                  </div>
                )}
              </section>
            );
          })}
        </fieldset>
      </Card>
    </>
  );
}
