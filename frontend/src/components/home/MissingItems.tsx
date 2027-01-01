import { Check, Eye } from "lucide-react";
import { missingHints, unseenTrainings } from "../../lib/followHints";
import { STATS } from "../../lib/labels";
import type { FollowTile, MissingItem } from "../../types/studio";

export function HintList({ items }: { items: string[] }) {
  return (
    <ul className="list-disc pl-5 flex flex-col gap-1 text-[12.5px] leading-relaxed" style={{ color: "var(--cs-ink)" }}>
      {items.map((text) => (
        <li key={text}>{text}</li>
      ))}
    </ul>
  );
}

/** What has not been read, with the five trainings as a checklist. */
export function MissingItems({ missing, trainingNote, checklist = true, board }: {
  board?: readonly FollowTile[] | null;
  missing: readonly MissingItem[];
  trainingNote: string;
  /** Left out where the trainings are on the page already. */
  checklist?: boolean;
}) {
  const unseen = unseenTrainings(missing);
  const hints = missingHints(missing, board);
  return (
    <>
      {checklist && unseen.size > 0 && (
        <div className="flex flex-col gap-2">
          <p className="text-[12.5px]" style={{ color: "var(--cs-ink)" }}>
            {trainingNote}
          </p>
          <ul className="grid grid-cols-5 gap-1.5">
            {STATS.map((stat, i) => {
              const seen = !unseen.has(i);
              return (
                <li
                  key={stat.key}
                  aria-label={`${stat.label}：${seen ? "看过了" : "还没看"}`}
                  className="flex flex-col items-center gap-1 rounded-xl py-2 text-[12px] font-bold"
                  style={{
                    backgroundColor: seen ? "var(--cs-inset)" : "var(--cs-surface)",
                    border: `1.5px ${seen ? "solid var(--cs-border)" : `dashed ${stat.color}`}`,
                    color: seen ? "var(--cs-ink-soft)" : "var(--cs-ink)",
                  }}
                >
                  {seen ? (
                    <Check className="w-4 h-4" style={{ color: "var(--cs-mint)" }} />
                  ) : (
                    <Eye className="w-4 h-4" style={{ color: stat.color }} />
                  )}
                  {stat.label}
                </li>
              );
            })}
          </ul>
        </div>
      )}
      {hints.length > 0 && <HintList items={hints} />}
    </>
  );
}
