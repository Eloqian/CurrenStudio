import { useState, useSyncExternalStore } from "react";
import { BookOpen, Check, ChevronRight, CircleCheck, NotebookText, Sprout, Timer, Trophy } from "lucide-react";
import { duration, forecastView, formatScore, keptRoll, luckView } from "../../lib/careerReport";
import { statRank } from "../../lib/formatters";
import { STATS } from "../../lib/labels";
import { useCatalogItems } from "../../lib/useCatalog";
import { useStudioStore } from "../../store/useStudioStore";
import type { CareerReport, FactorChoice } from "../../types/studio";
import { SkillIcon } from "../icons/SkillIcon";
import { StatEmblem } from "../icons/StudioIcons";
import { CatalogArt } from "../ui/CatalogArt";
import { factorLabel, FactorLine, roundPoints } from "../ui/FactorLine";
import { Card, StatRankSeal } from "../ui/Primitives";
import { ReportDialog } from "./ReportDialog";
import { LuckChart } from "./LuckChart";
import { LuckRibbon, SignedScore } from "./LuckRibbon";

type Tab = "skills" | "factors";

function Trainee({ id, large = false }: { id: number | null; large?: boolean }) {
  const trainee = useCatalogItems("trainees", id ? [id] : [])(id ?? 0);
  return (
    <div className="cs-report-who">
      {trainee ? <CatalogArt kind="trainees" item={trainee} className={large ? "w-[58px]" : "w-[43px]"} /> :
        <Trophy size={large ? 36 : 26} color="var(--cs-gold)" />}
      <b>{trainee?.character_name ?? trainee?.name ?? "养成完成"}</b>
    </div>
  );
}

function Purchases({ report }: { report: CareerReport }) {
  const find = useCatalogItems("shop_skills", report.skills.map((s) => s.id));
  if (!report.skills.length) return <p className="cs-luck-note">
    {report.skill_spent === null ? "没有读到已确认的技能购买明细。" : "已核实技能点花费，没读到具体学了哪些技能。"}
  </p>;
  return (
    <ul className="cs-report-skills">
      {report.skills.map(({ id, cost }, index) => {
        const skill = find(id);
        return (
          <li key={`${id}-${index}`}>
            {skill && <SkillIcon color={skill.color} effect={skill.effect} icon={skill.icon} size={22}/>}
            <span title={skill?.name}>{skill?.name ?? `技能 #${id}`}</span>
            <small>{cost === null ? "—" : `${cost} Pt`}</small>
          </li>
        );
      })}
    </ul>
  );
}

function KeptFactors({ choice }: { choice: FactorChoice }) {
  const [picked, pick] = useState(choice.chosen);
  const shown = choice.rolls.find((r)=>r.index===picked);
  return (
    <>
      <div className="cs-report-rolls">
        {choice.rolls.map((roll)=>(
          <button type="button" key={roll.index} aria-pressed={roll.index===picked} onClick={()=>pick(roll.index)}>
            <span>{roll.title ?? `第 ${roll.index + 1} 组`}</span>
            <b>{roundPoints(roll.total)} 分</b>
            {roll.index===choice.chosen && <small><Check size={13}/>已保留</small>}
          </button>
        ))}
      </div>
      {shown && <>
        <div className="cs-report-factors">
          {shown.factors.map((factor,i)=><FactorLine key={i} factor={factor} />)}
        </div>
        {shown.group_points > 0 && <small>符合因子条件，另加 {roundPoints(shown.group_points)} 分。</small>}
      </>}
    </>
  );
}

function SkillCost({ report }: { report: CareerReport }) {
  return report.skill_spent === null ? <>未读到花费</> : <>{report.skill_spent.toLocaleString()} Pt</>;
}

function skillSummary(report: CareerReport) {
  return report.skills.length ? `已确认 ${report.skills.length} 个技能` : "技能花费";
}

function Report({ report, initial }: { report: CareerReport; initial: Tab }) {
  const [tab, change] = useState(initial);
  const skills = tab === "skills";
  const roll = keptRoll(report);
  const partial = report.first_turn !== null && report.first_turn > 1;
  return (
    <div className="cs-report">
      <div className="cs-report-head">
        <Trainee id={report.trainee_id} large />
        <div className="cs-report-heading">
          <b>单局养成简报</b>
          <small>{report.number === null ? "跟随建议" : `第 ${report.number} 局`}</small>
        </div>
        <div className="cs-report-clock"><small><Timer size={14}/>{partial ? "接手后用时" : "本局用时"}</small>
          <strong className="cs-bib-num">{duration(report.elapsed_ms)}</strong>
        </div>
      </div>
      <div className="cs-report-body">
        <LuckRibbon final follow={report.number === null} points={report.luck} />
        {report.stats ? <div className="cs-report-stats">
          {STATS.map(({ key, color, label },i)=>{
            const value = report.stats![i];
            return <div className="cs-inset" style={{ borderTop: `3px solid ${color}` }} key={key}>
              <div><StatEmblem index={i} size={18}/>{label}<StatRankSeal rank={statRank(value)}/></div>
              <strong className="cs-bib-num">{value}</strong>
            </div>;
          })}
        </div> : <p className="cs-luck-note">结算页的五维没有读全。</p>}
        <div className="cs-report-tabs-line">
          <div className="cs-report-tabs">
            <button type="button" aria-pressed={skills} onClick={()=>change("skills")}><BookOpen size={15}/>已学技能</button>
            <button type="button" aria-pressed={!skills} onClick={()=>change("factors")}><Sprout size={15}/>因子结果</button>
          </div>
          {skills ? <span>{skillSummary(report)} · <b><SkillCost report={report}/></b></span> :
            roll && <span>保留 <b>{roundPoints(roll.total)} 分</b></span>}
        </div>
        {skills ? <Purchases report={report}/> : report.factors && roll ? <KeptFactors choice={report.factors}/> :
          <p className="cs-luck-note">没有确认最终保留的因子。</p>}
      </div>
    </div>
  );
}

function Previous({ report }: { report: CareerReport }) {
  const [tab, show] = useState<Tab | null>(null);
  const roll = keptRoll(report);
  const { score, start: luckStart } = luckView(report.luck);
  const prediction = report.number === null || score === undefined ? forecastView(report.luck) : undefined;
  const start = prediction?.start ?? luckStart;
  return (
    <Card className="cs-previous">
      <header>
        <NotebookText size={17} color="var(--cs-primary)"/><h3>上一局简报</h3>
        <small>{report.number ? `第 ${report.number} 局` : "跟随建议"}</small>
        <button type="button" className="cs-btn cs-btn-ghost" onClick={()=>show("skills")}>查看完整简报<ChevronRight size={14}/></button>
      </header>
      <div className="cs-previous-body">
        <div className="cs-previous-id"><Trainee id={report.trainee_id} /><small><Timer size={13}/>{duration(report.elapsed_ms)}</small></div>
        <div className="cs-previous-score">
          <small>{start && start>1 ? "接手后胡度" : "最终胡度"}</small>
          {prediction ? <b className="cs-bib-num">{formatScore(prediction.score)}</b> : <SignedScore value={score}/>}
        </div>
        {(prediction || score!==undefined) && <LuckChart mode="mini" points={prediction?.points ?? report.luck} projected={!!prediction}/>}
        <div className="cs-previous-spent"><small>{skillSummary(report)}</small><b><SkillCost report={report}/></b></div>
      </div>
      {roll && <button type="button" className="cs-previous-kept" onClick={()=>show("factors")}>
        <span><CircleCheck size={15} color="var(--cs-mint)"/>保留因子</span>
        {roll.factors.filter(f=>f.kind==="red" || f.kind==="blue").map(f=><span key={f.kind}>
          <i style={{background:`var(--cs-uaf-${f.kind})`}}/>{factorLabel(f)}<em>{"★".repeat(f.stars)}</em>
        </span>)}
        <b>{roundPoints(roll.total)} 分 <ChevronRight size={14}/></b>
      </button>}
      {tab && <ReportDialog label="上一局简报" onClose={()=>show(null)}><Report report={report} initial={tab}/></ReportDialog>}
    </Card>
  );
}

// At minimum window width the navigation rail leaves too little room
// for the whole report. Open it above the rail as in continuous training.
const room = window.matchMedia("(min-width: 560px)");
const watchRoom = (notify: () => void) => {
  room.addEventListener("change", notify);
  return () => room.removeEventListener("change", notify);
};

export function CareerReportCard() {
  const inline = useSyncExternalStore(watchRoom, () => room.matches);
  const report = useStudioStore(s=>s.snapshot.career.previous);
  const done = useStudioStore(s=>s.snapshot.run_status.state === "complete" && !s.snapshot.follow);
  if (!report) return null;
  return done && inline ? <Card className="overflow-hidden"><Report key={report.finished_ms} report={report} initial="skills"/></Card> :
    <Previous key={report.finished_ms} report={report}/>;
}
