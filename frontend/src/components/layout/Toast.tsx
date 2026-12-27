import { AlertTriangle, CheckCircle2, X, XCircle } from "lucide-react";
import { useStudioStore, type ToastTone } from "../../store/useStudioStore";

const TONES: Record<ToastTone, { color: string; Icon: typeof X }> = {
  ok: { color: "var(--cs-mint)", Icon: CheckCircle2 },
  warn: { color: "var(--cs-gold)", Icon: AlertTriangle },
  error: { color: "var(--cs-danger)", Icon: XCircle },
};

export function Toast() {
  const toast = useStudioStore((s) => s.toast);
  const dismiss = useStudioStore((s) => s.dismissToast);
  if (!toast) return null;
  const { color, Icon } = TONES[toast.tone];

  return (
    <div
      key={toast.id}
      role={toast.tone === "error" ? "alert" : "status"}
      className="cs-card cs-fade-in fixed bottom-5 right-6 z-40 max-w-[440px] px-4 py-3 flex items-start gap-2.5 text-[12.5px] leading-relaxed"
      style={{ color: "var(--cs-ink)" }}
    >
      <Icon className="w-4 h-4 shrink-0 mt-0.5" style={{ color }} />
      <div className="min-w-0">
        {toast.text}
        {toast.detail && (
          <details className="text-[11px] mt-1" style={{ color: "var(--cs-ink-soft)" }}>
            <summary className="cursor-pointer">查看详情</summary>
            <code className="block mt-1 break-words">{toast.detail}</code>
          </details>
        )}
      </div>
      <button type="button" onClick={dismiss} className="cs-btn cs-btn-ghost p-1 -mr-1.5" aria-label="关闭提示">
        <X className="w-3.5 h-3.5" />
      </button>
    </div>
  );
}
