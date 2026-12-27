import { useId } from "react";
import { STATS, UAF_COLORS } from "../../lib/labels";
import { CAREER_TURNS } from "../../lib/turnCalendar";
import type { UafColor } from "../../types/studio";

export const STAT_PATHS = [
  "M2.5 10.8L8.6 3L8.05 7.45H13.5L7.25 13.2L7.85 9H2.5Z",
  "M8 13.5C8 13.5 2.9 10.15 2.9 6.45C2.9 4.75 4.15 3.55 5.65 3.55C6.65 3.55 7.5 4.15 8 5C8.5 4.15 9.35 3.55 10.35 3.55C11.85 3.55 13.1 4.75 13.1 6.45C13.1 10.15 8 13.5 8 13.5Z",
  "M2.4 6.7H4.4V9.3H2.4V6.7ZM11.6 6.7H13.6V9.3H11.6V6.7ZM4.9 5.1H6.65V10.9H4.9V5.1ZM9.35 5.1H11.1V10.9H9.35V5.1ZM6.65 7.25H9.35V8.75H6.65V7.25Z",
  "M8.5 1.9C8.9 4.45 6.6 5.65 6.18 7.35C5.86 8.65 6.76 9.58 7.4 9.7C7.1 8.8 7.9 7.8 8.72 7.38C8.95 8.58 10.35 9.2 10.35 10.82C10.35 12.22 9.1 13.55 7.4 13.55C5.2 13.55 3.75 11.82 3.75 9.7C3.75 6.38 6.5 4.55 8.5 1.9Z",
  "M8 2.3C5.55 2.3 3.75 4.12 3.75 6.45C3.75 8.08 4.68 9.42 6 10.12V11.35H10V10.12C11.32 9.42 12.25 8.08 12.25 6.45C12.25 4.12 10.45 2.3 8 2.3ZM6.35 12.45H9.65V13.65H6.35V12.45Z",
] as const;

/** Colored mark of one of the five stats. */
export function StatEmblem({ index, size = 22 }: { index: number; size?: number }) {
  const { color } = STATS[index];
  return (
    <span
      className="inline-flex shrink-0 items-center justify-center rounded-lg"
      style={{ width: size, height: size, backgroundColor: `${color}1f`, color, border: `1px solid ${color}42` }}
      aria-hidden="true"
    >
      <svg viewBox="0 0 16 16" fill="currentColor" style={{ width: size * 0.62, height: size * 0.62 }}>
        <path d={STAT_PATHS[index]} />
      </svg>
    </span>
  );
}

/** Cut gem in one of the three UAF colors. */
export function UafGem({ color, className = "w-4 h-4" }: { color: UafColor; className?: string }) {
  return (
    <svg viewBox="0 0 20 20" className={className} style={{ color: UAF_COLORS[color].cssVar }} aria-hidden="true">
      <polygon points="10,1.6 17.4,8.6 10,18.4 2.6,8.6" fill="currentColor" />
      <polygon points="10,1.6 17.4,8.6 10,9.8 2.6,8.6" fill="#fff" fillOpacity="0.35" />
      <polygon points="10,4.1 13.6,8.6 10,11.6 6.4,8.6" fill="#fff" fillOpacity="0.35" />
    </svg>
  );
}

const PHASES = [
  { label: "第一年", start: 1, end: 24 },
  { label: "第二年", start: 25, end: 48 },
  { label: "第三年", start: 49, end: 72 },
  { label: "决赛", start: 73, end: CAREER_TURNS },
];

/** How far the career is, on a race track. */
export function CareerTrack({ turn }: { turn: number }) {
  const at = ((turn - 0.5) / CAREER_TURNS) * 100;
  return (
    <div aria-hidden="true">
      <div className="relative pt-2 pb-1">
        <div className="cs-track h-2.5">
          <div className="h-full" style={{ width: `${at}%`, background: "var(--cs-silk-bar)" }} />
          {[24, 48, 72].map((mark) => (
            <span
              key={mark}
              className="absolute top-0 bottom-0 w-[1.5px]"
              style={{ left: `${(mark / CAREER_TURNS) * 100}%`, backgroundColor: "var(--cs-border-strong)" }}
            />
          ))}
        </div>
        <span
          className="absolute top-[3px] w-[18px] h-[18px] -translate-x-1/2 rounded-full"
          style={{
            left: `${at}%`,
            backgroundColor: "var(--cs-surface)",
            border: "5px solid var(--cs-primary)",
            boxShadow: "var(--cs-shadow-sm)",
          }}
        />
      </div>
      <div className="flex mt-1 text-[10.5px] font-semibold">
        {PHASES.map(({ label, start, end }) => (
          <span
            key={label}
            className="whitespace-nowrap"
            style={{
              width: `${((end - start + 1) / CAREER_TURNS) * 100}%`,
              color: turn >= start && turn <= end ? "var(--cs-primary-text)" : "var(--cs-ink-soft)",
            }}
          >
            {label}
          </span>
        ))}
      </div>
    </div>
  );
}

/** Drawn race course shown while there is no picture from the emulator. */
export function PaddockArt() {
  const turf = `paddock-${useId()}`;
  return (
    <svg viewBox="0 0 270 480" fill="none" className="w-full h-full" aria-hidden="true">
      <defs>
        <linearGradient id={turf} x1="0" y1="300" x2="0" y2="480" gradientUnits="userSpaceOnUse">
          <stop stopColor="var(--cs-mint)" stopOpacity="0.24" />
          <stop offset="1" stopColor="var(--cs-mint)" stopOpacity="0.08" />
        </linearGradient>
      </defs>
      <rect width="270" height="480" fill="var(--cs-surface-elevated)" />
      <path d="M-24 278C56 244 214 244 294 278" stroke="var(--cs-primary-border)" strokeDasharray="3 5" />
      <path d="M-16 352C68 308 188 304 286 364V490H-16Z" fill={`url(#${turf})`} />
      <path d="M-16 340C68 296 188 292 286 352" stroke="var(--cs-primary-border)" strokeWidth="1.5" />
      <path d="M-16 374C72 332 186 328 286 386" stroke="var(--cs-mint-border)" strokeWidth="1.8" strokeDasharray="8 6" />
      <path d="M-16 416C76 380 184 378 286 428" stroke="var(--cs-mint-border)" strokeWidth="1.2" />
      <circle cx="135" cy="190" r="74" stroke="var(--cs-primary-border)" strokeDasharray="4 5" />
      <circle cx="135" cy="190" r="50" stroke="var(--cs-mint-border)" />
      <path d="M52 86L54.4 93.6L62 96L54.4 98.4L52 106L49.6 98.4L42 96L49.6 93.6Z" fill="var(--cs-gold)" />
      <path d="M220 68L221.9 74.1L228 76L221.9 77.9L220 84L218.1 77.9L212 76L218.1 74.1Z" fill="var(--cs-primary)" />
      <path d="M230 142L231.4 146.6L236 148L231.4 149.4L230 154L228.6 149.4L224 148L228.6 146.6Z" fill="var(--cs-mint)" />
      <path d="M22 40V22H40M230 22H248V40" stroke="var(--cs-primary)" strokeWidth="2.2" strokeLinecap="round" />
      <path d="M22 440V458H40M230 458H248V440" stroke="var(--cs-mint)" strokeWidth="2.2" strokeLinecap="round" />
    </svg>
  );
}
