import { useState } from "react";
import { BookmarkPlus, Check, Trash2, X } from "lucide-react";
import { isValidNamedSlot } from "../../lib/labels";
import { useStudioStore } from "../../store/useStudioStore";

interface SavedSchedulesBarProps {
  current: Record<string, number>;
  disabled: boolean;
  onApply: (next: Record<string, number>, label: string) => void;
}

export function SavedSchedulesBar({ current, disabled, onApply }: SavedSchedulesBarProps) {
  const schedules = useStudioStore((s) => s.raceSchedules);
  const demo = useStudioStore((s) => s.connection === "demo");
  const savePreset = useStudioStore((s) => s.saveRaceSchedulePreset);
  const deletePreset = useStudioStore((s) => s.deleteRaceSchedulePreset);
  const requestConfirm = useStudioStore((s) => s.requestConfirm);

  const [adding, setAdding] = useState(false);
  const [name, setName] = useState("");
  const entries = Object.entries(schedules);
  const currentCount = Object.keys(current).length;
  const trimmed = name.trim();
  const valid = isValidNamedSlot(trimmed);

  if (demo) return null;

  const submitSave = () => {
    if (!valid || currentCount === 0) return;
    const existing = entries.find(([key]) => key.toLowerCase() === trimmed.toLowerCase())?.[0];
    const run = () => {
      void savePreset(existing ?? trimmed, current).then((ok) => {
        if (ok) {
          setName("");
          setAdding(false);
        }
      });
    };
    if (!existing) {
      run();
      return;
    }
    requestConfirm({
      title: `覆盖赛程“${existing}”？`,
      description: "这套已保存的赛程会换成你现在选好的比赛。",
      confirmLabel: "覆盖",
      onConfirm: run,
    });
  };

  return (
    <div className="flex flex-wrap items-center gap-2 pt-3 border-t cs-divider text-[12.5px]" style={{ color: "var(--cs-ink-muted)" }}>
      <span>我的赛程：</span>
      {entries.map(([label, turns]) => (
        <span
          key={label}
          className="inline-flex items-center rounded-full border pl-3 pr-1 py-0.5 text-[12px]"
          style={{ borderColor: "var(--cs-border)", backgroundColor: "var(--cs-surface)" }}
        >
          <button
            type="button"
            disabled={disabled}
            onClick={() => onApply(turns, `“${label}”`)}
            className="cursor-pointer font-semibold pr-1.5 disabled:opacity-50"
            style={{ color: "var(--cs-ink)" }}
          >
            {label} · {Object.keys(turns).length}场
          </button>
          <button
            type="button"
            aria-label={`删除赛程${label}`}
            onClick={() =>
              requestConfirm({
                title: `删除赛程“${label}”？`,
                description: "删除后不会影响已经套用进当前方案的比赛。",
                confirmLabel: "删除",
                onConfirm: () => void deletePreset(label),
              })
            }
            className="cs-btn cs-btn-ghost p-1 rounded-full"
          >
            <Trash2 className="w-3 h-3" />
          </button>
        </span>
      ))}
      {entries.length === 0 && !adding && (
        <span className="text-[12px]" style={{ color: "var(--cs-ink-soft)" }}>
          还没存过
        </span>
      )}
      {adding ? (
        <span className="inline-flex items-center gap-1">
          <input
            autoFocus
            value={name}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") submitSave();
              if (e.key === "Escape") {
                setAdding(false);
                setName("");
              }
            }}
            placeholder="赛程名，例如 通用长距离"
            aria-label="赛程名"
            className="cs-input py-1 px-2 text-[12px] w-[160px]"
          />
          <button
            type="button"
            disabled={!valid || currentCount === 0}
            onClick={submitSave}
            className="cs-btn cs-btn-primary py-1 px-2"
            aria-label="确认保存赛程"
          >
            <Check className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => {
              setAdding(false);
              setName("");
            }}
            className="cs-btn cs-btn-ghost py-1 px-1.5"
            aria-label="取消保存赛程"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </span>
      ) : (
        <button
          type="button"
          disabled={currentCount === 0}
          onClick={() => setAdding(true)}
          className="cs-btn cs-btn-secondary rounded-full py-1 px-3 text-[12px]"
          title={currentCount === 0 ? "先选至少一场比赛再保存" : "保存当前赛程，所有方案共用"}
        >
          <BookmarkPlus className="w-3.5 h-3.5" style={{ color: "var(--cs-primary)" }} />
          存为我的赛程
        </button>
      )}
    </div>
  );
}
