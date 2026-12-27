import { X } from "lucide-react";
import { turnLabel } from "../../lib/turnCalendar";
import type { AppConfig } from "../../types/studio";
import { ChoicePills, NumberField } from "../ui/Primitives";

type SkillPrefs = AppConfig["skill_prefs"];

/** The first turns after the two inheritances. */
const INHERITED = [31, 55];
const NOTES: Record<number, string> = { 31: "第一次继承后", 55: "第二次继承后" };
/** From the debut to the end of the third year. */
const DATES = Array.from({ length: 59 }, (_, i) => i + 14);
const DEFAULT_POINTS = 600;

/** When the script opens the skill list during a career: on dates, or at a number of points. */
export function SkillWhen({ prefs, onChange }: { prefs: SkillPrefs; onChange: (change: Partial<SkillPrefs>) => void }) {
  const timing = prefs.buy_timing ?? "after_inheritance";
  const dates = timing === "chosen_turns" ? prefs.mid_run_buy_turns : INHERITED;
  const setDates = (turns: number[]) => onChange({ buy_timing: "chosen_turns", mid_run_buy_turns: turns.sort((a, b) => a - b) });
  return (
    <div className="flex flex-wrap items-center gap-2 text-[12.5px]">
      <ChoicePills
        label="什么时候买"
        value={timing === "before_races" ? "points" : "dates"}
        options={[
          { value: "dates", label: "到日期买" },
          { value: "points", label: "攒够点数买" },
        ]}
        onChange={(way) =>
          way === "points"
            ? onChange({ buy_timing: "before_races", pre_race_min_sp: prefs.pre_race_min_sp ?? DEFAULT_POINTS })
            : onChange(prefs.mid_run_buy_turns.length ? { buy_timing: "chosen_turns" } : { buy_timing: "after_inheritance" })
        }
      />
      {timing === "before_races" ? (
        <span className="inline-flex items-center gap-2">
          技能点到
          <NumberField
            label="技能点到多少就买"
            value={prefs.pre_race_min_sp ?? 0}
            min={0}
            max={9999}
            className="w-[76px]"
            onCommit={(pre_race_min_sp) => onChange({ pre_race_min_sp })}
          />
          就在下一场比赛前买。自己选的比赛之间至少隔
          <NumberField
            label="自己选的比赛之间至少隔几回合"
            value={prefs.pre_race_spacing_turns}
            min={0}
            max={78}
            className="w-[56px]"
            onCommit={(pre_race_spacing_turns) => onChange({ pre_race_spacing_turns })}
          />
          回合（2 回合是一个月），养成目标的比赛前总会去买
        </span>
      ) : (
        <>
          {dates.map((turn) => (
            <span key={turn} className="cs-inset inline-flex items-center gap-1 py-1 pl-2.5 pr-1 font-semibold">
              {turnLabel(turn)}
              {NOTES[turn] && (
                <span className="text-[11.5px] font-normal" style={{ color: "var(--cs-ink-muted)" }}>
                  {NOTES[turn]}
                </span>
              )}
              <button
                type="button"
                onClick={() => setDates(dates.filter((old) => old !== turn))}
                className="cs-btn cs-btn-ghost p-0.5"
                aria-label={`不在${turnLabel(turn)}买`}
              >
                <X className="w-3 h-3" />
              </button>
            </span>
          ))}
          <select
            value=""
            onChange={(e) => setDates([...dates, Number(e.target.value)])}
            className="cs-select py-1 text-[12px]"
            aria-label="加一个日期"
          >
            <option value="">＋ 加日期</option>
            {DATES.filter((turn) => !dates.includes(turn)).map((turn) => (
              <option key={turn} value={turn}>
                {turnLabel(turn)}
                {NOTES[turn] ? `（${NOTES[turn]}）` : ""}
              </option>
            ))}
          </select>
          {dates.length === 0 && <span style={{ color: "var(--cs-gold-text)" }}>没有日期，养成途中不买，全留到结束后</span>}
        </>
      )}
    </div>
  );
}
