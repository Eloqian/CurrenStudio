import { useState } from "react";
import { ArrowDownRight, ArrowUpRight, CalendarDays, ChevronDown, CircleHelp, Maximize2, TrendingDown, TrendingUp } from "lucide-react";
import { forecastView, formatScore, luckView, signed } from "../../lib/careerReport";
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

type RibbonProps = { points: LuckPoint[]; follow?: boolean; final?: boolean; compact?: boolean; turn?: number };

export function LuckRibbon({ points, follow = false, final = false, compact, turn }: RibbonProps) {
  const today = useStudioStore((s) => s.snapshot.career.today);
  const [details, show] = useState(false);
  const [expanded, open] = useState(false);
  const [recent, zoom] = useState(false);
  const [focus, locate] = useState<number>();
  const [help, explain] = useState(false);
  const [showForecast, switchMetric] = useState(false);
  const luck = luckView(points);
  const forecast = forecastView(points);
  const preferForecast = !!forecast && (follow || (final && luck.score === undefined));
  const projected = !!forecast && (details ? showForecast : preferForecast);
  const prediction = projected ? forecast : undefined;
  const { start, through, score, high, low } = prediction ?? luck;
  const series = prediction?.points ?? points;
  const title = start && start > 1 ? "接手后胡度" : final ? "最终胡度" : "本局胡度";
  const label = <span className="cs-luck-title"><Crest />{title}</span>;
  const value = <span className="cs-luck-value">{prediction
    ? <b className="cs-bib-num">{formatScore(prediction.score)}</b>
    : <SignedScore value={score}/>}</span>;
  const delta = prediction ? prediction.change : luck.recent;
  const slope = delta === undefined ? null : (
    <span className="cs-luck-change">
      {prediction ? start === 1 ? "较开局" : "较首次" : "近 5 次"}
      {delta > 0 ? <TrendingUp size={15} color="var(--luck-above)" /> : delta < 0 ? <TrendingDown size={15} color="var(--luck-below)" /> : null}
      <SignedScore value={delta} />
    </span>
  );
  if (score === undefined) {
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
  const stamp = prediction && (final || turn !== prediction.through) ? `第 ${prediction.through} 回合预测` : note;
  const helpText = help && (
    <p className="cs-luck-note">
      {prediction
        ? "卡莲从当前局面推演到养成结束，按预计的五维和技能点估分。已经确认花掉的技能点也算在内，每点折合 2.02 分。每回合只记第一次预测。"
        : "累计分差反映每次选择后，局面比预期好或差了多少分。零线上方偏顺，下方偏背。近 5 次是最近五次连续变化。灰色虚线表示这段没计分。"}
    </p>
  );
  function selectMetric(estimate: boolean) {
    switchMetric(estimate);
    locate(undefined);
    explain(false);
  }
  function preview() { zoom(false); selectMetric(preferForecast); show(true); }
  const button = <button type="button" className="cs-btn cs-btn-ghost cs-luck-zoom" aria-label="展开胡度走势" onClick={preview}>
    <Maximize2 size={14}/><span>看详情</span>
  </button>;
  return (
    <section className={compact ? "cs-luck cs-card cs-luck-small" : "cs-luck"}>
      {compact ? (
        <>
          <button className="cs-luck-fold" type="button" onClick={()=>open(!expanded)} aria-expanded={expanded}>
            {label}{value}{!expanded && <LuckChart mode="mini" points={series} projected={projected}/>}{slope}<ChevronDown size={16} className={expanded ? "rotate-180" : ""}/>
          </button>
          {expanded && <div className="px-3 pb-2">
            <LuckChart points={series} projected={projected}/>
            <div className="cs-luck-row">{stamp && <small>{stamp}</small>}{button}</div>
          </div>}
        </>
      ) : (
        <>
          <div className="cs-luck-row">{readout}{stamp && <small>{stamp}</small>}{button}</div>
          {helpText}
          <LuckChart points={series} projected={projected}/>
        </>
      )}
      {details && (
        <ReportDialog label="胡度走势" onClose={()=>{show(false);explain(false);}}>
          <div className="cs-luck-detail">
            <header>胡度走势 <small>记录至第 {through} 回合{note && ` · ${note}`}</small></header>
            <div className="cs-luck-options">
              {forecast && luck.score !== undefined && <div className="cs-report-tabs" role="group" aria-label="走势指标">
                <button type="button" aria-pressed={projected} onClick={()=>selectMetric(true)}>终局预测</button>
                <button type="button" aria-pressed={!projected} onClick={()=>selectMetric(false)}>累计分差</button>
              </div>}
              {series.at(-1)!.turn > 12 && <div className="cs-report-tabs" role="group" aria-label="显示范围">
                {["全程","近 12 回合"].map((text,i)=><button type="button" key={text} aria-pressed={recent === !!i}
                  onClick={()=>{zoom(!!i); locate(undefined);}}>{text}</button>)}
              </div>}
            </div>
            <div className="cs-luck-row">{readout}</div>
            {helpText}
            <LuckChart key={projected ? "forecast" : "luck"} mode="details" points={series} projected={projected} recent={recent} focusTurn={focus}/>
            <div className="cs-luck-extrema">
              {[high,low].map((p,i)=>p && <button key={i} type="button" onClick={()=>{zoom(false);locate(p.turn);}}>
                {i ? <ArrowDownRight size={15}/> : <ArrowUpRight size={15}/>}本局{i ? "最低" : "最高"}
                {projected ? <b className="cs-bib-num">{formatScore(p.projected_score!)}</b> : <SignedScore value={p.total}/>}
                <small>第 {p.turn} 回合</small>
              </button>)}
            </div>
            {prediction ? <>
              <div className="cs-luck-today">
                首次预测 <b className="cs-bib-num">{formatScore(prediction.points[0].projected_score)}</b>
                <small>第 {prediction.start} 回合</small>
                {prediction.recent !== undefined && <>近 5 次 <SignedScore value={prediction.recent}/></>}
              </div>
              <p className="cs-luck-note">
                只连接有推演结果的回合。你的选择和训练成败会反映在下一次预测里，末次预测可能与游戏结算分不同。
                {prediction.uncertainSpend && "有技能点变化未能核实，后续预测可能偏低。"}
              </p>
            </> : <>
              <div className="cs-luck-today">
                <CalendarDays size={16}/>今日完赛
                {today ? <>最高 <SignedScore value={today[1]}/> 最低 <SignedScore value={today[0]}/></> : <span>暂无从开局记录的成绩</span>}
              </div>
              <p className="cs-luck-note">
              {luck.broken && "灰色虚线表示这段没有计入累计分差，累计值沿用上一次记录。"}
                {start && start > 1 && "接手前的回合留空，本局不计入今日最高和最低。"}
              累计分差只供参考，不能直接换算成最终评价。
              </p>
            </>}
          </div>
        </ReportDialog>
      )}
    </section>
  );
}
