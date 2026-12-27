import { Pause, Play, Square } from "lucide-react";
import { useStudioStore } from "../../store/useStudioStore";

/** Pause/stop while something runs; resume/stop while paused. Nothing when idle. */
export function RunControls({ compact = false }: { compact?: boolean }) {
  const state = useStudioStore((s) => s.snapshot.run_status.state);
  const pause = useStudioStore((s) => s.pause);
  const stop = useStudioStore((s) => s.stop);
  const resume = useStudioStore((s) => s.resume);
  const size = compact ? "py-1.5 px-3 text-[12px]" : "";

  if (state !== "running" && state !== "paused") return null;
  return (
    <div className="flex items-center gap-2">
      {state === "running" ? (
        <button type="button" onClick={() => void pause()} className={`cs-btn cs-btn-secondary ${size}`}>
          <Pause className="w-3.5 h-3.5" />
          暂停
        </button>
      ) : (
        <button type="button" onClick={() => void resume()} className={`cs-btn cs-btn-primary ${size}`}>
          <Play className="w-3.5 h-3.5 fill-current" />
          继续
        </button>
      )}
      <button type="button" onClick={() => void stop()} className={`cs-btn cs-btn-danger ${size}`}>
        <Square className="w-3.5 h-3.5 fill-current" />
        停止
      </button>
    </div>
  );
}
