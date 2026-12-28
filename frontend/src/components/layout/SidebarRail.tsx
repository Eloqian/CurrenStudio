import { CalendarCheck2, Home, PanelRightClose, Settings2, Trophy } from "lucide-react";
import { profileName } from "../../lib/labels";
import { pictureLost } from "../../lib/runSummary";
import { useStudioStore } from "../../store/useStudioStore";
import type { StudioTab } from "../../types/studio";
import { Badge } from "../ui/Primitives";

const NAV_ITEMS: { id: StudioTab; label: string; icon: typeof Home }[] = [
  { id: "home", label: "主页", icon: Home },
  { id: "cultivation", label: "养成", icon: Trophy },
  { id: "daily", label: "日常", icon: CalendarCheck2 },
  { id: "settings", label: "设置", icon: Settings2 },
];

export function SidebarRail() {
  const activeTab = useStudioStore((s) => s.activeTab);
  const openTab = useStudioStore((s) => s.openTab);
  const setCompactHud = useStudioStore((s) => s.setCompactHud);
  const capture = useStudioStore((s) => s.snapshot.capture);
  const lost = pictureLost(capture);
  const profile = useStudioStore((s) => s.config.ops.active_profile);
  const updateLabel = useStudioStore(({ snapshot, update, skippedUpdate }) => {
    if (snapshot.update.state === "ready" && snapshot.update.version !== skippedUpdate) return "可更新";
    return update.state === "newer" && update.newer !== skippedUpdate ? "新版本" : null;
  });

  return (
    <aside className="cs-rail w-[196px] shrink-0 flex flex-col px-3 pt-4 pb-3.5 select-none">
      <div className="flex items-center gap-2.5 px-1 pb-4 mb-3 border-b cs-divider">
        <img src="/curren-icon.png" alt="" className="w-11 h-11 shrink-0 object-contain" draggable={false} />
        <span className="text-[14px] font-extrabold tracking-tight" style={{ color: "var(--cs-ink)" }}>
          Curren Studio
        </span>
      </div>

      <nav className="flex flex-col gap-1" aria-label="主导航">
        {NAV_ITEMS.map(({ id, label, icon: Icon }) => {
          const active = activeTab === id;
          return (
            <button
              key={id}
              type="button"
              aria-current={active ? "page" : undefined}
              onClick={() => openTab(id)}
              className="cs-nav relative flex items-center gap-3 rounded-xl px-3.5 py-2.5 text-[13.5px] text-left transition-colors cursor-pointer hover:bg-[var(--cs-inset-hover)]"
              style={{
                backgroundColor: active ? "var(--cs-surface)" : undefined,
                border: `1px solid ${active ? "var(--cs-primary-border)" : "transparent"}`,
                color: active ? "var(--cs-ink)" : "var(--cs-ink-muted)",
                fontWeight: active ? 700 : 600,
                boxShadow: active ? "var(--cs-shadow-sm)" : undefined,
              }}
            >
              <Icon
                className="w-[17px] h-[17px] shrink-0"
                style={{ color: active ? "var(--cs-primary)" : "var(--cs-ink-soft)" }}
              />
              {label}
              {id === "settings" && updateLabel && (
                <Badge tone="coral" className="ml-auto -mr-1.5">
                  {updateLabel}
                </Badge>
              )}
            </button>
          );
        })}
      </nav>

      <div className="mt-auto flex flex-col gap-2.5 pt-3">
        <button
          type="button"
          onClick={() => openTab("settings")}
          className="cs-card px-3 py-2.5 flex items-center gap-2.5 text-left cursor-pointer"
        >
          <span
            className="w-2 h-2 rounded-full shrink-0"
            style={{ backgroundColor: capture.connected && !lost ? "var(--cs-mint)" : "var(--cs-gold)" }}
          />
          <span className="min-w-0 text-[12px]">
            <span className="block font-bold" style={{ color: "var(--cs-ink)" }}>
              {lost ? "看不到模拟器画面" : capture.connected ? "模拟器已连接" : "模拟器未连接"}
            </span>
            <span className="block truncate text-[11px]" style={{ color: "var(--cs-ink-muted)" }}>
              方案：{profileName(profile)}
            </span>
          </span>
        </button>
        <button
          type="button"
          onClick={() => setCompactHud(true)}
          className="cs-btn cs-btn-secondary w-full"
          title="缩成小窗，放在模拟器旁边看进度"
        >
          <PanelRightClose className="w-3.5 h-3.5" style={{ color: "var(--cs-primary)" }} />
          切到小窗
        </button>
        <p className="text-[11px] leading-relaxed text-center" style={{ color: "var(--cs-ink-muted)" }}>
          免费开源软件
          <br />
          花钱买到的都是被骗了
        </p>
      </div>
    </aside>
  );
}
