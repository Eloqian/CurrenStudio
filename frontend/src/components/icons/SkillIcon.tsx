import type { ReactNode } from "react";
import { SKILL_COLORS } from "../../lib/skillRanks";
import { usePicture } from "../../lib/usePicture";
import type { SkillColor, SkillEffect } from "../../types/studio";
import { STAT_PATHS } from "./StudioIcons";

const HEART = "M8 13.7C8 13.7 2.3 10.1 2.3 6.1C2.3 4.2 3.7 2.9 5.4 2.9C6.5 2.9 7.5 3.5 8 4.4C8.5 3.5 9.5 2.9 10.6 2.9C12.3 2.9 13.7 4.2 13.7 6.1C13.7 10.1 8 13.7 8 13.7Z";
const EYE = "M1.4 8C2.9 5.2 5.2 3.7 8 3.7C10.8 3.7 13.1 5.2 14.6 8C13.1 10.8 10.8 12.3 8 12.3C5.2 12.3 2.9 10.8 1.4 8ZM8 5.5A2.5 2.5 0 1 0 8 10.5A2.5 2.5 0 1 0 8 5.5Z";
const stat = (index: number) => <path d={STAT_PATHS[index]} />;
const lines = (d: string) => <path d={d} fill="none" stroke="currentColor" strokeWidth={2.1} strokeLinecap="round" strokeLinejoin="round" />;
/** The part cut out of a filled shape shows the tile. */
const cut = (d: string) => <path d={d} fill="none" stroke="var(--tile)" strokeWidth={1.9} strokeLinecap="round" />;
const star = <path d="M8 1.7L9.9 5.8L14.4 6.3L11 9.3L12 13.8L8 11.5L4 13.8L5 9.3L1.6 6.3L6.1 5.8Z" />;

/** Drawn for this project, for players without the pictures of the game: those are not shipped. */
const GLYPHS: Record<SkillEffect, ReactNode> = {
  stat_speed: stat(0),
  stat_stamina: stat(1),
  stat_power: stat(2),
  stat_guts: stat(3),
  stat_wit: stat(4),
  stats: <path d="M8 1.6L9.5 6.5L14.4 8L9.5 9.5L8 14.4L6.5 9.5L1.6 8L6.5 6.5Z" />,
  speed: lines("M3 3.8L7.2 8L3 12.2M8.6 3.8L12.8 8L8.6 12.2"),
  recovery: <><path d={HEART} />{cut("M8 5.6V10.2M5.7 7.9H10.3")}</>,
  acceleration: <>{lines("M2 5.2H5.2M1.6 8H6.2M2 10.8H5.2")}<path d="M8 3.1L14.6 8L8 12.9Z" /></>,
  lane: lines("M2.6 5.2H12.6L10 2.6M13.4 10.8H3.4L6 13.4"),
  start: <>{lines("M4 2.6V13.8")}<path d="M4.6 2.6H13.4L11 5.7L13.4 8.8H4.6Z" /></>,
  vision: <path d={EYE} fillRule="evenodd" />,
  slow: lines("M3.8 3L8 7.2L12.2 3M3.8 8.6L8 12.8L12.2 8.6"),
  no_acceleration: <><path d="M2.6 3.1L9.2 8L2.6 12.9Z" />{lines("M12.6 3.2V12.8")}</>,
  restless: <>{lines("M5.2 2.8V8.6M10.8 2.8V8.6")}<circle cx={5.2} cy={12.5} r={1.35} /><circle cx={10.8} cy={12.5} r={1.35} /></>,
  drain: <><path d={HEART} />{cut("M5.6 7.8H10.4")}</>,
  blind: <><path d={EYE} fillRule="evenodd" />{cut("M2.8 14.4L13.2 1.6")}{lines("M3.2 12.8L12.4 3")}</>,
  special: star,
};

type Look = { color: SkillColor; effect?: SkillEffect; size: number };

/** The picture of the game, or a drawn one. Without an effect and an icon it stands for the color. */
export function SkillIcon({ icon, ...look }: Look & { icon?: number }) {
  const picture = usePicture(`skill-icon/${icon ?? SKILL_COLORS[look.color].picture}`);
  if (!picture) return <DrawnIcon {...look} />;
  return <img src={picture} alt="" draggable={false} className="shrink-0" style={{ width: look.size, height: look.size }} />;
}

/** A tile in the color of the skill with what it does. Gold skills have a gold frame. */
function DrawnIcon({ color, effect, size }: Look) {
  const { icon, gold } = SKILL_COLORS[color];
  const frame = gold ? Math.max(1.5, size * 0.1) : 0;
  return (
    <span
      aria-hidden
      className="inline-flex shrink-0"
      style={{
        width: size,
        height: size,
        padding: frame,
        borderRadius: size * 0.28,
        background: gold ? "linear-gradient(145deg, #ffe88f 0%, #f3bd35 55%, #d4931a 100%)" : undefined,
        boxShadow: gold ? "0 0 0 1px #b57f12" : `0 0 0 1px color-mix(in srgb, ${icon} 70%, #000)`,
      }}
    >
      <span
        className="flex h-full w-full items-center justify-center text-white"
        style={{
          ["--tile" as string]: icon,
          borderRadius: size * 0.28 - frame * 0.8,
          background: `linear-gradient(160deg, color-mix(in srgb, ${icon} 72%, #fff) 0%, ${icon} 48%, color-mix(in srgb, ${icon} 84%, #000) 100%)`,
        }}
      >
        {effect && (
          <svg viewBox="0 0 16 16" fill="currentColor" style={{ width: "80%", height: "80%", filter: "drop-shadow(0 0.5px 0.5px rgba(0,0,0,0.35))" }}>
            {GLYPHS[effect]}
          </svg>
        )}
      </span>
    </span>
  );
}
