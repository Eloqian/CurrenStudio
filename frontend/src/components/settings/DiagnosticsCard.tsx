import { useEffect } from "react";
import { CheckCircle2, CircleAlert, Copy, Download, Stethoscope } from "lucide-react";
import { checkComponents } from "../../lib/components";
import { formatClock } from "../../lib/formatters";
import { describeError } from "../../lib/messages";
import { saveJsonFile } from "../../lib/saveFile";
import { fetchDiagnosticsExport } from "../../lib/transport";
import { useStudioStore } from "../../store/useStudioStore";
import { CollapsibleSection } from "../ui/Primitives";

/** Everything someone needs to report a problem. */
export function DiagnosticsCard() {
  return (
    <CollapsibleSection icon={Stethoscope} tone="neutral" title="诊断信息" subtitle="缺什么文件，还有反馈问题时要附上的记录">
      <Diagnostics />
    </CollapsibleSection>
  );
}

function Diagnostics() {
  const bootstrap = useStudioStore((s) => s.bootstrap);
  const logs = useStudioStore((s) => s.logs);
  const refreshLogs = useStudioStore((s) => s.refreshLogs);
  const showToast = useStudioStore((s) => s.showToast);
  const checks = bootstrap ? checkComponents(bootstrap.preflight) : [];
  useEffect(() => void refreshLogs(), [refreshLogs]);

  /** `use` answers false when the player changed their mind. */
  const exportRecord = async (use: (record: unknown) => Promise<boolean | void>, done: string) => {
    if (!bootstrap) return;
    try {
      if ((await use(await fetchDiagnosticsExport(bootstrap))) !== false) showToast("ok", done);
    } catch (err) {
      const error = describeError("导出诊断信息", err);
      showToast("error", error.text, error.detail);
    }
  };

  return (
    <div className="flex flex-col gap-4">
      {checks.length > 0 && (
        <ul className="flex flex-col gap-1.5 text-[12.5px]">
          {checks.map((item) => {
            const Icon = item.ok ? CheckCircle2 : CircleAlert;
            return (
              <li key={item.name} className="flex items-start gap-2">
                <Icon className="w-4 h-4 shrink-0 mt-0.5" style={{ color: item.ok ? "var(--cs-mint)" : "var(--cs-gold)" }} />
                {item.ok ? item.name : `缺少${item.name}。${item.effect}${item.fix}`}
              </li>
            );
          })}
        </ul>
      )}
      <div className="flex flex-wrap gap-2">
        <button type="button" disabled={!bootstrap} onClick={() => void exportRecord((record) => saveJsonFile("curren-studio-诊断.json", record), "已存成文件")} className="cs-btn cs-btn-secondary">
          <Download className="w-3.5 h-3.5" />
          存成文件发给别人
        </button>
        <button
          type="button"
          disabled={!bootstrap}
          onClick={() => void exportRecord((record) => navigator.clipboard.writeText(JSON.stringify(record, null, 2)), "已复制")}
          className="cs-btn cs-btn-secondary"
        >
          <Copy className="w-3.5 h-3.5" />
          复制
        </button>
      </div>
      <p className="text-[11.5px]" style={{ color: "var(--cs-ink-muted)" }}>
        只存在你的电脑上，不会自动上传。发给别人之前可以先打开看看。
      </p>
      {logs.length > 0 && (
        <details className="text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>
          <summary className="cursor-pointer">查看记录（给帮你查问题的人看）</summary>
          <ol className="cs-inset mt-2 p-3 max-h-[260px] overflow-y-auto flex flex-col gap-1 text-[11.5px]">
            {logs.map((event, i) => (
              <li key={`${event.ts_ms}-${i}`} className="flex gap-2.5">
                <time className="shrink-0 tabular-nums" style={{ color: "var(--cs-ink-soft)" }}>
                  {formatClock(event.ts_ms)}
                </time>
                <code className="break-words min-w-0">
                  {[event.scene, event.action_summary, event.note].filter(Boolean).join(" · ")}
                </code>
              </li>
            ))}
          </ol>
        </details>
      )}
    </div>
  );
}
