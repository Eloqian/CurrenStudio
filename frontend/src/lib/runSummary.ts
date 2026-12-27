import type { AppConfig, EnginePublicSnapshot, PreflightReport } from "../types/studio";
import { checkComponents } from "./components";
import type { CultivationSection } from "../store/useStudioStore";
import { DAILY_TASK_LABELS } from "./labels";

const CAREER = "养成";
/** The emulator is connected, but its picture cannot be read. */
export const NO_PICTURE = "看不到模拟器画面，正在重试。请确认模拟器和游戏都开着。";
export const pictureLost = ({ connected, last_error }: EnginePublicSnapshot["capture"]): boolean => connected && !!last_error;

/** What the running or paused session is working on. */
export function currentTask(snapshot: EnginePublicSnapshot): string {
  if (snapshot.active_tool) return "小工具";
  const run = snapshot.run_status;
  const paused = run.state === "paused";
  const daily = snapshot.daily_progress.find(
    ({ status }) => status.status === "active" || (paused && status.status === "paused"),
  );
  if (daily) return `日常：${DAILY_TASK_LABELS[daily.kind].label}`;
  const later = snapshot.daily_progress.some(({ status }) => status.status === "deferred");
  return later || (paused && run.reason_code === "daily_incomplete") ? "日常" : CAREER;
}

/** Whether the readings of a career belong to what happens now. The last career stays in the snapshot. */
export function careerShown(snapshot: EnginePublicSnapshot): boolean {
  const { state } = snapshot.run_status;
  return snapshot.follow !== null || ((state === "running" || state === "paused") && currentTask(snapshot) === CAREER);
}

const BY_GAME = "await official auto career";
/** The game trains by itself, so nothing of the career can be read. */
export const trainedByGame = ({ waiting }: EnginePublicSnapshot): boolean => waiting === BY_GAME;

const WAITS: Record<string, string> = {
  [BY_GAME]: "游戏正在自主训练，结束后会自动继续。",
  "restart the emulator": "模拟器卡住了，正在重启它，之后会接着养成。",
  "await natural TP": "TP 不够，在等它自己恢复，够了会自动开局。",
  "daily work deferred": "其他都做完了，有一项要等一会儿再试，时间写在日常页。",
};
const BREAKS: Record<string, string> = {
  ScheduledBreak: "正在休息，到时间会自动接着做。想现在继续，请到“设置 > 运行和休息”关掉休息。",
  WaitForUpdate: "游戏正在更新，更新完会自动接着做。",
  WaitForServer: "游戏正在维护，每 10 分钟会试着登录一次，能进去就自动接着做。想用别的设备登录，请先点停止。",
  WaitForGame: "正在等游戏恢复连接。",
};

/** A long wait the script chose, so that a quiet screen does not look stuck. */
export function waitNote(snapshot: EnginePublicSnapshot): string | null {
  const intent = snapshot.latest_flow_intent;
  if (snapshot.run_status.state !== "running") return null;
  const reason = snapshot.waiting ?? (intent?.kind === "wait" ? intent.reason : undefined);
  const wait = BREAKS[snapshot.ops_decision ?? ""] ?? WAITS[reason ?? ""];
  return wait ?? (pictureLost(snapshot.capture) ? NO_PICTURE : null);
}

/** The last cart could not be checked, so the skills were bought one by one and some points stayed. */
export function unspentNote(snapshot: EnginePublicSnapshot): string | null {
  const plan = snapshot.latest_skill_plan;
  if (plan?.degradation_reason !== "skill_points_unspent") return null;
  const left = plan.degradation_detail ? `剩 ${plan.degradation_detail} 点没用` : "剩下的点数没看清";
  return `上一局最后的技能是一个一个买的，${left}。不影响后面的养成。`;
}

export interface StartCheck {
  text: string;
  /** Where the user can fix it. Missing files are not fixed on a page. */
  open?: { tab: "cultivation" | "settings"; section?: CultivationSection };
  /** Blocking problems disable the start button; the rest are only shown. */
  blocking: boolean;
  /** Dailies and follow mode do not need it. */
  careerOnly?: boolean;
}

export function checkBeforeStart(
  config: AppConfig,
  snapshot: EnginePublicSnapshot,
  preflight: PreflightReport | undefined,
): StartCheck[] {
  const checks: StartCheck[] = [];
  if (!snapshot.capture.connected) {
    checks.push({ text: "还没连接模拟器", open: { tab: "settings" }, blocking: true });
  } else if (pictureLost(snapshot.capture)) {
    checks.push({ text: NO_PICTURE, open: { tab: "settings" }, blocking: false });
  }
  for (const item of preflight ? checkComponents(preflight) : []) {
    if (item.ok || (item.needed === "ai_career" && config.parity.official_auto)) continue;
    checks.push({
      text: `缺少${item.name}。${item.effect}${item.fix}`,
      blocking: item.needed !== "skills",
      careerOnly: item.needed !== "always",
    });
  }
  if (config.prep.trainee_id === null && !config.prep.preserve_current_parents_and_deck) {
    checks.push({
      text: "没有指定角色，会用游戏里当前选中的那位",
      open: { tab: "cultivation", section: "team" },
      blocking: false,
    });
  }
  return checks;
}
