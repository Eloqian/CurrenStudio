import { BookOpen } from "lucide-react";
import { useStudioStore } from "../../store/useStudioStore";
import { Card } from "../ui/Primitives";

/** Fills one page with the values of the breeding guide. */
export function GuideCard({ title, replaces, untouched, onApply }: {
  title: string;
  /** What is lost. */
  replaces: string;
  /** Nothing has been set on this page yet, so nothing can be lost. */
  untouched: boolean;
  onApply: () => void;
}) {
  const requestConfirm = useStudioStore((s) => s.requestConfirm);
  const apply = () => {
    if (untouched) return onApply();
    requestConfirm({
      title: "套用攻略？",
      description: `${replaces}都会换成攻略里的，现在的不能找回。想留着就先到“设置 > 方案”另存一套。`,
      confirmLabel: "套用",
      onConfirm: onApply,
    });
  };
  return (
    <Card className="px-5 py-3.5 flex flex-wrap items-center gap-x-4 gap-y-2">
      <span className="min-w-0 flex-1">
        <span className="block text-[13px] font-bold">{title}</span>
        <span className="block text-[11.5px] mt-0.5" style={{ color: "var(--cs-ink-muted)" }}>
          2027 年 1 月交流杯种马：京都草地 3000 米，居中
        </span>
      </span>
      <button type="button" onClick={apply} className="cs-btn cs-btn-secondary">
        <BookOpen className="w-3.5 h-3.5" />
        套用攻略
      </button>
    </Card>
  );
}
