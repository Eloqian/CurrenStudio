import { RefreshCw } from "lucide-react";
import { useEffect } from "react";
import { describeError } from "../../lib/messages";
import { pictureLost } from "../../lib/runSummary";
import { hasTauriRuntime, requestDockWindow } from "../../lib/transport";
import { useStudioStore } from "../../store/useStudioStore";
import { LiveScreen } from "../ui/LiveScreen";
import { Notice } from "../ui/Primitives";

/** Recognition is built for this picture only. Races turn it on its side. */
const FITS = ["720x1280", "1280x720"];

/** Choose the one MuMu window to use, and show its picture as proof that it works. */
export function EmulatorPicker() {
  const instances = useStudioStore((s) => s.instances);
  const failure = useStudioStore((s) => s.instancesError);
  const searching = useStudioStore((s) => s.searching);
  const capture = useStudioStore((s) => s.snapshot.capture);
  const running = useStudioStore((s) => s.snapshot.run_status.state === "running");
  const refresh = useStudioStore((s) => s.refreshInstances);
  const updateConfig = useStudioStore((s) => s.updateConfig);
  const setDevice = useStudioStore((s) => s.setDevice);

  // The emulator is usually started in between, in its own window.
  useEffect(() => {
    const look = () => void refresh();
    look();
    window.addEventListener("focus", look);
    return () => window.removeEventListener("focus", look);
  }, [refresh]);

  const choose = async (index: number) => {
    const saved = await updateConfig((c) => ({ ...c, device: { ...c.device, instance_index: index } }));
    if (saved) await setDevice("connect", index);
  };
  const misfit = capture.connected && capture.width > 0 && !FITS.includes(`${capture.width}x${capture.height}`);
  const muted = { color: "var(--cs-ink-muted)" };

  return (
    <div className="flex gap-4">
      <div className="flex-1 min-w-0 flex flex-col gap-2">
        {misfit ? (
          <Notice>
            现在是 {capture.width}×{capture.height}，认不准画面。请在 MuMu 的设置里改成竖屏 720×1280，再重新连接。
          </Notice>
        ) : (
          <p className="text-[12px] leading-relaxed" style={muted}>
            请先在 MuMu 的设置里把显示改成竖屏 720×1280、320 DPI，再打开国服游戏。
          </p>
        )}
        {instances === null ? (
          <p className="text-[12.5px]" style={muted}>
            正在查找模拟器…
          </p>
        ) : (
          instances.length === 0 && (
            <div className="text-[12.5px] leading-relaxed" style={muted}>
              {failure === null
                ? "MuMu 里还没有模拟器，请先在 MuMu 多开器里新建一个。"
                : "没找到 MuMu 模拟器 12。请先打开它，再点“重新查找”。"}
              {failure && (
                <details className="mt-1 text-[11.5px]">
                  <summary className="cursor-pointer">查看详情</summary>
                  <code className="break-words">{failure}</code>
                </details>
              )}
            </div>
          )
        )}
        {instances?.map((item) => {
          const connected = capture.connected && capture.instance_index === item.index;
          return (
            <div
              key={item.index}
              className="cs-inset px-3 py-2.5 flex items-center justify-between gap-2"
              style={connected ? { borderColor: "var(--cs-mint)" } : undefined}
            >
              <div className="min-w-0">
                <div className="text-[13px] font-bold truncate" style={{ color: "var(--cs-ink)" }}>
                  {item.player_name || item.name}
                </div>
                <div className="text-[11.5px]" style={muted}>
                  {connected
                    ? pictureLost(capture) ? "已连接，但看不到画面" : "已连接"
                    : item.is_android_started ? "已打开" : "没有打开，请先在 MuMu 里启动它"}
                </div>
              </div>
              {connected ? (
                <button type="button" disabled={running} onClick={() => void setDevice("disconnect")} className="cs-btn cs-btn-ghost py-1.5">
                  断开
                </button>
              ) : (
                item.is_android_started && (
                  <button type="button" disabled={running} onClick={() => void choose(item.index)} className="cs-btn cs-btn-secondary py-1.5">
                    连接
                  </button>
                )
              )}
            </div>
          );
        })}
        {running && (
          <p className="text-[12px]" style={muted}>
            运行中不能换模拟器，请先停止。
          </p>
        )}
        <button type="button" disabled={searching} onClick={() => void refresh()} className="cs-btn cs-btn-ghost self-start">
          <RefreshCw className="w-3.5 h-3.5" />
          {searching ? "正在查找…" : "重新查找"}
        </button>
      </div>
      <LiveScreen className="w-[120px] shrink-0 self-start rounded-xl border border-[var(--cs-border)]" />
    </div>
  );
}

/** Puts this window and the emulator side by side. Only the desktop program can. */
export function DockButton() {
  const connected = useStudioStore((s) => s.snapshot.capture.connected);
  const showToast = useStudioStore((s) => s.showToast);
  if (!hasTauriRuntime()) return null;
  const dock = async () => {
    try {
      const { ok, degraded_attach_only: alone, message } = await requestDockWindow();
      if (!ok) showToast("warn", "没能排好窗口，请确认模拟器已经打开并连接。", message);
      else if (alone) showToast("warn", "只排好了 Curren Studio。MuMu 是用管理员身份打开的，挪不动，请自己把它拖到左边。");
    } catch (err) {
      const error = describeError("排列窗口", err);
      showToast("error", error.text, error.detail);
    }
  };
  return (
    <button type="button" disabled={!connected} onClick={() => void dock()} className="cs-btn cs-btn-secondary">
      和模拟器并排
    </button>
  );
}
