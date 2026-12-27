import { useEffect } from "react";
import { CompactHudView } from "./components/layout/CompactHudView";
import { ConnectionBanner, ConnectionScreen } from "./components/layout/ConnectionStates";
import { NoticeBanner } from "./components/layout/NoticeBanner";
import { PendingActionBanner } from "./components/layout/PendingActionBanner";
import { SidebarRail } from "./components/layout/SidebarRail";
import { Toast } from "./components/layout/Toast";
import { TopBar } from "./components/layout/TopBar";
import { WindowControls } from "./components/layout/WindowControls";
import { CultivationTab } from "./components/cultivation/CultivationTab";
import { DailyTab } from "./components/daily/DailyTab";
import { HomeTab } from "./components/home/HomeTab";
import { FirstRunGuide } from "./components/onboarding/FirstRunGuide";
import { SettingsTab } from "./components/settings/SettingsTab";
import { ConfirmDialog } from "./components/ui/Primitives";
import { hasTauriRuntime } from "./lib/transport";
import { useStudioStore } from "./store/useStudioStore";
import type { StudioTab } from "./types/studio";

const TABS: Record<StudioTab, () => React.JSX.Element> = {
  home: HomeTab,
  cultivation: CultivationTab,
  daily: DailyTab,
  settings: SettingsTab,
};

export function App() {
  const connect = useStudioStore((s) => s.connect);
  const connection = useStudioStore((s) => s.connection);
  const activeTab = useStudioStore((s) => s.activeTab);
  const compactHud = useStudioStore((s) => s.compactHud);
  const guideOpen = useStudioStore((s) => s.guideOpen);
  const confirm = useStudioStore((s) => s.confirm);
  const closeConfirm = useStudioStore((s) => s.closeConfirm);

  useEffect(() => {
    void connect();
  }, [connect]);

  const windowControls = hasTauriRuntime() && <WindowControls compact={compactHud} />;
  if (connection === "connecting" || connection === "offline") {
    return (
      <>
        <ConnectionScreen />
        {windowControls}
      </>
    );
  }

  const ActiveTab = TABS[activeTab];
  const guide = guideOpen && !compactHud && connection !== "demo";
  return (
    <>
      <div inert={guide || confirm !== null}>
      {compactHud ? (
        <CompactHudView />
      ) : (
        <div className="h-screen flex overflow-hidden">
          <SidebarRail />
          <div className="flex-1 min-w-0 flex flex-col">
            <TopBar />
            <main className="flex-1 overflow-y-auto px-6 py-5">
              <div className="max-w-[1200px] mx-auto flex flex-col gap-4 pb-4">
                <ConnectionBanner />
                <NoticeBanner />
                <PendingActionBanner />
                <ActiveTab />
              </div>
            </main>
          </div>
        </div>
      )}
      </div>
      {guide && <FirstRunGuide />}
      {windowControls}
      <Toast />
      {confirm && <ConfirmDialog request={confirm} onClose={closeConfirm} />}
    </>
  );
}
