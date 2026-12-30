import { HttpError } from "./transport";

/** What the user reads, plus the raw detail kept behind 查看详情. */
export interface UserError {
  text: string;
  detail?: string;
}

/**
 * Plain wording for the stable codes in docs/API_CONTRACT.md.
 * Each entry says what happened and, where the user can act, what to do.
 */
const REASONS: Record<string, string> = {
  art_pack_unreachable: "连不上下载地址，或者下载中断了",
  art_pack_wrong_file: "下载到的文件不对，没有使用",
  art_pack_not_saved: "图片写不进硬盘，请看看剩余空间",
  save_dialog_failed: "选位置的窗口打不开，请再试一次",
  file_not_saved: "文件写不进那个位置，请换个文件夹，或者看看剩余空间",
  update_unreachable: "连不上下载地址，或者下载中断了",
  update_wrong_file: "下载到的文件不对，或者没有作者的签名，所以没有使用",
  update_not_saved: "安装包写不进硬盘，请看看剩余空间",
  update_not_started: "安装程序没能启动，可能被杀毒软件拦住了",
  update_not_installed: "上次更新没装成功。可能是硬盘空间不足，或其他程序正在使用卡莲的文件",
  update_not_ready: "新版本还没有下载好",
  update_manual_only: "当前版本不支持自动更新，请到下载页获取新版",
  user_paused: "你点了暂停",
  capture_disconnected: "和模拟器的连接断了，请重新连接",
  capture_changed: "换了模拟器，请确认后再开始",
  account_takeover: "账号可能在别的设备登录了，脚本不会自动抢回来",
  paid_prompt: "出现了要花萝卜的窗口，没有点确认",
  consumable_receipt_pending: "有一步操作不确定有没有生效，请先确认",
  daily_policy_changed: "运行中改了日常设置，请重新开始",
  daily_deadline: "日常运行时间太长",
  daily_no_progress: "这一项一直没有进展",
  daily_attempt_limit: "试了几次都没成功",
  watchdog_stall: "画面很久没有变化，可能卡住了",
  text_recognition_missing: "文字识别启动失败，暂时无法开始。请安装最新版 Visual C++ 运行库，或重新运行 Curren Studio 安装程序，然后重启卡莲",
  observation_incomplete: "画面上有关键内容没认出来",
  operator_required: "这一步需要你自己处理",
  action_failed: "这一步没能做下去，请看一眼游戏画面",
  borrow_card_missing: "借卡列表里没有你要的卡，刷新次数也用完了",
  parent_missing: "种马没选好：可能有一位是空的，或者没有符合条件的。请在游戏里选好，或放宽“种马”里的条件",
  trainee_missing: "角色列表里没找到你选的养成角色，请看看游戏里是不是开了筛选",
  daily_incomplete: "日常有几项没做成，所以没有接着养成。哪几项见日常页",
  race_schedule_invalid: "缺少比赛数据，没法按你选的赛程跑。请重新安装卡莲，或先清空赛程",
  factor_target_reached: "抽到了符合目标的因子",
  emulator_restart_failed: "模拟器卡住了，脚本想重启它但没成功。请手动打开模拟器，重新连接后再继续",
  veteran_roster_full: "名人堂优俊少女满了，要先在游戏里转队，才能开始下一局",
  server_maintenance: "游戏正在维护，现在进不去。维护前没打完的那局养成可能会作废，维护结束后再继续",
  game_update_required: "游戏有新版本，请先到应用商店更新",
  career_save_void: "维护之前的那局养成作废了，游戏要求删除它。脚本不会替你删，请在游戏里处理",
  borrowed_parent_gone: "借来的种马现在借不到了：对方换了代表，或者你没有关注对方。请在游戏里重新选种马",
  race_plan_missing: "游戏里没有找到你选的那套“我的参赛计划”，或者它是空的，所以没有开局。请在游戏里存好，或者换一套",
  weekly_count: "竞技场每周一 0 点到 5 点统计段位，这段时间不能比赛。5 点后再开始一次日常就会打",
  no_work: "没有要做的",
  no_tickets: "次数已用完",
  task_unavailable: "现在做不了这一项",
  task_deferred: "还没到时间",
  uncalibrated_daily_layout: "这个页面还没适配",
  unknown_cost: "没看清要花多少，所以没有点",
  uaf_solver_model_unattached: "养成 AI（Curren-R9）的文件缺失或损坏，暂时无法自动养成。恢复方法见“设置 > 诊断信息”",
  uaf_input_incomplete: "这回合有数据没读全，所以没有让 AI 选",
  uaf_inference_failed: "AI 模型运行出错",
  uaf_no_legal_actions: "没有可选的动作",
  support_card_missing: "有协助卡不在数据表里",
  skill_data_missing: "缺少养成技能数据",
  invalid_skill_snapshot: "技能页面没读完整",
  skill_points_unspent: "技能是一个一个买的，剩下一些点数没用",
  skill_plan_unavailable: "这次算不出技能搭配",
  below_retention_threshold: "低于你设的保留条件",
  invalid_request: "请求内容不对，可能是版本不一致",
  config_outdated: "设置或方案刚刚发生了变化，请核对当前方案后再试",
  invalid_config: "有一项设置超出了允许范围",
  invalid_profile: "名称只能 1~40 个字，不能含 / \\ : * ? \" < > |，也不能用系统保留名",
  update_check_failed: "连不上 GitHub，暂时查不到有没有新版本",
  notice_fetch_failed: "暂时拉取不到公告",
  invalid_transaction_review: "确认信息不完整",
  unauthorized: "登录信息已失效，请重新打开卡莲",
  invalid_launch_code: "打开方式已失效，请从桌面重新打开卡莲",
  host_forbidden: "只能在本机使用",
  origin_forbidden: "只能从 Curren Studio 自己的窗口操作",
  not_found: "没找到，可能已经被删除",
  method_not_allowed: "请求内容不对，可能是版本不一致",
  session_conflict: "正在运行其他任务，请先停止",
  device_busy: "模拟器正在使用，请先停止再切换",
  transaction_conflict: "这一步的状态已经变了，请检查模拟器和账号后再试",
  payload_too_large: "内容太大",
  unsupported_media_type: "请求内容不对，可能是版本不一致",
  storage_error: "写入硬盘失败，请检查磁盘空间和权限",
  internal_error: "卡莲内部出错了",
  device_unavailable: "连不上模拟器，请确认 MuMu 已经打开",
  notification_failed: "通知没有送达",
  game_data_missing: "缺少游戏数据",
  game_data_invalid: "游戏数据不完整，请再运行一次安装程序",
  catalog_unavailable: "游戏数据没有加载，请到“设置 > 诊断信息”看看缺了什么",
};

/** Stops the player asked for in the settings: what to do, and what 继续 does. By the detail of the stop. */
const OWN_STOPS: Record<string, string> = {
  "crane game is played by hand": "遇到夹娃娃机了，这个要你自己玩。玩完后点“继续”。",
  "stop before start": "停在开局前。看过阵容后在游戏里点开始，再点“继续”。",
  "stop before skills": "轮到你买技能或选进化了。弄好后点“继续”，不想买也直接点“继续”。",
  "stop before factors": "轮到你选因子了。在游戏里选好并确认，再点“继续”。",
  "consecutive race requires explicit approval": "已经连续参赛几场了，要不要参加这场由你决定。直接点“继续”就参加；不想参加，先在游戏里点“取消”，再点“继续”。",
};

const DAILY_DETAILS: Record<string, string> = {
  "daily difficulty locked": "你选的难度还没开放",
  "daily difficulty missing": "列表里没找到你选的难度",
};

/** Why a daily task was not done. */
export const describeDaily = ({ reason_code, detail }: { reason_code: string; detail: string }): string =>
  DAILY_DETAILS[detail] ?? describeReason(reason_code);

/** Why the run stands still and what to do about it, in full sentences. */
export const describePause = (code: string, detail: string): string =>
  OWN_STOPS[detail] ?? `${describeReason(code)}。点“继续”会重新识别；也可以先自己处理，再点“继续”。`;

const UNKNOWN_REASON = "遇到了没见过的情况，详情在“设置 > 诊断信息”";

export function describeReason(code: string): string {
  return REASONS[code] ?? UNKNOWN_REASON;
}

const LUCK_GAPS = new Map([
  ["interrupted", "缺少连续的回合记录"],
  ["action_unknown", "没能确认实际行动"],
  ["result_unread", "没读全行动结果"],
  ["preview_missing", "没读全同色训练的收益"],
  ["linked_trainings", "多项同色训练都符合结果"],
  ["result_conflict", "行动结果与预览对不上"],
  ["action_not_evaluated", "没有对应行动的预期收益"],
  ["objective_changed", "推演目标发生了变化"],
  ["skill_points", "技能点变化没核对清楚"],
]);

export function describeLuckGap(code?: string): string | undefined {
  return code ? LUCK_GAPS.get(code) : undefined;
}

export function describeError(what: string, err: unknown): UserError {
  if (err instanceof HttpError) {
    const known = err.code ? REASONS[err.code] : undefined;
    if (err.code === "notification_failed" && err.detail) return { text: `${what}没成功：${err.detail}`, detail: `HTTP ${err.status} ${err.code}` };
    return {
      text: known ? `${what}没成功：${known}。` : `${what}没成功，请再试一次。`,
      detail: `HTTP ${err.status} ${err.code ?? ""} ${err.detail}`.trim(),
    };
  }
  // A command of the window itself answers "code: detail".
  const reason = typeof err === "string" ? REASONS[err.split(":", 1)[0]!] : undefined;
  if (reason) return { text: `${what}没成功：${reason}。`, detail: String(err) };
  if (err instanceof DOMException && err.name === "TimeoutError") {
    return { text: `${what}等太久没有回应，请稍后再试。`, detail: err.message };
  }
  return {
    text: `${what}没成功，连不上后台服务。请尝试重启卡莲。`,
    detail: err instanceof Error ? err.message : String(err),
  };
}
