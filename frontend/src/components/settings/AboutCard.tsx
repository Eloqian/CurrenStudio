import { Heart } from "lucide-react";
import { useStudioStore } from "../../store/useStudioStore";
import { Card, SectionTitle } from "../ui/Primitives";

export function AboutCard() {
  const openGuide = useStudioStore((s) => s.openGuide);
  const demo = useStudioStore((s) => s.connection === "demo");
  const version = useStudioStore((s) => s.bootstrap?.version);
  return (
    <Card className="p-5 flex flex-col gap-3">
      <SectionTitle icon={Heart} tone="coral" title="关于 Curren Studio" />
      <div className="flex flex-col gap-2 text-[12.5px] leading-relaxed" style={{ color: "var(--cs-ink-muted)" }}>
        {version && <p>版本 {version}</p>}
        <p>免费开源软件，按 GPL-3.0 许可证发布，不提供任何担保。</p>
        <p>
          图标是角色卡莲的同人形象，版权归游戏方，图标和头像识别数据不在 GPL 许可范围内，详见 THIRD_PARTY_NOTICES。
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
