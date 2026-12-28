import { Heart } from "lucide-react";
import { useStudioStore } from "../../store/useStudioStore";
import { Card, SectionTitle } from "../ui/Primitives";
import { UpdateBox } from "./UpdateBox";

export function AboutCard() {
  const openGuide = useStudioStore((s) => s.openGuide);
  const demo = useStudioStore((s) => s.connection === "demo");
  const version = useStudioStore((s) => s.bootstrap?.version);

  return (
    <Card className="p-5 flex flex-col gap-3">
      <SectionTitle icon={Heart} tone="coral" title="关于 Curren Studio" />
      <div className="flex flex-col gap-2 text-[12.5px] leading-relaxed" style={{ color: "var(--cs-ink-muted)" }}>
        {version && <p>当前版本 {version}</p>}
        {!demo && <UpdateBox />}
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
