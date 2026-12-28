import type { ReactNode } from "react";
import { CheckCircle2, Download, ExternalLink, RefreshCw } from "lucide-react";
import { describeReason } from "../../lib/messages";
import { hasTauriRuntime, openReleasePage } from "../../lib/transport";
import { useStudioStore } from "../../store/useStudioStore";
import type { UpdateDownload } from "../../types/studio";

const MB = 1024 * 1024;

const STATUS_TEXT = {
  idle: "",
  checking: "正在检查…",
  current: "已经是最新版。",
  newer: "",
  failed: "连不上 GitHub，暂时查不到有没有新版本。不影响使用，稍后再试就行。",
} as const;

function Progress({ received_bytes, total_bytes }: UpdateDownload) {
  const percent = total_bytes > 0 ? Math.round((received_bytes / total_bytes) * 100) : 0;
  return (
    <div className="flex flex-col gap-1.5">
      <div
        role="progressbar"
        aria-label="下载进度"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent}
        className="h-2 rounded-full overflow-hidden"
        style={{ backgroundColor: "var(--cs-surface)", border: "1px solid var(--cs-border)" }}
      >
        <div
          className="h-full rounded-full transition-[width] duration-300"
          style={{ width: `${percent}%`, backgroundColor: "var(--cs-primary)" }}
        />
      </div>
      <span className="text-[11.5px] tabular-nums">
        {total_bytes > 0
          ? `${(received_bytes / MB).toFixed(1)} / ${(total_bytes / MB).toFixed(1)} MB。不影响使用`
          : "正在连接…"}
      </span>
    </div>
  );
}

function Actions({ children }: { children: ReactNode }) {
  return <div className="flex flex-wrap items-center gap-2">{children}</div>;
}

/** The one place that checks for, fetches and installs a new version. */
export function UpdateBox() {
  const boot = useStudioStore((s) => s.bootstrap);
  const check = useStudioStore((s) => s.update);
  const download = useStudioStore((s) => s.snapshot.update);
  const skipped = useStudioStore((s) => s.skippedUpdate);
  const autoCheck = useStudioStore((s) => s.autoCheckUpdates);
  const setAutoCheck = useStudioStore((s) => s.setAutoCheckUpdates);
  const autoDownload = useStudioStore((s) => s.autoDownloadUpdates);
  const setAutoDownload = useStudioStore((s) => s.setAutoDownloadUpdates);
  const checkUpdate = useStudioStore((s) => s.checkUpdate);
  const downloadUpdate = useStudioStore((s) => s.downloadUpdate);
  const retryUpdate = useStudioStore((s) => s.retryUpdate);
  const cancelUpdate = useStudioStore((s) => s.cancelUpdate);
  const installUpdate = useStudioStore((s) => s.installUpdate);
  const skipUpdate = useStudioStore((s) => s.skipUpdate);
  const showToast = useStudioStore((s) => s.showToast);
  const busy = useStudioStore(({ snapshot: s }) =>
    s.follow !== null || s.active_tool !== null || ["running", "paused"].includes(s.run_status.state),
  );

  const openPage = () =>
    void openReleasePage(boot, check.releaseUrl).catch(() =>
      showToast("warn", "没能打开浏览器，请到 GitHub Releases 页下载。"),
    );
  const page = (
    <button type="button" onClick={openPage} className="cs-btn cs-btn-secondary py-1.5">
      <ExternalLink className="w-3.5 h-3.5" />
      打开下载页
    </button>
  );
  const skip = (version: string | null) =>
    version && (
      <button type="button" onClick={() => skipUpdate(version)} className="cs-btn cs-btn-secondary py-1.5">
        跳过这个版本
      </button>
    );
  const heading = (text: string) => <strong style={{ color: "var(--cs-ink)" }}>{text}</strong>;
  const newer = check.state === "newer" ? check.newer : null;

  const body = () => {
    // A later version makes what was fetched before pointless.
    const outdated = newer !== null && download.version !== newer && ["ready", "failed"].includes(download.state);
    switch (outdated || (download.version !== null && download.version === skipped) ? "none" : download.state) {
      case "loading":
        return (
          <>
            {heading(`正在下载 ${download.version}`)}
            <Progress {...download} />
            <Actions>
              <button type="button" onClick={() => void cancelUpdate()} className="cs-btn cs-btn-secondary py-1.5">
                取消
              </button>
            </Actions>
          </>
        );
      case "ready":
        return (
          <>
            {heading(`${download.version} 已经下载好`)}
            <p>
              {busy
                ? "正在养成、做日常或跟随建议，等结束以后再更新。"
                : "软件会关掉，装好后自动重新打开。设置、方案和记录都会保留。"}
            </p>
            <Actions>
              <button
                type="button"
                disabled={busy}
                onClick={() => void installUpdate()}
                className="cs-btn cs-btn-primary"
              >
                <RefreshCw className="w-3.5 h-3.5" />
                重启并更新
              </button>
              {skip(download.version)}
            </Actions>
          </>
        );
      case "installing":
        return <p>软件马上会关掉。装好 {download.version} 以后会自动重新打开，请稍等。</p>;
      case "failed":
        return (
          <>
            {heading(`没能更新到 ${download.version}`)}
            <p>{describeReason(download.reason_code ?? "")}。现在的版本可以照常用。</p>
            <Actions>
              <button
                type="button"
                onClick={() => void retryUpdate()}
                className="cs-btn cs-btn-primary"
              >
                <RefreshCw className="w-3.5 h-3.5" />
                再试一次
              </button>
              {page}
              {skip(download.version)}
            </Actions>
          </>
        );
    }
    if (newer && newer !== skipped) {
      return (
        <>
          {heading(`发现新版本 ${newer}`)}
          {!download.can_install && (
            <p>
              {busy ? "先把手头这局跑完，不急着换。" : ""}
              下载新版安装包直接覆盖安装就行，设置、方案和记录都会保留。
            </p>
          )}
          <Actions>
            {download.can_install && (
              <button type="button" onClick={() => void downloadUpdate(newer)} className="cs-btn cs-btn-primary">
                <Download className="w-3.5 h-3.5" />
                下载更新
              </button>
            )}
            {page}
            {skip(newer)}
          </Actions>
        </>
      );
    }
    return (
      <>
        {download.state === "installed" && (
          <p className="inline-flex items-center gap-1.5" style={{ color: "var(--cs-mint-text)" }}>
            <CheckCircle2 className="w-3.5 h-3.5 shrink-0" />
            已经更新到 {download.version}。
          </p>
        )}
        <Actions>
          <button
            type="button"
            disabled={check.state === "checking"}
            onClick={() => void checkUpdate(false)}
            className="cs-btn cs-btn-secondary py-1.5"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${check.state === "checking" ? "animate-spin" : ""}`} />
            检查更新
          </button>
          <span role="status">{newer ? `${newer} 已跳过，再点一次“检查更新”可以重新选。` : STATUS_TEXT[check.state]}</span>
        </Actions>
      </>
    );
  };

  return (
    <div className="cs-inset p-3 flex flex-col gap-2.5">
      <div className="flex flex-col gap-2" aria-live="polite">
        {body()}
      </div>
      {hasTauriRuntime() && (
        <label className="inline-flex items-center gap-2 cursor-pointer text-[12px]">
          <input type="checkbox" checked={autoCheck} onChange={(e) => setAutoCheck(e.target.checked)} />
          打开软件时自动检查新版本和公告
        </label>
      )}
      {hasTauriRuntime() && download.can_install && (
        <label className="inline-flex items-center gap-2 cursor-pointer text-[12px]">
          <input type="checkbox" checked={autoDownload} onChange={(e) => setAutoDownload(e.target.checked)} />
          发现新版本后自动下载，装不装由你点
        </label>
      )}
      <p className="text-[11.5px]" style={{ color: "var(--cs-ink-soft)" }}>
        只从 GitHub 查询版本号、公告和下载安装包，不发送设置、记录和账号信息。
        {download.can_install && "安装包约 29 MB，安装前会核对作者的签名。"}
      </p>
    </div>
  );
}
