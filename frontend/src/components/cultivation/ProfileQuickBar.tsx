import { useState } from "react";
import { Bookmark, Check, Plus, X } from "lucide-react";
import { isValidNamedSlot, profileName } from "../../lib/labels";
import { useStudioStore } from "../../store/useStudioStore";

export function ProfileQuickBar() {
  const saved = useStudioStore((s) => s.profiles);
  const active = useStudioStore((s) => s.config.ops.active_profile);
  const busy = useStudioStore((s) => ["running", "paused"].includes(s.snapshot.run_status.state));
  const demo = useStudioStore((s) => s.connection === "demo");
  const switchProfile = useStudioStore((s) => s.switchProfile);
  const saveProfileAs = useStudioStore((s) => s.saveProfileAs);
  const requestConfirm = useStudioStore((s) => s.requestConfirm);

  const [saving, setSaving] = useState(false);
  const [name, setName] = useState("");
  const profiles = saved.includes(active) ? saved : [active, ...saved];
  const trimmed = name.trim();
  const valid = isValidNamedSlot(trimmed);

  const submitSave = () => {
    if (!valid || busy) return;
    const existing = profiles.find((p) => p.toLowerCase() === trimmed.toLowerCase());
    const run = () => {
      void saveProfileAs(existing ?? trimmed);
      setName("");
      setSaving(false);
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

  if (demo) return null;

  return (
    <div className="flex flex-wrap items-center gap-1.5 text-[12px]">
      <Bookmark className="w-3.5 h-3.5 shrink-0" style={{ color: "var(--cs-gold-text)" }} />
      <select
        aria-label="切换方案"
        disabled={busy}
        value={active}
        title={busy ? "运行中不能切换方案，请先停止" : "切换养成方案"}
        onChange={(e) => void switchProfile(e.target.value)}
        className="cs-input py-1 px-2 text-[12px] max-w-[160px]"
      >
        {profiles.map((p) => (
          <option key={p} value={p}>
            {profileName(p)}
          </option>
        ))}
      </select>
      {saving ? (
        <span className="inline-flex items-center gap-1">
          <input
            autoFocus
            value={name}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") submitSave();
              if (e.key === "Escape") {
                setSaving(false);
                setName("");
              }
            }}
            placeholder="方案名（可填中文）"
            aria-label="新方案名"
            className="cs-input py-1 px-2 text-[12px] w-[140px]"
          />
          <button
            type="button"
            disabled={!valid || busy}
            onClick={submitSave}
            aria-label="保存方案"
            className="cs-btn cs-btn-primary py-1 px-2"
          >
            <Check className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => {
              setSaving(false);
              setName("");
            }}
            aria-label="取消另存"
            className="cs-btn cs-btn-ghost py-1 px-1.5"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </span>
      ) : (
        <button
          type="button"
          disabled={busy}
          onClick={() => setSaving(true)}
          className="cs-btn cs-btn-secondary py-1 px-2.5 text-[12px]"
          title="把当前全部设置另存为一套新方案"
        >
          <Plus className="w-3.5 h-3.5" />
          另存
        </button>
      )}
    </div>
  );
}
