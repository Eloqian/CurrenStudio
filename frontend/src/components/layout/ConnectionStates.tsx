import { RefreshCw } from "lucide-react";
import { hasTauriRuntime } from "../../lib/transport";
import { useStudioStore } from "../../store/useStudioStore";
import { Notice } from "../ui/Primitives";

const REOPEN = "关闭或重启卡莲后，这个网页就失效了。请在卡莲的“设置 > 窗口”里再点一次“在浏览器里打开”。";

/** Shown instead of the app until real data has been read. */
export function ConnectionScreen() {
  const connection = useStudioStore((s) => s.connection);
  const error = useStudioStore((s) => s.connectError);
  const connect = useStudioStore((s) => s.connect);
  const enterDemo = useStudioStore((s) => s.enterDemo);
  const connecting = connection === "connecting";

  return (
    <main className="h-screen flex items-center justify-center p-6">
      <div className="cs-card w-full max-w-md p-7 flex flex-col items-center text-center gap-3">
        <img src="/curren-icon.png" alt="" className="w-16 h-16 object-contain" draggable={false} />
        <h1 className="text-[17px] font-extrabold" style={{ color: "var(--cs-ink)" }}>
          {connecting ? "正在启动…" : hasTauriRuntime() ? "后台服务没有启动" : "连不上卡莲"}
        </h1>
        {!connecting && (
          <>
            <p className="text-[12.5px] leading-relaxed" style={{ color: "var(--cs-ink-muted)" }}>
              {hasTauriRuntime() ? "现在无法操作模拟器，也读不到设置。请先重试，仍然连不上就重启卡莲。" : REOPEN}
            </p>
            <div className="flex gap-2 mt-1">
              <button type="button" onClick={() => void connect()} className="cs-btn cs-btn-primary">
                <RefreshCw className="w-3.5 h-3.5" />
                重试
              </button>
              <button type="button" onClick={() => void enterDemo()} className="cs-btn cs-btn-secondary">
                先看演示
              </button>
            </div>
            {error?.detail && (
              <details className="w-full text-left text-[11px]" style={{ color: "var(--cs-ink-soft)" }}>
                <summary className="cursor-pointer">查看详情</summary>
                <code className="block mt-1 break-words">{error.detail}</code>
              </details>
            )}
          </>
        )}
      </div>
    </main>
  );
}

/** Persistent warning while the screen does not show the live state. */
export function ConnectionBanner() {
  const connection = useStudioStore((s) => s.connection);
  const connect = useStudioStore((s) => s.connect);

  if (connection === "lost") {
    return (
      <Notice tone="danger">
        和后台服务的连接断了，正在重连。下面的内容可能已经过时，脚本也可能还在运行，请以模拟器画面为准。
        {!hasTauriRuntime() && REOPEN}
      </Notice>
    );
  }
  if (connection === "demo") {
    return (
      <Notice
        action={
          <button type="button" onClick={() => void connect()} className="cs-btn cs-btn-secondary py-1.5">
            退出演示
          </button>
        }
      >
        现在看到的都是演示数据，不是你的账号，也不会操作模拟器。
      </Notice>
    );
  }
  return null;
}
