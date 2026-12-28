import { AppWindow, ExternalLink } from "lucide-react";
import { hasTauriRuntime, openInBrowser } from "../../lib/transport";
import { useSetting } from "../../lib/useSetting";
import { useStudioStore } from "../../store/useStudioStore";
import { Card, SectionTitle, SelectField, SettingRow } from "../ui/Primitives";

/** What the window of the program does, and the way to the same page in a browser. */
export function WindowCard() {
  const [ops, setOps] = useSetting("ops");
  const showToast = useStudioStore((s) => s.showToast);

  const open = () =>
    void openInBrowser().catch((err: unknown) =>
      showToast("error", "没能打开浏览器。请检查电脑有没有设置默认浏览器。", String(err)),
    );

  return (
    <Card className="p-5 flex flex-col gap-1">
      <SectionTitle icon={AppWindow} title="窗口" />
      <SettingRow
        title="点 × 的时候"
        description={
          ops.close_to_tray
            ? "窗口收进任务栏右下角的图标，养成和日常照常做。点图标或再打开一次软件就回来，右键图标可以退出"
            : "软件会关掉，正在做的养成和日常也会停"
        }
        control={
          <SelectField
            label="点 × 的时候"
            value={ops.close_to_tray ? "tray" : "quit"}
            options={[
              { value: "quit", label: "关掉软件" },
              { value: "tray", label: "缩到右下角" },
            ]}
            onChange={(action) => setOps({ close_to_tray: action === "tray" })}
          />
        }
      />
      {hasTauriRuntime() && (
        <SettingRow
          title="在浏览器里打开"
          description="和这个窗口一样能操作。只能在这台电脑上打开，软件要一直开着"
          control={
            <button type="button" onClick={open} className="cs-btn cs-btn-secondary py-1.5">
              <ExternalLink className="w-3.5 h-3.5" />
              打开
            </button>
          }
        />
      )}
    </Card>
  );
}
