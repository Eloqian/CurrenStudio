import { ClipboardPaste, Copy, FileUp } from "lucide-react";
import { useRef, useState, type ComponentProps } from "react";
import { pageFromText, pageToText, type SharedPage } from "../../lib/configShare";
import { useWholeCatalog } from "../../lib/useCatalog";
import { useStudioStore } from "../../store/useStudioStore";
import { SectionTitle } from "../ui/Primitives";

/** Share just the current page, even when reading a file exported under Settings. */
export function ShareSettings({ page, ...title }: { page: SharedPage } & ComponentProps<typeof SectionTitle>) {
  const label = page === "skills" ? "技能" : "因子";
  const { items } = useWholeCatalog("shop_skills");
  const requestConfirm = useStudioStore((s) => s.requestConfirm);
  const updateConfig = useStudioStore((s) => s.updateConfig);
  const showToast = useStudioStore((s) => s.showToast);
  const [draft, setDraft] = useState<string | null>(null);
  const [manualCopy, setManualCopy] = useState("");
  const file = useRef<HTMLInputElement>(null);

  const copy = async () => {
    const text = pageToText(page, useStudioStore.getState().config);
    try {
      await navigator.clipboard.writeText(text);
      setManualCopy("");
      showToast("ok", `${label}配置已复制，可以发给别人。`);
    } catch {
      setDraft(null);
      setManualCopy(text);
    }
  };
  const preview = (text: string) => {
    const incoming = pageFromText(page, text, items);
    if (!incoming) {
      showToast("warn", `没认出${label}配置，设置没有改。请粘贴“复制${label}”得到的整段文字，或选择导出的方案文件。`);
      return;
    }
    requestConfirm({
      title: `导入${label}配置？`,
      description: incoming.description,
      confirmLabel: incoming.confirmLabel,
      onConfirm: async () => {
        if (await updateConfig(incoming.apply)) {
          setDraft(null);
          showToast("ok", `${label}配置已导入。`);
        }
      },
    });
  };
  const read = async (source?: File) => {
    if (!source) return;
    try {
      preview(await source.text());
    } catch {
      showToast("error", "文件没读出来，设置没有改。请重新选择文件。");
    }
  };

  return (
    <>
      <SectionTitle {...title} action={
        <>
          <button type="button" onClick={() => void copy()} className="cs-btn cs-btn-secondary py-1.5">
            <Copy className="w-3.5 h-3.5" />
            复制{label}
          </button>
          <button
            type="button"
            aria-expanded={draft !== null}
            onClick={() => { setManualCopy(""); setDraft(draft === null ? "" : null); }}
            className="cs-btn cs-btn-secondary py-1.5"
          >
            <ClipboardPaste className="w-3.5 h-3.5" />
            导入{label}
          </button>
        </>
      } />
      {manualCopy && (
        <label className="mt-2 text-[12px]">
          没能写入剪贴板，请选中下面的文字按 Ctrl+C 复制。
          <textarea readOnly autoFocus onFocus={(e) => e.currentTarget.select()} rows={2} value={manualCopy} className="cs-input w-full" />
        </label>
      )}
      {draft !== null && (
        <div className="mt-3 flex flex-col gap-2">
          <textarea
            autoFocus
            rows={2}
            aria-label={`粘贴${label}配置`}
            placeholder={`在这里粘贴${label}配置${page === "skills" ? "，也可以粘贴旧版技能名单" : ""}`}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => { if (e.key === "Escape") setDraft(null); }}
            onPaste={(e) => {
              const { selectionStart, selectionEnd } = e.currentTarget;
              if (selectionEnd - selectionStart !== draft.length) return;
              e.preventDefault();
              const text = e.clipboardData.getData("text");
              setDraft(text);
              preview(text);
            }}
            className="cs-input w-full"
          />
          <div className="flex flex-wrap items-center gap-2 text-[12px]">
            <input ref={file} type="file" accept=".json,.txt" className="hidden" onChange={(e) => {
              void read(e.target.files?.[0]);
              e.target.value = "";
            }} />
            <button type="button" onClick={() => file.current?.click()} className="cs-btn cs-btn-secondary py-1.5">
              <FileUp className="w-3.5 h-3.5" />
              从方案文件导入
            </button>
            <span className="flex-1" style={{ color: "var(--cs-ink-muted)" }}>只导入{label}页，确认后生效</span>
            <button type="button" onClick={() => setDraft(null)} className="cs-btn cs-btn-ghost py-1.5">取消</button>
            <button type="button" disabled={!draft.trim()} onClick={() => preview(draft)} className="cs-btn cs-btn-primary py-1.5">
              查看并导入
            </button>
          </div>
        </div>
      )}
    </>
  );
}
