import type { ReactNode } from "react";
import { ArrowRight, Compass, Flag, Hand, HeartPulse, LoaderCircle } from "lucide-react";
import { GOAL_DUE, INFIRMARY, adviceTitle, behindText, closeOptions, goalText, isClose, raceLoss, reasonText, stepText } from "../../lib/followAdvice";
import { missingHints, unseenTrainings } from "../../lib/followHints";
import { UAF_COLORS } from "../../lib/labels";
import { NO_PICTURE, pictureLost } from "../../lib/runSummary";
import { turnLabel } from "../../lib/turnCalendar";
import { useStudioStore } from "../../store/useStudioStore";
import type { FollowAdvice, FollowOption, FollowStatus, FollowSwap } from "../../types/studio";
import { Card, Notice, SectionTitle } from "../ui/Primitives";
import { FollowBoard, FollowLevels, FollowVitals } from "./FollowBoard";
import { FollowEvent } from "./FollowEvent";
import { HintList, MissingItems } from "./MissingItems";

function Sport({ color }: { color: FollowSwap["from"] }) {
  const { label, cssVar } = UAF_COLORS[color];
  return (
    <span className="rounded-lg px-2.5 py-1 text-[16px] font-extrabold text-white" style={{ backgroundColor: cssVar }}>
      {label}
    </span>
  );
}

/** The swaps and the training they lead to, in the order they are tapped. */
function Steps({ advice }: { advice: FollowAdvice }) {
  const steps = [
    ...advice.swaps.map(({ from, to }) => (
      <>
        商量
        <Sport color={from} />
        <ArrowRight className="h-5 w-5" style={{ color: "var(--cs-ink-muted)" }} aria-label="换成" />
        <Sport color={to} />
      </>
    )),
    adviceTitle({ ...advice, kind: "train" }),
  ];
  return (
    <ol className="flex flex-wrap items-center gap-x-5 gap-y-2.5">
      {steps.map((step, i) => (
        <li key={i} className="flex items-center gap-2 text-[22px] font-extrabold leading-tight" style={{ color: "var(--cs-ink)" }}>
          <span
            className="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-[13px] text-white"
            style={{ backgroundColor: "var(--cs-primary)" }}
          >
            {i + 1}
          </span>
          {step}
        </li>
      ))}
    </ol>
  );
}

function NextStep({ text, big = false }: { text: string; big?: boolean }) {
  return (
    <p
      className={`flex items-center gap-2 font-bold ${big ? "text-[20px]" : "text-[13.5px]"}`}
      style={{ color: big ? "var(--cs-ink)" : "var(--cs-primary-text)" }}
    >
      <Hand className={big ? "w-6 h-6 shrink-0" : "w-4 h-4 shrink-0"} style={{ color: "var(--cs-primary)" }} />
      {text}
    </p>
  );
}

/** How far the other choices are behind. The advice names the close ones, and the board shows the trainings. */
function Others({ options, onBoard, race }: { options: readonly FollowOption[]; onBoard: boolean; race: number | null }) {
  if (options.every(({ behind }) => behind === null)) return null;
  const others = options.filter(({ kind, slot, behind }) => kind !== "race" && behind !== null && !isClose(behind) && !(onBoard && slot !== null));
  return (
    <div className="flex flex-col gap-1 text-[12px] tabular-nums" style={{ color: "var(--cs-ink-muted)" }}>
      {(others.length > 0 || race !== null) && (
        <p className="flex flex-wrap gap-x-4 gap-y-1 text-[13px]" style={{ color: "var(--cs-ink)" }}>
          {others.map((option) => (
            <span key={`${option.kind}-${option.slot}`}>
              {adviceTitle(option)} <b>{behindText(option.behind!)}</b>
            </span>
          ))}
          {race !== null && (
            <span>
              {race < 0 ? "参加比赛 " : "比赛亏损 "}
              <b>{race < 0 ? behindText(race) : `${Math.round(race)} 分`}</b>
            </span>
          )}
        </p>
      )}
      <p>差几分：AI 推演到终局，选它比选建议的大约少拿多少评分。没写的是一开始就排除了。</p>
      {race !== null && <p>比赛按今天级别最高的一场来算，粉丝和养成目标没算进去。</p>}
    </div>
  );
}

function Advice({ advice, next, board }: { advice: FollowAdvice; next: string | null; board: ReactNode }) {
  const close = closeOptions(advice).map(adviceTitle);
  const race = raceLoss(advice);
  const reasons = advice.reasons.map(reasonText).filter((text) => text !== null);
  return (
    <>
      <div
        className="cs-silk rounded-2xl px-4 py-3.5 flex flex-col gap-2.5"
        style={{ border: "1px solid var(--cs-primary-border)", borderLeft: "4px solid var(--cs-primary)" }}
        role="status"
      >
        {advice.swaps.length > 0 ? (
          <Steps advice={advice} />
        ) : (
          <strong className="text-[26px] leading-tight font-extrabold" style={{ color: "var(--cs-ink)" }}>
            {adviceTitle(advice)}
          </strong>
        )}
        {close.length > 0 && (
          <span className="text-[14px] font-bold" style={{ color: "var(--cs-primary-text)" }}>
            {close.join("、")}也差不多，按你的想法选就行
          </span>
        )}
        {race !== null && race < 0 && !isClose(race) && (
          <span className="text-[14px] font-bold" style={{ color: "var(--cs-primary-text)" }}>
            今天去比赛可能更好，大约{behindText(race)}
          </span>
        )}
        {reasons.length > 0 && (
          <span className="text-balance text-[12.5px]" style={{ color: "var(--cs-ink-muted)" }}>
            {reasons.map((text, i) => (
              <span className="inline-block" key={i}>{text}{i + 1 < reasons.length && "，"}</span>
            ))}
          </span>
        )}
        {next && <NextStep text={next} />}
      </div>
      {board}
      <Others options={advice.options} onBoard={board !== null} race={race} />
    </>
  );
}

/** Advice for a career the user plays, and the one tap that brings the next reading. */
export function FollowPanel({ follow }: { follow: FollowStatus }) {
  const { phase, turn, advice, next } = follow;
  const blocking = follow.missing.filter((item) => item.blocking);
  // A saved preview can be matched to its partners after the deck is known.
  const checkingFormation = blocking.some(({ code }) =>
    code === "trainee_identity" || code === "deck_overview" || code === "support_card_id" || code === "support_limit_break");
  const unseen = checkingFormation && follow.board
    ? new Set(follow.board.flatMap((tile, i) =>
        tile.gains.includes(null) || tile.skill_points === null || tile.failure_rate === null ? [i] : []))
    : unseenTrainings(blocking);
  const open = follow.board?.filter((tile) => tile.open).length ?? 0;
  const left = follow.board?.filter((tile, i) => tile.open && unseen.has(i)).length ?? 0;
  const minor = missingHints(follow.missing.filter((item) => !item.blocking));
  const step = next && stepText(next, advice);
  const game = useStudioStore((s) => s.snapshot.game);
  const lost = useStudioStore((s) => pictureLost(s.snapshot.capture));
  const board = follow.board && <FollowBoard board={follow.board} advice={advice} />;
  const spent = advice?.slot !== null && advice?.slot !== undefined ? follow.board?.[advice.slot]?.vitality : null;
  const after = game?.validity?.vital && typeof spent === "number" ? Math.max(0, Math.min(100, game.vital + spent)) : null;

  return (
    <Card className="@container p-4 flex flex-col gap-3.5">
      <SectionTitle
        icon={Compass}
        title="跟随建议"
        subtitle={turn === null ? "只看画面，不会替你点" : turnLabel(turn)}
      />
      {lost && <Notice>{NO_PICTURE}</Notice>}
      {(follow.board || follow.event) && <FollowVitals after={after} />}
      {(follow.goal || follow.goal_due) && (
        <div className="flex items-start gap-2 text-[12.5px]" style={{ color: "var(--cs-ink-soft)" }}>
          <Flag className="mt-0.5 h-4 w-4 shrink-0" style={{ color: "var(--cs-primary)" }} aria-hidden="true" />
          <div>
            {follow.goal && <p>{goalText(follow.goal)}</p>}
            {follow.goal_due && <p className="font-bold">{GOAL_DUE[follow.goal_due]}</p>}
          </div>
        </div>
      )}
      {follow.infirmary && (
        <div className="flex items-start gap-2 text-[12.5px] font-bold" style={{ color: "var(--cs-ink-soft)" }}>
          <HeartPulse className="mt-0.5 h-4 w-4 shrink-0" style={{ color: "var(--cs-primary)" }} aria-hidden="true" />
          <p>{INFIRMARY}</p>
        </div>
      )}
      {follow.event && <FollowEvent event={follow.event} traineeUnknown={blocking.some(({ code }) => code === "trainee_identity")} />}
      {advice && <Advice advice={advice} next={step} board={board} />}
      {!advice && follow.encounter_choices && (
        <div className="cs-silk rounded-2xl p-4 flex flex-col gap-2" role="status">
          <p className="text-[13px] font-bold">之前有没有和都留岐凉花一起训练过？两种情况的建议不同。</p>
          {follow.encounter_choices.map((choice, i) => (
            <div key={i} className="flex flex-wrap items-center gap-3">
              <b className="text-[14px]" style={{ color: "var(--cs-primary-text)" }}>{i ? "练过" : "没练过"}</b>
              {choice.swaps.length ? <Steps advice={choice} /> : <strong className="text-[20px]">{adviceTitle(choice)}</strong>}
            </div>
          ))}
        </div>
      )}
      {!advice && !follow.encounter_choices && open > 0 && (left > 0 || checkingFormation) && (
        <div className="flex items-center gap-3 text-[12px]" role="status">
          <span className="font-bold" style={{ color: "var(--cs-ink-muted)" }}>
            {checkingFormation ? "已查看" : "已看清"} {open - left} / {open} 项训练{checkingFormation && left === 0 && "，待核对编成"}
          </span>
          <div className="flex flex-1 gap-1" role="progressbar" aria-label="训练读取进度"
            aria-valuenow={open - left} aria-valuemin={0} aria-valuemax={open}>
            {follow.board?.map((tile, i) => tile.open && (
              <span key={i} className="h-1.5 flex-1 rounded-full"
                style={{ background: unseen.has(i) ? "var(--cs-border)" : "var(--cs-primary)" }} />
            ))}
          </div>
        </div>
      )}
      {!advice && step && <NextStep text={step} big />}
      {!advice && !step && left > 0 && (
        <NextStep text="还有训练没看清，等数字稳定后再看。已经选中的训练不要再点。" />
      )}
      {phase === "searching" && (
        <p className="flex items-center gap-2 text-[16px] font-bold" style={{ color: "var(--cs-ink)" }} role="status">
          <LoaderCircle className="w-5 h-5 animate-spin" style={{ color: "var(--cs-primary)" }} />
          {advice || follow.encounter_choices ? "正在重算" : "正在计算"}
        </p>
      )}
      {phase === "waiting" && !lost && !advice && !step && blocking.length === 0 && (
        <p className="text-[12.5px] leading-relaxed" style={{ color: "var(--cs-ink-muted)" }}>
          现在没有要你决定的事。轮到你选的时候，这里会马上给建议。
        </p>
      )}
      {!advice && board}
      {blocking.length > 0 && (
        <MissingItems missing={blocking} board={follow.board} trainingNote="没打勾的训练还没看清：" checklist={!board} />
      )}
      {follow.board && turn !== null && <FollowLevels turn={turn} />}
      {minor.length > 0 && (
        <details className="text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>
          <summary className="cursor-pointer">有 {minor.length} 项没看到，不影响这次建议</summary>
          <div className="mt-2">
            <HintList items={minor} />
          </div>
        </details>
      )}
    </Card>
  );
}
