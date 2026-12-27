import { Moon, Sun } from "lucide-react";
import { MOOD_LABELS } from "../../lib/labels";
import { careerShown } from "../../lib/runSummary";
import { turnLabel } from "../../lib/turnCalendar";
import { useStudioStore } from "../../store/useStudioStore";
import type { StudioTab } from "../../types/studio";
import { RunControls } from "./RunControls";

const TITLES: Record<StudioTab, string> = {
  home: "主页",
  cultivation: "养成",
  daily: "日常",
  settings: "设置",
};

export function TopBar() {
  const activeTab = useStudioStore((s) => s.activeTab);
  const theme = useStudioStore((s) => s.theme);
  const setTheme = useStudioStore((s) => s.setTheme);
  const game = useStudioStore((s) => s.snapshot.game);
  const seen = game?.validity;
  // The home page shows the same numbers below.
  const career = useStudioStore((s) => careerShown(s.snapshot)) && activeTab !== "home";
  const light = theme === "cream-cherry";

  return (
    <header className="cs-topbar h-[56px] shrink-0 pl-6 pr-[var(--cs-window-controls-space,24px)] flex items-center justify-between gap-3">
      <h1 className="text-[16px] font-extrabold tracking-tight" style={{ color: "var(--cs-ink)" }}>
        {TITLES[activeTab]}
      </h1>
      <div className="flex items-center gap-3">
        {career && seen?.turn && game && (
          <span className="cs-inset flex items-center gap-3 rounded-full px-3.5 py-1.5 text-[12px] font-semibold" style={{ color: "var(--cs-ink-muted)" }}>
            <strong style={{ color: "var(--cs-ink)" }}>{turnLabel(game.turn)}</strong>
            {seen.vital && <span>体力 {game.vital}</span>}
            {seen.mood && MOOD_LABELS[game.mood] && <span>干劲 {MOOD_LABELS[game.mood]}</span>}
          </span>
        )}
        {activeTab !== "home" && <RunControls compact />}
        <button
          type="button"
          onClick={() => setTheme(light ? "velvet-coral" : "cream-cherry")}
          className="cs-btn cs-btn-ghost p-2"
          aria-label={light ? "换成深色" : "换成浅色"}
          title={light ? "换成深色" : "换成浅色"}
        >
          {light ? <Moon className="w-4 h-4" /> : <Sun className="w-4 h-4" />}
        </button>
      </div>
    </header>
  );
}
