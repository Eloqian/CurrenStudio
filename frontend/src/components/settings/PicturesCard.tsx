import { Images } from "lucide-react";
import { describeReason } from "../../lib/messages";
import { postArtPackRetry } from "../../lib/transport";
import { useSetting } from "../../lib/useSetting";
import { useStudioStore } from "../../store/useStudioStore";
import type { ArtPackStatus } from "../../types/studio";
import { Card, SectionTitle, ToggleRow } from "../ui/Primitives";

const MB = 1024 * 1024;

function statusText({ state, version, received_bytes, total_bytes, reason_code }: ArtPackStatus): string {
  switch (state) {
    case "loading":
      return `正在下载，${(received_bytes / MB).toFixed(1)} / ${(total_bytes / MB).toFixed(1)} MB。不影响使用`;
    case "ready":
      return "已经下载好了";
    case "failed":
      return `没下载成功：${describeReason(reason_code ?? "")}。${version === null ? "现在用名字的第一个字代替" : "先用着以前的图片"}`;
    default:
      return version === null ? "不下载，用名字的第一个字代替" : "不再更新，已有的图片照常显示";
  }
}

/** Cards, trainees and skill icons are not shipped. The program fetches them by itself. */
export function PicturesCard() {
  const status = useStudioStore((s) => s.snapshot.art_pack);
  const boot = useStudioStore((s) => s.bootstrap);
  const [ops, setOps] = useSetting("ops");
  if (status.state === "none") return null;
  return (
    <Card className="p-5 flex flex-col gap-2">
      <SectionTitle icon={Images} tone="gold" title="游戏图片" />
      <ToggleRow
        title="自动下载协助卡、角色和技能的图片"
        description="第一次打开时下载约 10 MB，之后只在有新图时更新"
        checked={ops.download_pictures}
        onChange={(download_pictures) => setOps({ download_pictures })}
      />
      <div className="flex flex-wrap items-center gap-3 text-[12px]" style={{ color: "var(--cs-ink-muted)" }} aria-live="polite">
        <span>{statusText(status)}</span>
        {status.state === "failed" && boot && (
          <button type="button" className="cs-btn cs-btn-secondary py-1 px-2.5" onClick={() => void postArtPackRetry(boot).catch(() => undefined)}>
            重试
          </button>
        )}
      </div>
    </Card>
  );
}
