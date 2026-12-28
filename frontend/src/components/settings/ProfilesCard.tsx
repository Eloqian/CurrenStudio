import { useRef, useState } from "react";
import { Bookmark, Download, Trash2, Upload } from "lucide-react";
import { isValidNamedSlot, profileName } from "../../lib/labels";
import { useStudioStore } from "../../store/useStudioStore";
import { Badge, Card, SectionTitle } from "../ui/Primitives";

export function ProfilesCard() {
  const saved = useStudioStore((s) => s.profiles);
  const active = useStudioStore((s) => s.config.ops.active_profile);
  const profiles = saved.includes(active) ? saved : [active, ...saved];
  const busy = useStudioStore((s) => ["running", "paused"].includes(s.snapshot.run_status.state));
  const switchProfile = useStudioStore((s) => s.switchProfile);
  const saveProfileAs = useStudioStore((s) => s.saveProfileAs);
  const removeProfile = useStudioStore((s) => s.removeProfile);
  const exportProfileForShare = useStudioStore((s) => s.exportProfileForShare);
  const importProfilesFromJson = useStudioStore((s) => s.importProfilesFromJson);
  const requestConfirm = useStudioStore((s) => s.requestConfirm);
  const showToast = useStudioStore((s) => s.showToast);

  const [name, setName] = useState("");
  const fileRef = useRef<HTMLInputElement>(null);
  const trimmed = name.trim();
  const valid = isValidNamedSlot(trimmed);

  const save = () => {
    const existing = profiles.find((profile) => profile.toLowerCase() === trimmed.toLowerCase());
    const run = () => {
      void saveProfileAs(existing ?? trimmed);
      setName("");
    };
    if (!existing) {
      run();
      return;
    }
    requestConfirm({
      title: `覆盖方案“${profileName(existing)}”？`,
      description: "这个方案里原来的设置会换成现在的设置。",
      confirmLabel: "覆盖",
      onConfirm: run,
    });
  };

  const handleImportFile = async (file: File | undefined) => {
    if (!file) return;
    try {
      const text = await file.text();
      const parsed = JSON.parse(text) as Record<string, unknown>;
      const bundle =
        parsed && typeof parsed === "object" && "bundle" in parsed && parsed.bundle && typeof parsed.bundle === "object"
          ? (parsed.bundle as Record<string, unknown>)
          : parsed;
      const incomingNames = Object.keys(bundle);
      if (incomingNames.length === 0) {
        showToast("warn", "文件里没有找到可导入的方案。");
        return;
      }
      const overlap = incomingNames.filter((n) => profiles.some((p) => p.toLowerCase() === n.toLowerCase()));
      const run = () => void importProfilesFromJson(text);
      if (overlap.length === 0) {
        run();
        return;
      }
      requestConfirm({
        title: `覆盖同名方案（${overlap.map(profileName).join("、")}）？`,
        description: "导入的文件里包含和现有方案同名的配置，继续会覆盖原来的内容。",
        confirmLabel: "导入并覆盖",
        onConfirm: run,
      });
    } catch {
      showToast("error", "读不懂这个方案文件，请确认是从本软件导出的 JSON。");
    } finally {
      if (fileRef.current) fileRef.current.value = "";
    }
  };

  return (
    <Card className="p-5 flex flex-col gap-3">
      <SectionTitle
        icon={Bookmark}
        tone="gold"
        title="方案"
        subtitle="每套方案各记各的设置，改动会自动存进正在使用的那套；导出的分享文件会自动去掉推送密钥和本机路径，用别人分享的方案时，模拟器和通知沿用你现在的"
        action={
          <>
            <input
              ref={fileRef}
              type="file"
              accept=".json,application/json"
              className="hidden"
              onChange={(e) => void handleImportFile(e.target.files?.[0])}
            />
            <button
              type="button"
              disabled={busy}
              onClick={() => fileRef.current?.click()}
              className="cs-btn cs-btn-secondary py-1.5"
            >
              <Upload className="w-3.5 h-3.5" />
              导入方案
            </button>
          </>
        }
      />
      <ul className="flex flex-col gap-1.5">
        {profiles.map((profile) => (
          <li key={profile} className="cs-inset px-3 py-2 flex items-center justify-between gap-2 text-[12.5px]">
            <span className="font-semibold truncate">{profileName(profile)}</span>
            <span className="flex items-center gap-1 shrink-0">
              {profile === active ? (
                <Badge tone="mint">正在使用</Badge>
              ) : (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void switchProfile(profile)}
                  className="cs-btn cs-btn-secondary py-1"
                >
                  使用
                </button>
              )}
              <button
                type="button"
                aria-label={`导出方案${profileName(profile)}`}
                title="导出分享文件（自动去掉通知密钥和本机路径）"
                onClick={() => void exportProfileForShare(profile)}
                className="cs-btn cs-btn-ghost p-1.5"
              >
                <Download className="w-3.5 h-3.5" />
              </button>
              {profile !== active && (
                <button
                  type="button"
                  aria-label={`删除方案${profileName(profile)}`}
                  onClick={() =>
                    requestConfirm({
                      title: `删除方案“${profileName(profile)}”？`,
                      description: "删除后不能恢复。",
                      confirmLabel: "删除",
                      onConfirm: () => void removeProfile(profile),
                    })
                  }
                  className="cs-btn cs-btn-ghost p-1.5"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              )}
            </span>
          </li>
        ))}
      </ul>
      <div className="flex flex-wrap items-center gap-2">
        <input
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="新方案名，例如 中长种马"
          aria-label="方案名"
          className="cs-input w-[220px]"
        />
        <button type="button" disabled={!valid || busy} onClick={save} className="cs-btn cs-btn-secondary">
          另存一套
        </button>
        {trimmed && !valid && (
          <span className="text-[11.5px]" style={{ color: "var(--cs-gold-text)" }}>
            1~40 个字，不能含 / \ : * ? " &lt; &gt; | 或结尾带点
          </span>
        )}
      </div>
      {busy && (
        <p className="text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>
          先停止，才能换方案或导入方案。
        </p>
      )}
    </Card>
  );
}
