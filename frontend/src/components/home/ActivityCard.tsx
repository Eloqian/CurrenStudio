import { History } from "lucide-react";
import type { ActivityTone } from "../../lib/activity";
import { formatClock } from "../../lib/formatters";
import { useStudioStore } from "../../store/useStudioStore";
import { Card, SectionTitle } from "../ui/Primitives";

const DOTS: Record<ActivityTone, string> = {
  ok: "var(--cs-mint)",
  info: "var(--cs-ink-soft)",
  warn: "var(--cs-gold)",
};

export function ActivityCard() {
  const activity = useStudioStore((s) => s.activity);
  return (
    <Card className="p-5 flex flex-col gap-3">
      <SectionTitle icon={History} tone="sky" title="最近做了什么" />
      {activity.length === 0 ? (
        <p className="text-[12.5px]" style={{ color: "var(--cs-ink-muted)" }}>
          开始后，每一步都会记在这里。
        </p>
      ) : (
        <ol className="flex flex-col gap-2 max-h-[340px] overflow-y-auto">
          {activity.map((entry) => (
            <li key={entry.id} className="flex items-baseline gap-2.5 text-[12.5px]">
              <span
                className="w-1.5 h-1.5 rounded-full shrink-0 -translate-y-0.5"
                style={{ backgroundColor: DOTS[entry.tone] }}
              />
              <span className="min-w-0 flex-1" style={{ color: "var(--cs-ink)" }}>
                {entry.text}
              </span>
              <time className="shrink-0 text-[11.5px] tabular-nums" style={{ color: "var(--cs-ink-soft)" }}>
                {formatClock(entry.at)}
              </time>
            </li>
          ))}
        </ol>
      )}
    </Card>
  );
}
