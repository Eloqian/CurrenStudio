import { memo, useEffect, useId, useRef, useState } from "react";
import { curve, forecastAxis, formatScore, luckAt, segments, signed } from "../../lib/careerReport";
import { describeLuckGap } from "../../lib/messages";
import { CAREER_TURNS, turnLabel } from "../../lib/turnCalendar";
import type { LuckPoint } from "../../types/studio";

const YEARS = [
  [1, 24.5, "第一年"], [24.5, 48.5, "第二年"], [48.5, 72.5, "第三年"], [72.5, 78, "决赛"],
] as const;

type Props = {
  points: LuckPoint[];
  projected?: boolean;
  mode?: "normal" | "mini" | "details";
  recent?: boolean;
  focusTurn?: number;
};

/** Forecasts connect real samples. Only luck needs proof of an action between them. */
function Plot({ points, projected = false, mode = "normal", recent = false, focusTurn }: Props) {
  const id = useId().replaceAll(":", "");
  const ref = useRef<HTMLDivElement>(null);
  const [width, resize] = useState(0);
  const [turn, select] = useState<number>();
  const mini = mode === "mini";
  const big = mode === "details";
  useEffect(() => {
    const observer = new ResizeObserver(([e]) => resize(Math.floor(e.contentRect.width)));
    observer.observe(ref.current!);
    return () => observer.disconnect();
  }, []);
  useEffect(() => select(focusTurn), [focusTurn, recent]);

  const end = points.at(-1)!.turn;
  const left = recent ? Math.max(1, end - 11) : 1;
  const right = recent ? Math.max(2, end) : CAREER_TURNS;
  const start = points.findIndex((p) => p.turn >= left);
  const shown = points.slice(start);
  const first = shown[0].turn;
  // A gap can straddle the left edge of the 12-turn view.
  const clipped = !projected && first > left && !shown[0].joined ? points[start - 1] : undefined;
  const tall = mini ? 38 : big ? 222 : 139;
  const y0 = mini ? 5 : 13;
  const floor = tall - (mini ? 5 : 23);
  const x0 = mini ? 4 : projected ? 49 : width < 400 ? 34 : 43;
  const x1 = Math.max(x0 + 1, width - (mini ? 6 : 13));
  const x = (t: number) => x0 + (t - left) * (x1 - x0) / (right - left);
  const unit = mini ? 1 : big ? 200 : 250;
  const value = (p: LuckPoint) => projected ? p.projected_score! : p.total;
  const format = projected ? formatScore : signed;
  const values = shown.map(value);
  const bound = (v: number) => Math.max(1, Math.ceil(v / unit)) * unit;
  const axis = projected ? forecastAxis(values) : [bound(Math.max(...values)), 0, -bound(-Math.min(...values))];
  const y = (n: number) => y0 + (axis[0] - n) * (floor - y0) / (axis[0] - axis[2]);
  const zero = projected ? floor : y(0);
  const pos = "var(--luck-high)";
  const neg = "var(--luck-low)";
  const ink = (p: LuckPoint) => projected || p.total >= 0 ? pos : neg;
  const label = projected ? "预计" : "累计";
  const at = shown.findIndex((p) => p.turn === turn);
  const active = at < 0 ? undefined : shown[at];
  const current = active ?? shown.at(-1)!;
  const prev = points[points.indexOf(current) - 1];
  const gap = !projected && prev && !current.joined;
  const reason = gap || (projected && current.gap === "skill_points") ? describeLuckGap(current.gap) : undefined;
  const gapNote = "该段未计入胡度";
  const last = shown.at(-1)!;
  const nearest = (clientX: number) => {
    const px = clientX - ref.current!.getBoundingClientRect().left;
    if (px < (clipped ? x0 : x(first)) - 5 || px > x(end) + 5) return select(undefined);
    select(luckAt(shown, left + (px - x0) * (right - left) / (x1 - x0), projected)?.turn);
  };
  const side = x(current.turn) > width / 2;
  const tooltipX = Math.max(0, Math.min(width - 194, x(current.turn) + (width < 430 ? -97 : side ? -207 : 13)));
  const tipHeight = reason ? 86 : 64;
  const tipY = y(value(current));
  const tooltipY = width < 430
    ? tipY > tall / 2 ? Math.max(0, tipY - tipHeight - 10) : Math.min(tall - tipHeight, tipY + 10)
    : Math.max(0, Math.min(floor - tipHeight, tipY - tipHeight / 2));
  const ticks = recent ? [...new Set([left, Math.round((left + right) / 2), right])] : [];
  return (
    <div className={`cs-luck-plot ${mini ? "mini" : ""}`} ref={ref} style={{ height: tall }}
      aria-hidden={mini || undefined} role={mini ? undefined : "slider"} tabIndex={mini ? undefined : 0}
      aria-label="胡度走势，用左右方向键查看记录" aria-valuemin={first} aria-valuemax={end}
      aria-valuenow={current.turn} aria-valuetext={`第 ${current.turn} 回合，${label} ${format(value(current))}${gap ? "，" + gapNote : ""}${reason ? "，" + reason : ""}`}
      onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); nearest(e.clientX); }}
      onPointerMove={(e) => { if (e.pointerType === "mouse" || e.currentTarget.hasPointerCapture(e.pointerId)) nearest(e.clientX); }}
      onPointerLeave={(e) => { if (e.pointerType === "mouse") select(undefined); }}
      onPointerCancel={() => select(undefined)} onBlur={() => select(undefined)}
      onKeyDown={(e) => {
        const i = at < 0 ? shown.length - 1 : at;
        if (e.key === "Escape" && active) { e.preventDefault(); select(undefined); return; }
        const keys: Record<string, number> = { ArrowLeft: i-1, ArrowDown: i-1, ArrowUp: i+1, ArrowRight: i+1, Home: 0, End: shown.length-1 };
        if (keys[e.key] === undefined) return;
        e.preventDefault();
        select(shown[Math.min(shown.length - 1, Math.max(0, keys[e.key]))].turn);
      }}>
      {width > 0 && <svg width={width} height={tall} aria-hidden="true">
        <defs>
          {[pos, neg].map((color, k) => <g key={color}>
            <clipPath id={`${id}-clip${k}`}><rect y={k ? zero : 0} width={width} height={k ? floor - zero + 3 : zero} /></clipPath>
            <linearGradient id={`${id}-fill${k}`} gradientUnits="userSpaceOnUse" x1="0" x2="0" y1={k ? floor : y0} y2={zero}>
              <stop stopColor={color} stopOpacity=".25" /><stop offset="1" stopColor={color} stopOpacity=".03" />
            </linearGradient>
          </g>)}
          <pattern id={`${id}-gap`} width="8" height="8" patternUnits="userSpaceOnUse">
            <path d="M-1 1L1-1M0 8L8 0M7 9L9 7" stroke="currentColor" strokeOpacity=".15" />
          </pattern>
          <pattern id={`${id}-flag`} width="6" height="6" patternUnits="userSpaceOnUse">
            <path fill="currentColor" opacity=".2" d="M0 0h3v3H0zM3 3h3v3H3z"/>
          </pattern>
        </defs>
        {!mini && <>
          {points[0].turn > left && <>
            <rect x={x0} y={y0} height={floor-y0} width={x(first)-x0} fill={`url(#${id}-gap)`} />
            {x(first)-x0 > 97 && <text x={(x0+x(first))/2} y={y0+16}>{projected ? "此前无预测记录" : "接手前未记录"}</text>}
          </>}
          {!recent && YEARS.map(([l,r,name])=><g key={l}>
            {l !== 1 && <path d={`M${x(l)} ${y0}V${floor}`} stroke="var(--luck-grid)" strokeDasharray="3 4" />}
            <text x={(x(l)+x(r))/2} y={tall-4} className={l<=end && r>=end ? "this-year" : undefined}>{name}</text>
          </g>)}
          {ticks.map(t=><text key={t} x={x(t)} y={tall-4}>T{t}</text>)}
          {axis.map((n)=>(projected || n===0 || Math.abs(y(n)-zero)>14) && <g key={n}>
            <text x={x0-7} y={y(n)+3.5} textAnchor="end">{format(n)}</text>
            {(projected || n !== 0) && <path d={`M${x0} ${y(n)}H${x1}`} stroke="var(--luck-grid)" />}
          </g>)}
          {!recent && end < 73 && <>
            <rect x={x1-6} y={y0} height={floor-y0} width="6" fill={`url(#${id}-flag)`} />
            <path d={`M${x(end)} ${y0}V${floor}`} stroke={pos} opacity=".4" strokeDasharray="2 3"/>
            <path d={`M${x(end)-3.5} ${floor+3}h7l-3.5-5.5z`} fill={pos}/>
          </>}
        </>}
        {!projected && <path d={`M${x0} ${zero}H${x1}`} stroke="currentColor" opacity=".65" strokeDasharray={mini?"2 2":"4 4"}/>}
        {(projected ? [shown] : segments(shown)).map((group, i, groups)=>{
          const from = i ? groups[i-1].at(-1) : clipped;
          const to = group[0];
          const gapX = from ? x(Math.max(left, from.turn)) : x0;
          const d = curve(group.map(p=>[x(p.turn),y(value(p))]));
          const fill = `${d}L${x(group.at(-1)!.turn)} ${zero}H${x(group[0].turn)}Z`;
          return <g key={group[0].turn}>
            {from && <line className="cs-luck-gap"
              x1={gapX} y1={y(from.total)} x2={x(to.turn)} y2={y(to.total)}
              strokeWidth={mini ? 1.4 : 2} strokeDasharray={x(to.turn) - gapX < 10 ? "1.5 1.5" : "4 3"}/>}
            {(projected ? [pos] : [pos, neg]).map((color,k)=><g key={color} clipPath={projected ? undefined : `url(#${id}-clip${k})`}>
              <path d={fill} fill={`url(#${id}-fill${k})`}/>
              <path d={d} fill="none" stroke={color} strokeWidth={mini?1.65:big?2.6:2.25} strokeLinejoin="round" strokeLinecap="round"/>
            </g>)}
            {(big || group.length===1) && group.map(p=><circle key={p.turn} cx={x(p.turn)} cy={y(value(p))}
              r={recent?3:2} stroke="var(--cs-surface)" strokeWidth="1" fill={ink(p)}/>)}
          </g>;
        })}
        <g transform={`translate(${x(last.turn)} ${y(value(last))})`} fill={ink(last)}>
          <circle r={mini?5:10} opacity=".15"/>
          <circle r={mini?3:6} stroke="var(--cs-surface)" strokeWidth={mini?1:2}/>
          {!mini && <path d="M0 -3.5Q.5 -.5 3.5 0Q.5 .5 0 3.5Q-.5 .5 -3.5 0Q-.5 -.5 0 -3.5" fill="white"/>}
        </g>
        {active && <g>
          <path d={`M${x(active.turn)} 3V${floor}`} stroke="currentColor"/>
          <circle cx={x(active.turn)} cy={y(value(active))} r="5" stroke="var(--cs-surface)" strokeWidth="2" fill={ink(active)}/>
        </g>}
      </svg>}
      {active && !mini && <div className="cs-luck-tip" style={{left:tooltipX,top:tooltipY}}>
          <b>{gap ? `第 ${prev.turn} 至 ${active.turn} 回合` : `第 ${active.turn} 回合 · ${turnLabel(active.turn)}`}</b>
          <div>{label} <b>{format(value(active))}</b><span>{gap ? gapNote : !prev ? "开始记录" : `较上次 ${signed(value(active) - value(prev))}`}</span></div>
          {reason && <div>{reason}</div>}
      </div>}
    </div>
  );
}

export const LuckChart = memo(Plot);
