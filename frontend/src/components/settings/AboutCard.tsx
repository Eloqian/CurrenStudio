import { ExternalLink, Heart, RefreshCw } from "lucide-react";
import { openReleasePage } from "../../lib/transport";
import { useStudioStore } from "../../store/useStudioStore";
import { Card, SectionTitle } from "../ui/Primitives";

const STATUS_TEXT = {
  idle: "",
  checking: "正在检查…",
  current: "已经是最新版。",
  failed: "连不上 GitHub，暂时查不到有没有新版本。不影响使用，稍后再试就行。",
} as const;

export function AboutCard() {
  const openGuide = useStudioStore((s) => s.openGuide);
  const demo = useStudioStore((s) => s.connection === "demo");
  const boot = useStudioStore((s) => s.bootstrap);
  const version = useStudioStore((s) => s.bootstrap?.version);
  const update = useStudioStore((s) => s.update);
  const autoCheck = useStudioStore((s) => s.autoCheckUpdates);
  const setAutoCheck = useStudioStore((s) => s.setAutoCheckUpdates);
  const checkUpdate = useStudioStore((s) => s.checkUpdate);
  const showToast = useStudioStore((s) => s.showToast);
  const busy = useStudioStore(({ snapshot: s }) =>
    s.follow !== null || s.active_tool !== null || ["running", "paused"].includes(s.run_status.state),
  );

  const openDownload = () =>
    void openReleasePage(boot, update.releaseUrl).catch(() =>
      showToast("warn", "没能打开浏览器，请到 GitHub Releases 页下载。"),
    );

  return (
    <Card className="p-5 flex flex-col gap-3">
      <SectionTitle icon={Heart} tone="coral" title="关于 Curren Studio" />
      <div className="flex flex-col gap-2 text-[12.5px] leading-relaxed" style={{ color: "var(--cs-ink-muted)" }}>
        {(version || update.current) && <p>当前版本 {update.current || version}</p>}
        {!demo && (
          <div className="cs-inset p-3 flex flex-col gap-2">
            {update.state === "newer" ? (
              <>
                <p style={{ color: "var(--cs-ink)" }}>
                  <strong>发现新版本 {update.newer}。</strong>
                  {busy ? "先把手头这局跑完，不急着换。" : ""}
                  下载新版安装包直接覆盖安装就行，设置、方案和记录都会保留。
                </p>
                <button type="button" onClick={openDownload} className="cs-btn cs-btn-primary self-start">
                  <ExternalLink className="w-3.5 h-3.5" />
                  打开下载页
                </button>
              </>
            ) : (
              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  disabled={update.state === "checking"}
                  onClick={() => void checkUpdate(false)}
                  className="cs-btn cs-btn-secondary py-1.5"
                >
                  <RefreshCw className={`w-3.5 h-3.5 ${update.state === "checking" ? "animate-spin" : ""}`} />
                  检查更新
                </button>
                {STATUS_TEXT[update.state] && <span role="status">{STATUS_TEXT[update.state]}</span>}
              </div>
            )}
            <label className="inline-flex items-center gap-2 cursor-pointer text-[12px]">
              <input
                type="checkbox"
                checked={autoCheck}
                onChange={(e) => setAutoCheck(e.target.checked)}
              />
              打开软件时自动检查新版本和公告
            </label>
            <p className="text-[11.5px]" style={{ color: "var(--cs-ink-soft)" }}>
              只向 GitHub 查询最新版本号和公告，不发送设置、记录和账号信息。
            </p>
          </div>
        )}
        <p>免费开源软件，按 GPL-3.0 许可证发布，不提供任何担保。花钱买到的请去退款。</p>
        <p>
          内置自训养成 AI（Curren-R9），权重按 MIT 发布。图标为角色卡莲同人形象，素材和头像识别数据不在 GPL 范围内，详见 THIRD_PARTY_NOTICES。
        </p>
      </div>
      {!demo && (
        <button type="button" onClick={openGuide} className="cs-btn cs-btn-secondary self-start">
          重新打开首次向导
        </button>
      )}
    </Card>
  );
}
