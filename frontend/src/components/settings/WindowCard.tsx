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
            ? "窗口会缩到任务栏右下角，养成和日常照常进行。点击图标或重新打开卡莲就能恢复窗口，右键点击图标可以退出"
            : "退出卡莲后，正在进行的养成和日常也会停止"
        }
        control={
          <SelectField
            label="点 × 的时候"
            value={ops.close_to_tray ? "tray" : "quit"}
            options={[
              { value: "quit", label: "退出卡莲" },
              { value: "tray", label: "缩到右下角" },
            ]}
            onChange={(action) => setOps({ close_to_tray: action === "tray" })}
          />
        }
      />
      {hasTauriRuntime() && (
        <SettingRow
          title="在浏览器里打开"
          description="仅限本机。用浏览器操作时，请保持卡莲运行"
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
