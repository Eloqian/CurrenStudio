import { Bell, ExternalLink, Info, TriangleAlert, X } from "lucide-react";
import { openAllowedUrl } from "../../lib/transport";
import { useStudioStore } from "../../store/useStudioStore";

export function NoticeBanner() {
  const notices = useStudioStore((s) => s.notices);
  const dismissed = useStudioStore((s) => s.dismissedNoticeIds);
  const dismissNotice = useStudioStore((s) => s.dismissNotice);
  const showToast = useStudioStore((s) => s.showToast);

  const visible = notices.filter((item) => !dismissed.includes(item.id));
  if (visible.length === 0) return null;

  return (
    <div className="flex flex-col gap-2" role="status" aria-label="公告">
      {visible.map((notice) => {
        const warn = notice.tone === "warn";
        const Icon = warn ? TriangleAlert : notice.published_at ? Bell : Info;
        return (
          <div
            key={notice.id}
            className="cs-card px-4 py-3 flex items-start gap-3 text-[12.5px]"
            style={{
              borderColor: warn ? "var(--cs-gold-border, var(--cs-gold))" : "var(--cs-primary-border)",
              backgroundColor: warn ? "var(--cs-gold-soft)" : "var(--cs-surface)",
            }}
          >
            <Icon
              className="w-4 h-4 shrink-0 mt-0.5"
              style={{ color: warn ? "var(--cs-gold-text)" : "var(--cs-primary)" }}
            />
            <div className="min-w-0 flex-1 flex flex-col gap-1">
              <div className="flex flex-wrap items-center gap-2">
                <strong className="font-bold" style={{ color: "var(--cs-ink)" }}>
                  {notice.title}
                </strong>
                {notice.published_at && (
                  <span className="text-[11px]" style={{ color: "var(--cs-ink-soft)" }}>
                    {notice.published_at}
                  </span>
                )}
              </div>
              {notice.body && (
                <p className="leading-relaxed whitespace-pre-line" style={{ color: "var(--cs-ink-muted)" }}>
                  {notice.body}
                </p>
              )}
              {notice.url && (
                <button
                  type="button"
                  onClick={() =>
                    void openAllowedUrl(notice.url!).catch(() =>
                      showToast("warn", "没能打开浏览器，请到仓库发行页查看。"),
                    )
                  }
                  className="self-start inline-flex items-center gap-1 text-[12px] font-semibold cursor-pointer hover:underline"
                  style={{ color: warn ? "var(--cs-gold-text)" : "var(--cs-primary)" }}
                >
                  查看详情
                  <ExternalLink className="w-3 h-3" />
                </button>
              )}
            </div>
            <button
              type="button"
              aria-label={`关闭公告：${notice.title}`}
              onClick={() => dismissNotice(notice.id)}
              className="cs-btn cs-btn-ghost p-1 shrink-0"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        );
      })}
    </div>
  );
}
