import { CalendarDays, Repeat2, UserRound } from "lucide-react";
import { statRank } from "../../lib/formatters";
import { STATS } from "../../lib/labels";
import { useCatalogItems } from "../../lib/useCatalog";
import { useStudioStore, type CultivationSection } from "../../store/useStudioStore";
import { CatalogArt } from "../ui/CatalogArt";
import { StatRankSeal } from "../ui/Primitives";
import { POLICIES } from "./TrainerCard";

/** The current plan at a glance. Every part opens the page where it is set. */
export function PlanStrip() {
  const { prep, training, races, policy, parity } = useStudioStore((s) => s.config);
  const openTab = useStudioStore((s) => s.openTab);
  const trainee = useCatalogItems("trainees", prep.trainee_id === null ? [] : [prep.trainee_id])(prep.trainee_id ?? 0);
  const borrowed = useCatalogItems("supports", prep.borrow_card_id === null ? [] : [prep.borrow_card_id])(
    prep.borrow_card_id ?? 0,
  );
  const go = (section: CultivationSection) => () => openTab("cultivation", section);
  const keep = prep.preserve_current_parents_and_deck;
  const raceCount = Object.keys(races.target_races_by_turn).length;
  const ownRaces = races.enable_optional_g1 || races.enable_fan_farming;
  const shown = keep ? undefined : trainee;
  const part = "flex items-center gap-3 rounded-xl px-2 py-1 text-left cursor-pointer hover:bg-[var(--cs-inset-hover)]";

  return (
    <section className="cs-card cs-card-hero cs-silk px-3 py-3 flex flex-wrap items-center gap-x-5 gap-y-2" aria-label="当前计划">
      <button type="button" onClick={go("team")} className={`${part} min-w-0`}>
        {shown ? (
          <CatalogArt kind="trainees" item={shown} className="w-[48px]" />
        ) : (
          <span className="cs-inset inline-flex w-[42px] h-[42px] items-center justify-center">
            <UserRound className="w-5 h-5" style={{ color: "var(--cs-ink-soft)" }} />
          </span>
        )}
        {borrowed && <CatalogArt kind="supports" item={borrowed} bare className="w-[36px]" />}
        <span className="min-w-0">
          <span className="block truncate max-w-[190px] text-[14px] font-extrabold" style={{ color: "var(--cs-ink)" }}>
            {keep || prep.trainee_id === null ? "用游戏里现在的角色" : shown ? (shown.character_name ?? shown.name) : `编号 ${prep.trainee_id}`}
          </span>
          <span className="block truncate max-w-[190px] text-[11.5px]" style={{ color: "var(--cs-ink-muted)" }}>
            {keep ? "种马和卡组也不改" : borrowed ? `借 ${borrowed.character_name ?? borrowed.name}` : "借卡不指定"}
          </span>
        </span>
      </button>
      {parity.official_auto ? (
        <button type="button" onClick={go("team")} className={`${part} text-[12.5px] font-bold`}>
          游戏自主训练 · {POLICIES.find(({ value }) => value === parity.official.policy)?.label}
        </button>
      ) : <button type="button" onClick={go("targets")} className={`${part} flex-wrap gap-1.5`}>
        {STATS.map((stat, i) => {
          const target = training.groups[0]?.targets[i] ?? 0;
          return (
            <span
              key={stat.key}
              className="inline-flex items-center gap-1.5 rounded-lg px-2 py-1"
              style={{ backgroundColor: "var(--cs-surface)", border: "1px solid var(--cs-border)" }}
            >
              <span className="text-[11px] font-bold" style={{ color: stat.color }}>
                {stat.short}
              </span>
              <span className="cs-bib-num text-[13px]" style={{ color: "var(--cs-ink)" }}>
                {target || "—"}
              </span>
              {target > 0 && <StatRankSeal rank={statRank(target)} />}
            </span>
          );
        })}
      </button>}
      <span className="ml-auto flex items-center gap-1 text-[12.5px] font-bold" style={{ color: "var(--cs-ink)" }}>
        {!parity.official_auto && <button type="button" onClick={go("races")} className={part}>
          <CalendarDays className="w-4 h-4" style={{ color: "var(--cs-gold-text)" }} />
          {raceCount > 0 ? `赛程 ${raceCount} 场` : ownRaces ? "自动选比赛" : "只跑目标赛"}
        </button>}
        <button type="button" onClick={go("team")} className={part}>
          <Repeat2 className="w-4 h-4" style={{ color: "var(--cs-mint-text)" }} />
          连续 {policy.max_runs} 局
        </button>
      </span>
    </section>
  );
}
