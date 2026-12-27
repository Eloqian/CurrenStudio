import { ArrowRight, Eye, Flame, Lock } from "lucide-react";
import { behindText } from "../../lib/followAdvice";
import { boardView, levelsView, type TileView } from "../../lib/followBoard";
import { CARD_TYPES, MOOD_LABELS, STATS, UAF_COLORS, UAF_COLOR_ORDER } from "../../lib/labels";
import { useStudioStore } from "../../store/useStudioStore";
import type { FollowAdvice, FollowTile, UafColor } from "../../types/studio";
import { UafGem } from "../icons/StudioIcons";

const RISKY = 20;
const DANGEROUS = 40;

const riskColor = (rate: number) =>
  rate >= DANGEROUS ? "var(--cs-danger-text)" : rate >= RISKY ? "var(--cs-gold-text)" : "var(--cs-ink-muted)";

/** Vitality now, and what the advised training leaves of it. */
export function FollowVitals({ after }: { after: number | null }) {
  const game = useStudioStore((s) => s.snapshot.game);
  const left = useStudioStore((s) => s.snapshot.uaf?.consultations_remaining ?? null);
  if (!game) return null;
  const vital = game.validity?.vital ? game.vital : null;
  const kept = vital === null ? 0 : Math.max(0, Math.min(vital, after ?? vital));
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 text-[12.5px]" style={{ color: "var(--cs-ink-muted)" }}>
      <span className="flex min-w-[150px] flex-1 items-center gap-2">
        体力
        <span className="flex h-2.5 flex-1 overflow-hidden rounded-full" style={{ backgroundColor: "var(--cs-border)" }} aria-hidden="true">
          <span style={{ width: `${kept}%`, backgroundColor: "var(--cs-mint)" }} />
          <span style={{ width: `${(vital ?? 0) - kept}%`, backgroundColor: "var(--cs-mint)", opacity: 0.35 }} />
        </span>
        <b className="tabular-nums" style={{ color: "var(--cs-ink)" }}>
          {vital ?? "—"}
          {vital !== null && after !== null && after !== vital && ` → ${after}`}
        </b>
      </span>
      <span>
        干劲 <b style={{ color: "var(--cs-ink)" }}>{(game.validity?.mood && MOOD_LABELS[game.mood]) || "—"}</b>
      </span>
      <span>
        技能点 <b className="tabular-nums" style={{ color: "var(--cs-ink)" }}>{game.validity?.skill_pt ? game.skill_pt : "—"}</b>
      </span>
      {left !== null && (
        <span>
          还能商量 <b className="tabular-nums" style={{ color: "var(--cs-ink)" }}>{left}</b> 次
        </span>
      )}
    </div>
  );
}

function Partners({ partners }: Pick<FollowTile, "partners">) {
  return (
    <span className="flex min-h-[18px] flex-wrap justify-center gap-[3px]">
      {partners.map((partner, i) => {
        const type = partner.card_type === null ? null : CARD_TYPES[partner.card_type];
        const color = type?.color ?? "var(--cs-ink-soft)";
        const facts = [type?.label ?? "其他人", partner.bond !== null && `羁绊 ${partner.bond}`, partner.friendship && "友情训练", partner.hint && "有技能提示"];
        return (
          <span
            key={i}
            title={facts.filter(Boolean).join("，")}
            className="relative inline-flex h-[18px] w-[18px] items-center justify-center rounded-full text-[10px] font-extrabold"
            style={
              partner.friendship
                ? { backgroundColor: color, color: "#fff", boxShadow: "0 0 0 1.5px var(--cs-gold)" }
                : { border: `1.5px solid ${color}`, color }
            }
          >
            {type?.label.slice(0, 1) ?? "·"}
            {partner.hint && (
              <span className="absolute -right-0.5 -top-0.5 h-[7px] w-[7px] rounded-full" style={{ backgroundColor: "var(--cs-danger)" }} />
            )}
          </span>
        );
      })}
    </span>
  );
}

function ColorBand({ tile, slot, level }: { tile: TileView; slot: number; level: number | null }) {
  const { color, after } = tile;
  const shown = after ?? color;
  const now = color ? UAF_COLORS[color].cssVar : "var(--cs-ink-soft)";
  return (
    <span
      className="flex flex-col items-center gap-0.5 px-0.5 py-1.5 text-white"
      style={{ background: after ? `linear-gradient(100deg, ${now} 46%, ${UAF_COLORS[after].cssVar} 54%)` : now, textShadow: "0 1px 2px rgba(0, 0, 0, 0.35)" }}
    >
      <span className={`flex items-center gap-0.5 whitespace-nowrap font-extrabold leading-none @lg:text-[13.5px] ${after ? "text-[11px]" : "text-[12.5px]"}`}>
        {after && color && (
          <>
            {UAF_COLORS[color].label}
            <ArrowRight className="h-2.5 w-2.5 shrink-0 @lg:h-3 @lg:w-3" aria-label="商量后变成" />
          </>
        )}
        {shown ? UAF_COLORS[shown].label : "—"}
      </span>
      <span className="text-[11px] leading-none opacity-90">
        <span className="hidden @lg:inline">{shown ? UAF_COLORS[shown].sports[slot] : ""} </span>
        {!after && level !== null && `${level} 级`}
      </span>
    </span>
  );
}

function Column({ tile, slot, level, vital, best }: { tile: TileView; slot: number; level: number | null; vital: number | null; best: boolean }) {
  const stat = STATS[slot]!;
  const friendship = tile.partners.some((partner) => partner.friendship);
  const fail = tile.failure_rate;
  const muted = { color: "var(--cs-ink-muted)" };
  return (
    <li
      className="relative flex flex-col overflow-hidden rounded-xl text-center"
      aria-label={`${stat.label}${tile.picked ? "，建议练这个" : ""}`}
      style={{
        backgroundColor: tile.picked ? "var(--cs-primary-soft)" : "var(--cs-surface)",
        boxShadow: tile.picked ? "0 0 0 2.5px var(--cs-primary), var(--cs-shadow)" : "0 0 0 1px var(--cs-border)",
        opacity: tile.open ? 1 : 0.5,
      }}
    >
      <ColorBand tile={tile} slot={slot} level={level} />
      <span className="flex flex-1 flex-col items-center gap-1 px-1 pb-2 pt-1.5">
        <b className="text-[14px] leading-tight" style={{ color: tile.picked ? "var(--cs-primary-text)" : "var(--cs-ink)" }}>
          {stat.label}
        </b>
        {!tile.open ? (
          <span className="my-auto flex flex-col items-center gap-1 text-[11.5px]" style={muted}>
            <Lock className="h-4 w-4" />
            不能选
          </span>
        ) : !tile.seen ? (
          <span className="my-auto flex flex-col items-center gap-1 text-[11.5px]" style={muted}>
            <Eye className="h-4 w-4" />
            还没看
          </span>
        ) : (
          <>
            <span className="cs-bib-num text-[22px] @lg:text-[26px]" style={{ color: "var(--cs-ink)" }}>
              +{tile.total}
              {best && (
                <span className="text-[12px]" style={{ color: "var(--cs-gold)" }} title="五维加得最多">
                  ★
                </span>
              )}
            </span>
            <span className="flex flex-wrap justify-center gap-x-1.5 text-[11px] font-bold tabular-nums leading-snug">
              {tile.gains.map((gain, i) =>
                gain ? (
                  <span key={STATS[i]!.key} style={{ color: STATS[i]!.color }}>
                    {STATS[i]!.short}
                    {gain}
                  </span>
                ) : null,
              )}
              {tile.skill_points !== null && <span style={muted}>技{tile.skill_points}</span>}
            </span>
            <Partners partners={tile.partners} />
            {friendship && (
              <span className="rounded-full px-1.5 text-[10.5px] font-extrabold" style={{ backgroundColor: "var(--cs-gold-soft)", color: "var(--cs-gold-text)" }}>
                友情训练
              </span>
            )}
            <span className="mt-auto flex flex-col gap-0.5 text-[11.5px] tabular-nums leading-snug" style={muted}>
              <span style={{ color: fail === null ? undefined : riskColor(fail), fontWeight: fail !== null && fail >= RISKY ? 800 : 500 }}>
                失败 {fail ?? "—"}%
              </span>
              {vital !== null && tile.vitality !== null && <span>练后体力 {Math.max(0, Math.min(100, vital + tile.vitality))}</span>}
              {tile.linkedLevels !== null && !tile.after && (
                <span className="flex items-center justify-center gap-0.5" title={`${tile.linked} 项同色一起升级`}>
                  共升 {tile.linkedLevels} 级
                  {tile.startsHeat && <Flame className="h-3.5 w-3.5" style={{ color: "var(--cs-danger)" }} aria-label="会进入热血" />}
                </span>
              )}
            </span>
          </>
        )}
      </span>
      {tile.picked ? (
        <span className="py-1 text-[11.5px] font-bold text-white" style={{ backgroundColor: "var(--cs-primary-deep)" }}>
          建议
        </span>
      ) : (
        tile.behind !== null && (
          <span className="py-1 text-[11.5px] font-bold tabular-nums" style={{ backgroundColor: "var(--cs-inset)", ...muted }}>
            {behindText(tile.behind)}
          </span>
        )
      )}
    </li>
  );
}

/** The five trainings as they stand on the training page, with the advised one marked. */
export function FollowBoard({ board, advice }: { board: readonly FollowTile[]; advice: FollowAdvice | null }) {
  const uaf = useStudioStore((s) => s.snapshot.uaf);
  const game = useStudioStore((s) => s.snapshot.game);
  const tiles = boardView(board, advice, uaf?.color_totals ?? []);
  const most = Math.max(0, ...tiles.filter((tile) => tile.open).map((tile) => tile.total ?? 0));
  const vital = game?.validity?.vital ? game.vital : null;
  const levelOf = (color: UafColor | null, slot: number) =>
    color === null ? null : (uaf?.sport_levels[UAF_COLOR_ORDER.indexOf(color) * 5 + slot] ?? null);
  return (
    <ol className="grid grid-cols-5 gap-1.5 @lg:gap-2.5" aria-label="五项训练">
      {tiles.map((tile, slot) => (
        <Column
          key={STATS[slot]!.key}
          tile={tile}
          slot={slot}
          level={levelOf(tile.color, slot)}
          vital={vital}
          best={most > 0 && tile.open && tile.total === most}
        />
      ))}
    </ol>
  );
}

/** The level of all fifteen sports. Those still short of the next tournament stand out. */
export function FollowLevels({ turn }: { turn: number }) {
  const uaf = useStudioStore((s) => s.snapshot.uaf);
  if (!uaf) return null;
  const { next, colors } = levelsView(turn, uaf);
  const muted = { color: "var(--cs-ink-muted)" };
  return (
    <section className="cs-inset flex flex-col gap-2.5 px-3 py-3 text-[12px]" style={muted}>
      <h4 className="flex flex-wrap items-baseline justify-between gap-x-3">
        <b className="text-[13px]" style={{ color: "var(--cs-ink)" }}>
          {next ? `第 ${next.number} 次大会${next.turnsLeft === 0 ? "就在这回合" : `还有 ${next.turnsLeft} 回合`}` : "项目等级"}
        </b>
        {next && (
          <span>
            每项要 {next.level} 级，达标{" "}
            <b className="tabular-nums" style={{ color: next.reached === 15 ? "var(--cs-mint-text)" : "var(--cs-ink)" }}>
              {next.reached}/15
            </b>
          </span>
        )}
      </h4>
      <div className="grid grid-cols-[minmax(5.4rem,1.5fr)_repeat(5,minmax(0,1fr))] items-center gap-x-1.5 gap-y-2" role="table" aria-label="各项目等级">
        <div className="contents text-center text-[11px]" role="row">
          <span role="columnheader" aria-label="种类" />
          {STATS.map((stat) => (
            <b key={stat.key} role="columnheader" style={{ color: stat.color }}>
              {stat.label}
            </b>
          ))}
        </div>
        {colors.map(({ color, total, toHeat, levels }) => {
          const { label, cssVar, sports } = UAF_COLORS[color];
          return (
            <div key={color} className="contents" role="row">
              <span className="flex flex-col leading-tight" role="rowheader">
                <span className="flex items-center gap-1 text-[13px] font-extrabold" style={{ color: "var(--cs-ink)" }}>
                  <UafGem color={color} />
                  {label}
                  <span className="tabular-nums">{total ?? "—"}</span>
                </span>
                {toHeat !== null && <span className="text-[11px]">差 {toHeat} 级热血</span>}
              </span>
              {levels.map((level, i) => {
                const short = next !== null && level !== null && level < next.level;
                return (
                  <span
                    key={i}
                    role="cell"
                    title={`${sports[i]} ${level === null ? "还没看到" : `${level} 级`}${short ? "，没达标" : ""}`}
                    className="flex h-8 items-center justify-center rounded-lg text-[14px] font-extrabold tabular-nums"
                    style={
                      short
                        ? { color: "var(--cs-danger-text)", backgroundColor: "var(--cs-surface)", boxShadow: "inset 0 0 0 1.5px var(--cs-danger)" }
                        : { color: level === null ? "var(--cs-ink-muted)" : "var(--cs-ink)", backgroundColor: `color-mix(in srgb, ${cssVar} 18%, var(--cs-surface))` }
                    }
                  >
                    {level ?? "—"}
                  </span>
                );
              })}
            </div>
          );
        })}
      </div>
    </section>
  );
}
