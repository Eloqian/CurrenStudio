import { HeartPulse, Smile, Sparkles } from "lucide-react";
import { statRank } from "../../lib/formatters";
import { MOOD_LABELS, STATS, UAF_COLORS, UAF_COLOR_ORDER } from "../../lib/labels";
import { turnLabel } from "../../lib/turnCalendar";
import { useCatalogItems } from "../../lib/useCatalog";
import { useStudioStore } from "../../store/useStudioStore";
import type { UafTurnState } from "../../types/studio";
import { StatEmblem, UafGem } from "../icons/StudioIcons";
import { Badge, Card, SectionTitle, StatRankSeal } from "../ui/Primitives";
import { LuckRibbon } from "./LuckRibbon";
import { CatalogArt } from "../ui/CatalogArt";

function Reading({ icon: Icon, color, label, value }: { icon: typeof Smile; color: string; label: string; value: string }) {
  return (
    <div className="text-right">
      <div className="flex items-center justify-end gap-1 text-[11.5px]" style={{ color: "var(--cs-ink-muted)" }}>
        <Icon className="w-3.5 h-3.5" style={{ color }} />
        {label}
      </div>
      <div className="cs-bib-num text-[20px] mt-1" style={{ color: "var(--cs-ink)" }}>
        {value}
      </div>
    </div>
  );
}

/** Levels of the 15 sports, and which ones this turn's trainings belong to. */
function SportsPanel({ uaf }: { uaf: UafTurnState }) {
  const highest = Math.max(1, ...uaf.sport_levels.map((level) => level ?? 0));
  return (
    <div className="grid md:grid-cols-3 gap-3">
      {UAF_COLOR_ORDER.map((color, c) => {
        const { label, cssVar, sports } = UAF_COLORS[color];
        return (
          <section key={color} className="cs-inset overflow-hidden" style={{ borderTop: `3px solid ${cssVar}` }}>
            <h4 className="flex items-center gap-2 px-3 pt-2.5 pb-2 text-[13px] font-extrabold" style={{ color: "var(--cs-ink)" }}>
              <UafGem color={color} className="w-5 h-5" />
              {label}
              <span className="cs-bib-num ml-auto text-[16px]">{uaf.color_totals[c] ?? "—"}</span>
            </h4>
            <ul className="px-3 pb-3 flex flex-col gap-1.5 text-[11.5px]">
              {sports.map((sport, i) => {
                const level = uaf.sport_levels[c * 5 + i];
                const now = uaf.training_colors[i] === color;
                return (
                  <li key={sport} className="flex items-center gap-2" style={{ color: "var(--cs-ink-muted)" }}>
                    <span className="w-[62px] truncate" style={now ? { color: "var(--cs-ink)", fontWeight: 700 } : undefined}>
                      {sport}
                    </span>
                    <span className="h-1.5 flex-1 rounded-full overflow-hidden" style={{ backgroundColor: "var(--cs-border)" }}>
                      <span
                        className="block h-full rounded-full"
                        style={{ width: `${((level ?? 0) / highest) * 100}%`, backgroundColor: cssVar, opacity: now ? 1 : 0.55 }}
                      />
                    </span>
                    <strong className="w-5 text-right tabular-nums">{level ?? "—"}</strong>
                  </li>
                );
              })}
            </ul>
          </section>
        );
      })}
    </div>
  );
}

/** Current career as last read from the screen. Unread values show a dash. While following, the advice shows the rest. */
export function CareerCard({ compact = false }: { compact?: boolean }) {
  const luck = useStudioStore((s) => s.snapshot.career.luck);
  const following = useStudioStore((s) => !!s.snapshot.follow);
  const game = useStudioStore((s) => s.snapshot.game);
  const uaf = useStudioStore((s) => s.snapshot.uaf);
  const targets = useStudioStore((s) => s.config.training.groups[0]?.targets);
  // With the lineup of the game, nobody has checked who is trained.
  const traineeId = useStudioStore((s) => (s.config.prep.preserve_current_parents_and_deck ? null : s.config.prep.trainee_id));
  const trainee = useCatalogItems("trainees", traineeId === null ? [] : [traineeId])(traineeId ?? 0);
  if (!game) return null;
  const seen = game.validity;
  const name = trainee?.character_name ?? trainee?.name;

  return (
    <Card className="p-5 flex flex-col gap-4">
      {compact ? <SectionTitle title="五维和目标" /> : <div className="flex flex-wrap items-center gap-3">
        {trainee && <CatalogArt kind="trainees" item={trainee} className="w-[52px]" />}
        <div className="min-w-0 mr-auto">
          <h3 className="text-[17px] font-extrabold" style={{ color: "var(--cs-ink)" }}>
            {name ?? "这一局"}
            {seen?.illness && game.has_illness && (
              <Badge tone="danger" className="ml-2 align-middle">
                生病了
              </Badge>
            )}
          </h3>
          <p className="text-[12.5px] mt-0.5" style={{ color: "var(--cs-ink-muted)" }}>
            {seen?.turn ? <>{turnLabel(game.turn)} · 第 {game.turn} / {game.max_turn} 回合</> : "还没看到日期"}
          </p>
        </div>
        <div className="flex gap-6">
          <Reading icon={HeartPulse} color="var(--cs-mint)" label="体力" value={seen?.vital ? String(game.vital) : "—"} />
          <Reading icon={Smile} color="var(--cs-primary)" label="干劲" value={(seen?.mood && MOOD_LABELS[game.mood]) || "—"} />
          <Reading icon={Sparkles} color="var(--cs-gold)" label="技能点" value={seen?.skill_pt ? String(game.skill_pt) : "—"} />
        </div>
      </div>}

      {(seen?.turn || (following && luck.length > 0)) &&
        <LuckRibbon points={luck} follow={following} turn={seen?.turn ? game.turn : undefined} />}

      <div className="grid grid-cols-2 sm:grid-cols-5 gap-2.5">
        {STATS.map((stat, i) => {
          const value = seen?.five_status[i] ? game.five_status[i] : null;
          const target = targets?.[i] ?? 0;
          return (
            <div
              key={stat.key}
              className="cs-inset px-2.5 py-2.5 flex flex-col gap-2 min-w-0"
              style={{ borderTop: `3px solid ${stat.color}` }}
            >
              <div className="flex items-center gap-1 whitespace-nowrap text-[12px] font-bold" style={{ color: "var(--cs-ink-muted)" }}>
                <StatEmblem index={i} size={18} />
                {stat.label}
                {value !== null && (
                  <span className="ml-auto">
                    <StatRankSeal rank={statRank(value)} />
                  </span>
                )}
              </div>
              <div className="cs-bib-num text-[25px]" style={{ color: "var(--cs-ink)" }}>
                {value ?? "—"}
              </div>
              {target > 0 && (
                <div className="h-1.5 rounded-full overflow-hidden" style={{ backgroundColor: "var(--cs-border)" }} aria-hidden="true">
                  <div
                    className="h-full rounded-full"
                    style={{
                      width: `${value === null ? 0 : Math.min(100, (value / target) * 100)}%`,
                      backgroundColor: stat.color,
                    }}
                  />
                </div>
              )}
              <div className="flex justify-between text-[11px] tabular-nums" style={{ color: "var(--cs-ink-soft)" }}>
                <span>{target > 0 ? `目标 ${target}` : "没有目标"}</span>
                {target > 0 && value !== null && <span>{value >= target ? "达到了" : `差 ${target - value}`}</span>}
              </div>
            </div>
          );
        })}
      </div>

      {!compact && uaf && (
        <>
          <SportsPanel uaf={uaf} />
          <p className="text-[11.5px]" style={{ color: "var(--cs-ink-muted)" }}>
            加粗的是这回合五项训练对应的项目
          </p>
        </>
      )}
    </Card>
  );
}
