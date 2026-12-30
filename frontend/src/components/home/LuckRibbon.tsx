import { useState } from "react";
import { ArrowDownRight, ArrowUpRight, CalendarDays, ChevronDown, CircleHelp, Maximize2, TrendingDown, TrendingUp } from "lucide-react";
import { luckView, signed } from "../../lib/careerReport";
import { useStudioStore } from "../../store/useStudioStore";
import type { LuckPoint } from "../../types/studio";
import { CareerTrack } from "../icons/StudioIcons";
import { LuckChart } from "./LuckChart";
import { ReportDialog } from "./ReportDialog";
import "./careerReport.css";

function Crest() {
  return (
    <svg width="23" height="23" viewBox="0 0 28 28" fill="none" className="cs-horseshoe" aria-hidden="true">
      <g transform="rotate(-15 14 14)">
        <path d="M8.8 3.5C3.4 7 2 12.8 3.9 17.7c1.5 4.1 5.2 6.7 10.1 6.7s8.7-2.8 10.1-6.8C26 12.4 24.4 6.8 19 3.5l-2.7 3.6c3.6 2.8 3.9 6.2 2.8 9a5.5 5.5 0 0 1-10.2 0c-1.1-2.8-.9-6.2 2.7-9z" fill="currentColor" />
        <path d="M5 11 4.9 13m1.4 4.5 1.2 1.6m13.9-9.3.5 1.8m-.3 4.8L21 18" stroke="var(--cs-surface)" strokeLinecap="round" strokeWidth="1.6" />
      </g>
      <path fill="var(--cs-gold)" d="M16.7 0q1 5 6 6-5 1-6 6-1-5-6-6 5-1 6-6"/>
    </svg>
  );
}

export function SignedScore({ value }: { value?: number }) {
  const ink = value === undefined || value === 0 ? "var(--cs-ink)" : value > 0 ? "var(--luck-above)" : "var(--luck-below)";
  return <b className="cs-bib-num" style={{ color: ink }}>{value === undefined ? "—" : signed(value)}</b>;
}

type RibbonProps = { points: LuckPoint[]; final?: boolean; compact?: boolean; turn?: number };

export function LuckRibbon({ points, final, compact, turn }: RibbonProps) {
  const today = useStudioStore((s) => s.snapshot.career.today);
  const [details, show] = useState(false);
  const [expanded, open] = useState(false);
  const [recent, zoom] = useState(false);
  const [focus, locate] = useState<number>();
  const [help, explain] = useState(false);
  const { start, score, through, broken, recent: delta, high, low } = luckView(points);
  const ready = score !== undefined;
  const title = start && start > 1 ? "接手后胡度" : final ? "最终胡度" : "本局胡度";
  const label = <span className="cs-luck-title"><Crest />{title}</span>;
  const value = <span className="cs-luck-value"><SignedScore value={score} /></span>;
  const slope = delta === undefined ? null : (
    <span className="cs-luck-change">近 5 次
      {delta > 0 ? <TrendingUp size={15} color="var(--luck-above)" /> : delta < 0 ? <TrendingDown size={15} color="var(--luck-below)" /> : null}
      <SignedScore value={delta} />
    </span>
  );
  if (!ready) {
    if (compact) return null;
    return (
      <div className="text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>
        {final ? "没有可比较的推演记录" : start ? `从第 ${start} 回合开始记录，等下一次可比较的推演。` : null}
        {!final && turn !== undefined && <CareerTrack turn={turn} />}
      </div>
    );
  }
  const readout = (
    <>
      {label}
      <button type="button" className="cs-luck-hint" title="胡度怎么算" aria-label="胡度怎么算" onClick={()=>explain(!help)} aria-expanded={help}>
        <CircleHelp size={14} />
      </button>
      {value}{slope}
    </>
  );
  const note = start && start > 1 ? `第 ${start} 回合起` : "";
  const helpText = help && (
    <p className="cs-luck-note">
      胡度估算每次选择后，局面比预期好或差了多少分。零线上方偏顺，下方偏背。近 5 次是最近五次连续变化。
      中途接手从首次推演算起。灰色虚线表示这段没有计入胡度。分数只供参考，不改变训练选择。
    </p>
  );
  function preview() { zoom(false); locate(undefined); show(true); }
  const button = <button type="button" className="cs-btn cs-btn-ghost cs-luck-zoom" aria-label="展开胡度走势" onClick={preview}>
    <Maximize2 size={14} /><span>看详情</span>
  </button>;
  return (
    <section className={compact ? "cs-luck cs-card cs-luck-small" : "cs-luck"}>
      {compact ? (
        <>
          <button className="cs-luck-fold" type="button" onClick={()=>open(!expanded)} aria-expanded={expanded}>
            {label}{value}{!expanded && <LuckChart mode="mini" points={points} />}{slope}<ChevronDown size={16} className={expanded ? "rotate-180" : ""}/>
          </button>
          {expanded && <div className="px-3 pb-2"><LuckChart points={points}/>{button}</div>}
        </>
      ) : (
        <>
          <div className="cs-luck-row">{readout}{note && <small>{note}</small>}{button}</div>
          {helpText}
          <LuckChart points={points}/>
        </>
      )}
      {details && (
        <ReportDialog label="胡度走势" onClose={()=>{show(false);explain(false);}}>
          <div className="cs-luck-detail">
            <header>胡度走势 <small>记录至第 {through} 回合{note && ` · ${note}`}</small></header>
            <div className="cs-luck-row">
              {readout}
              {points.at(-1)!.turn > 12 && <div className="cs-report-tabs">
                {["全程","近 12 回合"].map((text,i)=><button type="button" key={text} aria-pressed={recent === !!i}
                  onClick={()=>{zoom(!!i); locate(undefined);}}>{text}</button>)}
              </div>}
            </div>
            {helpText}
            <LuckChart mode="details" points={points} recent={recent} focusTurn={focus}/>
            <div className="cs-luck-extrema">
              {[high,low].map((p,i)=>p && <button key={i} type="button" onClick={()=>{zoom(false);locate(p.turn);}}>
                {i ? <ArrowDownRight size={15}/> : <ArrowUpRight size={15}/>}本局{i ? "最低" : "最高"}
                <SignedScore value={p.total}/><small>第 {p.turn} 回合</small>
              </button>)}
            </div>
            <div className="cs-luck-today">
              <CalendarDays size={16}/>今日完赛
              {today ? <>最高 <SignedScore value={today[1]}/> 最低 <SignedScore value={today[0]}/></> : <span>暂无从开局记录的成绩</span>}
            </div>
            <p className="cs-luck-note">
              {broken && "灰色虚线表示这段没有计入胡度，累计值沿用上一次记录。"}
              {points.some((p) => p.gap === "preview_missing") && "跟随时，商量换色后可以先预览其他同色训练，方便卡莲核对你选了哪项。"}
              {start && start > 1 && "接手前的回合留空，本局不计入今日最高和最低。"}
              胡度只供参考，不能直接换算成最终评价。
            </p>
          </div>
        </ReportDialog>
      )}
    </section>
  );
}
