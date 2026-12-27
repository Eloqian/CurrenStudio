import { useState } from "react";
import { Bookmark, Trash2 } from "lucide-react";
import { profileName } from "../../lib/labels";
import { useStudioStore } from "../../store/useStudioStore";
import { Badge, Card, SectionTitle } from "../ui/Primitives";

const NAME_PATTERN = /^[A-Za-z0-9_-]+$/;

export function ProfilesCard() {
  const saved = useStudioStore((s) => s.profiles);
  const active = useStudioStore((s) => s.config.ops.active_profile);
  // The first one is only written when it is left.
  const profiles = saved.includes(active) ? saved : [active, ...saved];
  const busy = useStudioStore((s) => ["running", "paused"].includes(s.snapshot.run_status.state));
  const switchProfile = useStudioStore((s) => s.switchProfile);
  const saveProfileAs = useStudioStore((s) => s.saveProfileAs);
  const removeProfile = useStudioStore((s) => s.removeProfile);
  const requestConfirm = useStudioStore((s) => s.requestConfirm);
  const [name, setName] = useState("");
  const trimmed = name.trim();
  const valid = NAME_PATTERN.test(trimmed);

  const save = () => {
    // Windows takes names that differ only in case for the same file.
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

  return (
    <Card className="p-5 flex flex-col gap-3">
      <SectionTitle icon={Bookmark} tone="gold" title="方案" subtitle="每套方案各记各的设置，改动会自动存进正在使用的那套" />
        <ul className="flex flex-col gap-1.5">
          {profiles.map((profile) => (
            <li key={profile} className="cs-inset px-3 py-2 flex items-center justify-between gap-2 text-[12.5px]">
              <span className="font-semibold truncate">{profileName(profile)}</span>
              {profile === active ? (
                <Badge tone="mint">正在使用</Badge>
              ) : (
                <span className="flex gap-1">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void switchProfile(profile)}
                    className="cs-btn cs-btn-secondary py-1"
                  >
                    使用
                  </button>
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
                </span>
              )}
            </li>
          ))}
        </ul>
      <div className="flex flex-wrap items-center gap-2">
        <input
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="新方案名，英文或数字，例如 zhongma"
          aria-label="方案名"
          className="cs-input w-[220px]"
        />
        <button type="button" disabled={!valid || busy} onClick={save} className="cs-btn cs-btn-secondary">
          另存一套
        </button>
        {trimmed && !valid && (
          <span className="text-[11.5px]" style={{ color: "var(--cs-gold-text)" }}>
            只能用英文字母、数字、下划线和连字符
          </span>
        )}
      </div>
      {busy && (
        <p className="text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>
          先停止，才能换方案。
        </p>
      )}
    </Card>
  );
}
