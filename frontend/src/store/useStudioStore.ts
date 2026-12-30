import { create } from "zustand";
import { diffActivity, type ActivityEntry } from "../lib/activity";
import type { DemoCatalog } from "../lib/demoData";
import { createDefaultConfig, createEmptySnapshot } from "../lib/defaults";
import { factorFields } from "../lib/factorScore";
import { describeError, type UserError } from "../lib/messages";
import { saveJsonFile } from "../lib/saveFile";
import {
  HttpError,
  deleteProfile,
  deleteRaceSchedule,
  fetchBootstrapInfo,
  fetchConfig,
  fetchDiagnosticLogs,
  fetchEngineState,
  fetchInstances,
  fetchNotices,
  fetchProfile,
  fetchProfileShare,
  fetchProfiles,
  fetchRaceSchedules,
  hasTauriRuntime,
  importProfilesBundle,
  openAuthedWebSocket,
  postConfig,
  postDailyAction,
  postDailyReset,
  postDeviceAction,
  postFollow,
  postResolveTransaction,
  postRunAction,
  postTestWebhook,
  postUpdateCancel,
  postUpdateCheck,
  postUpdateDownload,
  postUpdateInstall,
  requestCompactHud,
  saveProfile,
  saveRaceSchedule,
} from "../lib/transport";
import type {
  AppConfig,
  AppNotice,
  BootstrapInfo,
  DailyAction,
  DiagnosticEvent,
  EnginePublicSnapshot,
  MuMuInstanceInfo,
  PendingTxReviewRequest,
  RaceSchedulesMap,
  StudioTab,
  ThemeMode,
  UpdateCheckState,
} from "../types/studio";

const THEME_KEY = "curren_studio_theme";
const GUIDE_KEY = "curren_studio_guide_done";
const NO_UPDATE_CHECK_KEY = "curren_studio_no_update_check";
const NO_UPDATE_DOWNLOAD_KEY = "curren_studio_no_update_download";
const SKIPPED_UPDATE_KEY = "curren_studio_skipped_update";
const DISMISSED_NOTICES_KEY = "curren_studio_dismissed_notices";
const RECONNECT_MS = 2000;
const ACTIVITY_LIMIT = 50;

function readDismissedNotices(): string[] {
  try {
    const raw = readStorage(DISMISSED_NOTICES_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

let startupChecksDone = false;

/**
 * connecting: first attempt. live: receiving updates. lost: was live, retrying.
 * offline: the background service could not be reached. demo: sample data the user asked for.
 */
export type Connection = "connecting" | "live" | "lost" | "offline" | "demo";
export type CultivationSection = "team" | "targets" | "races" | "skills" | "factors";
export type ToastTone = "ok" | "warn" | "error";

export interface Toast {
  id: number;
  tone: ToastTone;
  text: string;
  detail?: string;
}

export interface ConfirmRequest {
  title: string;
  description: string;
  confirmLabel: string;
  onConfirm: () => void;
}

interface StudioState {
  theme: ThemeMode;
  activeTab: StudioTab;
  cultivationSection: CultivationSection;
  compactHud: boolean;
  guideOpen: boolean;
  guideSeen: boolean;
  connection: Connection;
  connectError: UserError | null;
  bootstrap: BootstrapInfo | null;
  config: AppConfig;
  snapshot: EnginePublicSnapshot;
  /** Null until the first search has come back. */
  instances: MuMuInstanceInfo[] | null;
  /** Why no emulator was found. */
  instancesError: string | null;
  searching: boolean;
  profiles: string[];
  raceSchedules: RaceSchedulesMap;
  update: UpdateCheckState;
  autoCheckUpdates: boolean;
  autoDownloadUpdates: boolean;
  /** The version the player does not want to hear of again. */
  skippedUpdate: string | null;
  notices: AppNotice[];
  dismissedNoticeIds: string[];
  logs: DiagnosticEvent[];
  activity: ActivityEntry[];
  demoCatalog: DemoCatalog | null;
  toast: Toast | null;
  confirm: ConfirmRequest | null;

  connect: () => Promise<void>;
  enterDemo: () => Promise<void>;
  setTheme: (theme: ThemeMode) => void;
  openTab: (tab: StudioTab, section?: CultivationSection) => void;
  setCompactHud: (compact: boolean) => void;
  openGuide: () => void;
  finishGuide: () => void;
  requestConfirm: (request: ConfirmRequest) => void;
  closeConfirm: () => void;
  showToast: (tone: ToastTone, text: string, detail?: string) => void;
  dismissToast: () => void;

  updateConfig: (updater: (prev: AppConfig) => AppConfig, announce?: string) => Promise<boolean>;
  startCareer: () => Promise<boolean>;
  startDaily: (action: Exclude<DailyAction, "stop">) => Promise<boolean>;
  resume: () => Promise<boolean>;
  pause: () => Promise<boolean>;
  stop: () => Promise<boolean>;
  setFollow: (enabled: boolean) => Promise<boolean>;
  resetDaily: () => Promise<boolean>;
  setDevice: (action: "connect" | "disconnect", index?: number) => Promise<boolean>;
  resolvePendingTransaction: (review: PendingTxReviewRequest) => Promise<UserError | null>;
  refreshInstances: () => Promise<void>;
  refreshLogs: () => Promise<void>;
  switchProfile: (name: string) => Promise<void>;
  saveProfileAs: (name: string) => Promise<void>;
  removeProfile: (name: string) => Promise<void>;
  exportProfileForShare: (name: string) => Promise<void>;
  importProfilesFromJson: (raw: string) => Promise<boolean>;
  saveRaceSchedulePreset: (name: string, turns: Record<string, number>) => Promise<boolean>;
  deleteRaceSchedulePreset: (name: string) => Promise<void>;
  setAutoCheckUpdates: (enabled: boolean) => void;
  checkUpdate: (silent?: boolean) => Promise<void>;
  setAutoDownloadUpdates: (enabled: boolean) => void;
  downloadUpdate: (version: string) => Promise<void>;
  /** After a failure. By now there may be an even newer version. */
  retryUpdate: () => Promise<void>;
  cancelUpdate: () => Promise<void>;
  installUpdate: () => Promise<void>;
  skipUpdate: (version: string) => void;
  refreshNotices: (silent?: boolean) => Promise<void>;
  dismissNotice: (id: string) => void;
  sendTestNotification: () => Promise<void>;
}

function readStorage(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeStorage(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Private browsing: the choice lasts for this session only.
  }
}

function applyTheme(theme: ThemeMode): void {
  document.documentElement.setAttribute("data-theme", theme);
  writeStorage(THEME_KEY, theme);
}

const initialTheme: ThemeMode =
  readStorage(THEME_KEY) === "velvet-coral" ? "velvet-coral" : "cream-cherry";
applyTheme(initialTheme);

let socket: WebSocket | null = null;
let connectAttempt = 0;
let reconnectTimer: number | undefined;
let toastSeq = 0;

/** Last config the engine accepted. Failed edits roll back to it. */
let confirmedConfig: AppConfig | null = null;
/** The revision that `confirmedConfig` belongs to, and the newest one this page has asked for. */
let configRev = -1;
let askedRev = -1;
const SAVE_TRIES = 4;
let saveQueue: Promise<void> = Promise.resolve();
let pendingSaves = 0;
/** A later save resolves only the fields it actually edited. Never keep their values here. */
let saveFailure: { toastId: number; fields: Set<string>; detail?: string } | null = null;
/** Bumped by pause and stop, so a start still waiting for a save does not go through. */
let haltSeq = 0;

/** Compare the edit as shown, before it is replayed on newer settings from the engine.
 * Lists are replaced as a whole. Unchanged sections share the same object. */
function editedFields(before: AppConfig, after: AppConfig): string[] {
  const fields: string[] = [];
  const record = (v: unknown): v is Record<string, unknown> =>
    typeof v === "object" && v !== null && !Array.isArray(v);
  const visit = (a: unknown, b: unknown, path: string[]) => {
    if (a === b) return;
    if (record(a) && record(b)) {
      for (const key of new Set([...Object.keys(a), ...Object.keys(b)])) visit(a[key], b[key], [...path, key]);
    } else {
      fields.push(JSON.stringify(path));
    }
  };
  const comparable = (c: AppConfig) => before.factor_targets === after.factor_targets
    ? c : { ...c, factor_targets: factorFields(c.factor_targets) };
  visit(comparable(before), comparable(after), [before.ops.active_profile]);
  return fields;
}

function closeSocket(): void {
  const closing = socket;
  socket = null;
  closing?.close();
}

export const useStudioStore = create<StudioState>((set, get) => {
  const applySnapshot = (next: EnginePublicSnapshot): void => {
    const entries = diffActivity(get().snapshot, next);
    set((s) => ({
      snapshot: next,
      activity: entries.length ? [...entries, ...s.activity].slice(0, ACTIVITY_LIMIT) : s.activity,
    }));
    const { connection, bootstrap } = get();
    if (next.config_rev > Math.max(configRev, askedRev) && connection === "live" && bootstrap) {
      // Changed by the other window or by the program.
      askedRev = next.config_rev;
      void reloadConfig(bootstrap, () => (askedRev = -1));
    }
  };

  const reportError = (what: string, err: unknown): UserError => {
    const error = describeError(what, err);
    get().showToast("error", error.text, error.detail);
    return error;
  };

  /** An error stays on screen until something the user does works. */
  const clearError = (): void => {
    const { toast } = get();
    if (toast?.tone === "error" && toast.id !== saveFailure?.toastId) set({ toast: null });
  };

  /** The connected engine, or null after telling the user why nothing will happen. */
  const requireEngine = (): BootstrapInfo | null => {
    const { connection, bootstrap } = get();
    if (connection === "demo") {
      get().showToast("warn", "现在显示的是演示数据，不会操作模拟器。");
      return null;
    }
    return bootstrap;
  };

  const control = async (
    what: string,
    call: (boot: BootstrapInfo) => Promise<EnginePublicSnapshot>,
  ): Promise<boolean> => {
    const boot = requireEngine();
    if (!boot) return false;
    try {
      applySnapshot(await call(boot));
      clearError();
      return true;
    } catch (err) {
      reportError(what, err);
      return false;
    }
  };

  const enqueueSave = (task: () => Promise<void>): Promise<void> => {
    pendingSaves += 1;
    saveQueue = saveQueue.then(task).finally(() => {
      pendingSaves -= 1;
      // Settle optimistic edits even when a queued profile change was cancelled.
      if (pendingSaves === 0 && confirmedConfig && get().connection !== "demo" && get().config !== confirmedConfig) {
        set({ config: confirmedConfig });
      }
    });
    return saveQueue;
  };

  const explainRollback = (reason: string, detail?: string): number => {
    get().showToast("error", reason + "请重新保存，或关闭这条提示后使用已保存的设置。", detail);
    return toastSeq;
  };

  const canUseSavedSettings = (action: string): boolean => {
    if (!saveFailure) return true;
    saveFailure.toastId = explainRollback(`刚才的设置没保存成功，${action}。`, saveFailure.detail);
    return false;
  };

  /** A blur can queue the edit just before the click that consumes these settings. */
  const settingsReady = async (action: string): Promise<boolean> => {
    await saveQueue;
    return canUseSavedSettings(action);
  };

  /** Starts only with the settings on screen. */
  const start = async (
    what: string,
    call: (boot: BootstrapInfo) => Promise<EnginePublicSnapshot>,
  ): Promise<boolean> => {
    const requestedAt = haltSeq;
    if (!(await settingsReady("所以还没开始"))) return false;
    if (requestedAt !== haltSeq) return false;
    return control(what, call);
  };

  const halt = (action: "pause" | "stop"): Promise<boolean> => {
    haltSeq += 1;
    return control(action === "pause" ? "暂停" : "停止", (boot) => postRunAction(boot, action));
  };

  /** The revision comes first: settings that are newer than it only cost one more reading. */
  const readConfig = async (boot: BootstrapInfo): Promise<AppConfig> => {
    const { config_rev } = await fetchEngineState(boot);
    confirmedConfig = await fetchConfig(boot);
    configRev = config_rev;
    return confirmedConfig;
  };

  /** Only replay edits for the profile the user was looking at. */
  const editProfile = async (
    boot: BootstrapInfo, owner: string, write: (config: AppConfig, rev: number) => Promise<void>,
  ): Promise<void> => {
    for (let attempt = 1; ; attempt++) {
      const current = confirmedConfig ?? (await readConfig(boot));
      if (current.ops.active_profile !== owner) {
        throw new HttpError(409, "config_outdated", "请确认当前方案");
      }
      try {
        await write(current, configRev);
        return;
      } catch (err) {
        if (attempt === SAVE_TRIES || !(err instanceof HttpError && err.code === "config_outdated")) throw err;
        await readConfig(boot);
      }
    }
  };

  /** The queue goes on after a failure, so it is handled inside the task. */
  const reloadConfig = (boot: BootstrapInfo, onError?: (err: unknown) => void): Promise<void> =>
    enqueueSave(async () => {
      try {
        await readConfig(boot);
      } catch (err) {
        onError?.(err);
      }
    });

  /** A missing emulator is explained on the settings page and in the first-run guide, not as an error. */
  const loadInstances = async (boot: BootstrapInfo): Promise<void> => {
    set({ searching: true });
    try {
      set({ instances: await fetchInstances(boot), instancesError: null });
      // The search may have found and saved the folder MuMu is installed in.
      await reloadConfig(boot, (err) => void reportError("读取设置", err));
    } catch (err) {
      if (!(err instanceof HttpError && err.code === "device_unavailable")) throw err;
      set({ instances: [], instancesError: err.detail });
    } finally {
      set({ searching: false });
    }
  };

  const loadProfiles = (boot: BootstrapInfo): Promise<void> =>
    fetchProfiles(boot).then(
      ({ profiles }) => set({ profiles }),
      (err: unknown) => void reportError("读取方案", err),
    );

  const loadRaceSchedules = (boot: BootstrapInfo): Promise<void> =>
    fetchRaceSchedules(boot).then(
      ({ schedules }) => set({ raceSchedules: schedules }),
      (err: unknown) => void reportError("读取赛程", err),
    );

  /** Saving the active profile also writes the main settings. Retry the whole switch
   * on a conflict so the other window's edit stays with the profile it came from. */
  const changeProfile = async (boot: BootstrapInfo, owner: string, name: string, mode: "switch" | "copy") => {
    const latest = await readConfig(boot);
    // Another window may have switched already. Its live edits supersede the named copy.
    if (mode !== "switch" || latest.ops.active_profile !== name) {
      await editProfile(boot, owner, async (current, rev) => {
        if (owner !== name) {
          await saveProfile(boot, owner, current, rev);
          rev++;
        }
        if (mode === "copy") {
          const named = { ...current, ops: { ...current.ops, active_profile: name } };
          await saveProfile(boot, name, named, rev);
        } else {
          const target = await fetchProfile(boot, name);
          applySnapshot(await postConfig(boot, target, rev));
        }
      });
      await readConfig(boot);
    }
    await loadProfiles(boot);
  };

  const scheduleReconnect = (): void => {
    window.clearTimeout(reconnectTimer);
    reconnectTimer = window.setTimeout(() => void get().connect(), RECONNECT_MS);
  };

  const openSocket = (boot: BootstrapInfo, attempt: number): void => {
    const onClose = (): void => {
      if (attempt !== connectAttempt || get().connection !== "live") return;
      set({ connection: "lost" });
      closeSocket();
      scheduleReconnect();
    };

    const controlWs = openAuthedWebSocket(boot.ws_control_url, boot.control_token);
    controlWs.onmessage = (ev) => {
      if (attempt !== connectAttempt) return;
      const message = JSON.parse(String(ev.data)) as { type: string; data?: EnginePublicSnapshot };
      if (message.type === "snapshot" && message.data) applySnapshot(message.data);
    };
    controlWs.onclose = onClose;

    socket = controlWs;
  };

  return {
    theme: initialTheme,
    activeTab: "home",
    cultivationSection: "team",
    compactHud: false,
    guideOpen: hasTauriRuntime() && readStorage(GUIDE_KEY) === null,
    guideSeen: readStorage(GUIDE_KEY) !== null,
    connection: "connecting",
    connectError: null,
    bootstrap: null,
    config: createDefaultConfig(),
    snapshot: createEmptySnapshot(),
    instances: null,
    instancesError: null,
    searching: false,
    profiles: [],
    raceSchedules: {},
    update: { state: "idle", current: "", newer: null, releaseUrl: null },
    autoCheckUpdates: readStorage(NO_UPDATE_CHECK_KEY) !== "1",
    autoDownloadUpdates: readStorage(NO_UPDATE_DOWNLOAD_KEY) !== "1",
    skippedUpdate: readStorage(SKIPPED_UPDATE_KEY),
    notices: [],
    dismissedNoticeIds: readDismissedNotices(),
    logs: [],
    activity: [],
    demoCatalog: null,
    toast: null,
    confirm: null,

    connect: async () => {
      const attempt = ++connectAttempt;
      window.clearTimeout(reconnectTimer);
      closeSocket();
      const wasLost = get().connection === "lost";
      if (!wasLost) set({ connection: "connecting", connectError: null });
      try {
        const boot = await fetchBootstrapInfo();
        const snapshot = await fetchEngineState(boot);
        const config = await fetchConfig(boot);
        if (attempt !== connectAttempt) return;
        confirmedConfig = config;
        configRev = snapshot.config_rev;
        askedRev = -1;
        set((s) => ({
          connection: "live",
          connectError: null,
          demoCatalog: null,
          bootstrap: boot,
          snapshot,
          config,
          update: { ...s.update, current: boot.version },
          activity: wasLost ? s.activity : [],
        }));
        openSocket(boot, attempt);
        void loadProfiles(boot);
        void loadRaceSchedules(boot);
        if (!startupChecksDone) {
          startupChecksDone = true;
          if (snapshot.update.state === "installed") {
            get().showToast("ok", `已经更新到 ${snapshot.update.version}`);
          } else if (snapshot.update.state === "failed") {
            get().showToast("warn", `没能更新到 ${snapshot.update.version}，现在还是原来的版本。原因见“设置 > 关于”`);
          }
          // A browser keeps choices of its own. The window looks after versions and notices.
          if (get().autoCheckUpdates && hasTauriRuntime()) {
            void get().checkUpdate(true);
            void get().refreshNotices(true);
          }
        }
      } catch (err) {
        if (attempt !== connectAttempt) return;
        if (wasLost) scheduleReconnect();
        else set({ connection: "offline", connectError: describeError("启动后台服务", err) });
      }
    },

    enterDemo: async () => {
      const attempt = ++connectAttempt;
      window.clearTimeout(reconnectTimer);
      closeSocket();
      const { createDemoState } = await import("../lib/demoData");
      if (attempt !== connectAttempt) return;
      set({ connection: "demo", bootstrap: null, ...createDemoState() });
    },

    setTheme: (theme) => {
      applyTheme(theme);
      set({ theme });
    },

    openTab: (activeTab, section) =>
      set(section ? { activeTab, cultivationSection: section } : { activeTab }),

    setCompactHud: (compactHud) => {
      set({ compactHud });
      requestCompactHud(compactHud).catch((err: unknown) => {
        set({ compactHud: !compactHud });
        reportError("切换小窗", err);
      });
    },

    openGuide: () => set({ guideOpen: true }),
    finishGuide: () => {
      writeStorage(GUIDE_KEY, "1");
      set({ guideOpen: false, guideSeen: true });
    },

    requestConfirm: (confirm) => set({ confirm }),
    closeConfirm: () => set({ confirm: null }),

    showToast: (tone, text, detail) => {
      const id = ++toastSeq;
      set({ toast: { id, tone, text, detail } });
      // Errors stay until dismissed; they usually need an action.
      if (tone !== "error") {
        window.setTimeout(() => {
          if (get().toast?.id === id) set({ toast: null });
        }, 4000);
      }
    },
    dismissToast: () => {
      if (saveFailure && get().toast?.id === saveFailure.toastId) saveFailure = null;
      set({ toast: null });
    },

    updateConfig: async (updater, announce) => {
      const before = get().config;
      const owner = before.ops.active_profile;
      const changed = updater(before);
      const fields = editedFields(before, changed);
      set({ config: changed });
      if (get().connection === "demo") return true;
      const boot = requireEngine();
      if (!boot) return false;
      let saved = false;
      await enqueueSave(async () => {
        try {
          await editProfile(boot, owner, async (current, rev) => {
            const next = updater(current);
            const answer = await postConfig(boot, next, rev);
            confirmedConfig = next;
            configRev = rev + 1;
            applySnapshot(answer);
          });
          saved = true;
          if (saveFailure) {
            for (const field of fields) saveFailure.fields.delete(field);
            if (!saveFailure.fields.size) saveFailure = null;
          }
          if (!saveFailure) {
            clearError();
            if (announce) get().showToast("ok", announce);
          }
        } catch (err) {
          const failed = saveFailure?.fields ?? new Set<string>();
          for (const field of fields) failed.add(field);
          // The response body may contain settings. Only display the API status and code.
          const detail = err instanceof HttpError ? `HTTP ${err.status} ${err.code ?? ""}`.trim() : undefined;
          const toastId = explainRollback(describeError("保存设置", err).text, detail);
          saveFailure = { fields: failed, toastId, detail };
        }
      });
      return saved;
    },

    startCareer: () => start("开始养成", (boot) => postRunAction(boot, "start")),
    startDaily: (action) => start("开始日常", (boot) => postDailyAction(boot, action)),
    resume: () => start("继续", (boot) => postRunAction(boot, "start")),
    pause: () => halt("pause"),
    stop: () => halt("stop"),
    setFollow: async (enabled) => {
      await saveQueue;
      return control(enabled ? "跟随建议" : "结束跟随", (boot) => postFollow(boot, enabled));
    },
    resetDaily: () => control("重置今日进度", postDailyReset),
    setDevice: (action, index) =>
      control(action === "connect" ? "连接模拟器" : "断开模拟器", (boot) =>
        postDeviceAction(boot, action, index ?? get().config.device.instance_index),
      ),

    resolvePendingTransaction: async (review) => {
      const boot = requireEngine();
      if (!boot) return null;
      try {
        applySnapshot(await postResolveTransaction(boot, review));
        get().showToast("ok", "已记录，脚本没有重新点击。要接着做，请点“继续”或重新开始。");
        return null;
      } catch (err) {
        return describeError("记录结果", err);
      }
    },

    refreshInstances: async () => {
      const { bootstrap: boot } = get();
      if (!boot) return;
      try {
        await loadInstances(boot);
      } catch (err) {
        reportError("查找模拟器", err);
      }
    },

    refreshLogs: async () => {
      const { bootstrap: boot } = get();
      if (!boot) return;
      try {
        set({ logs: (await fetchDiagnosticLogs(boot)).events });
      } catch (err) {
        reportError("读取运行记录", err);
      }
    },

    switchProfile: async (name) => {
      const boot = requireEngine();
      if (!boot) return;
      const owner = get().config.ops.active_profile;
      await enqueueSave(async () => {
        if (!canUseSavedSettings("暂未切换方案")) return;
        try {
          await changeProfile(boot, owner, name, "switch");
          get().showToast("ok", `已换成方案“${name}”`);
        } catch (err) {
          reportError(`换成方案“${name}”`, err);
        }
      });
    },

    saveProfileAs: async (name) => {
      const boot = requireEngine();
      if (!boot) return;
      const owner = get().config.ops.active_profile;
      await enqueueSave(async () => {
        if (!canUseSavedSettings("暂未另存方案")) return;
        try {
          await changeProfile(boot, owner, name, "copy");
          get().showToast("ok", `已存为方案“${name}”`);
        } catch (err) {
          reportError("保存方案", err);
        }
      });
    },

    removeProfile: async (name) => {
      const boot = requireEngine();
      if (!boot) return;
      try {
        set({ profiles: (await deleteProfile(boot, name)).profiles });
      } catch (err) {
        reportError("删除方案", err);
      }
    },

    exportProfileForShare: async (name) => {
      const boot = requireEngine();
      if (!boot || !(await settingsReady("暂未导出方案"))) return;
      try {
        if (!(await saveJsonFile(`${name}.curren-profile.json`, await fetchProfileShare(boot, name)))) return;
        get().showToast("ok", `已导出方案“${name}”，已自动去掉通知密钥和本机路径`);
      } catch (err) {
        reportError("导出方案", err);
      }
    },

    importProfilesFromJson: async (raw) => {
      const boot = requireEngine();
      if (!boot || !(await settingsReady("暂未导入方案"))) return false;
      try {
        const parsed = JSON.parse(raw) as Record<string, unknown>;
        const bundle =
          parsed && typeof parsed === "object" && "bundle" in parsed && parsed.bundle && typeof parsed.bundle === "object"
            ? (parsed.bundle as Record<string, unknown>)
            : parsed;
        const { profiles } = await importProfilesBundle(boot, bundle);
        set({ profiles });
        await reloadConfig(boot, (err) => void reportError("读取设置", err));
        get().showToast("ok", "方案已导入");
        return true;
      } catch (err) {
        reportError("导入方案", err);
        return false;
      }
    },

    saveRaceSchedulePreset: async (name, turns) => {
      const boot = requireEngine();
      if (!boot) return false;
      try {
        const { schedules } = await saveRaceSchedule(boot, name, turns);
        set({ raceSchedules: schedules });
        get().showToast("ok", `已存为赛程“${name}”`);
        return true;
      } catch (err) {
        reportError("保存赛程", err);
        return false;
      }
    },

    deleteRaceSchedulePreset: async (name) => {
      const boot = requireEngine();
      if (!boot) return;
      try {
        const { schedules } = await deleteRaceSchedule(boot, name);
        set({ raceSchedules: schedules });
      } catch (err) {
        reportError("删除赛程", err);
      }
    },

    setAutoCheckUpdates: (enabled) => {
      writeStorage(NO_UPDATE_CHECK_KEY, enabled ? "0" : "1");
      set({ autoCheckUpdates: enabled });
    },

    checkUpdate: async (silent = false) => {
      const boot = get().bootstrap;
      if (!boot || get().connection === "demo") return;
      set((s) => ({ update: { ...s.update, state: "checking", current: boot.version } }));
      try {
        const res = await postUpdateCheck(boot);
        set({
          update: {
            state: res.newer ? "newer" : "current",
            current: res.current,
            newer: res.newer,
            releaseUrl: res.release_url,
          },
        });
        // Asking by hand brings a skipped version back.
        if (!silent && get().skippedUpdate !== null) {
          writeStorage(SKIPPED_UPDATE_KEY, "");
          set({ skippedUpdate: null });
        }
        const { autoDownloadUpdates, skippedUpdate, snapshot } = get();
        const { state, version, can_install } = snapshot.update;
        // The start after a failed installation says so, instead of offering the same again at once.
        const justFailed = silent && state === "failed" && version === res.newer;
        if (res.newer && res.newer !== skippedUpdate && autoDownloadUpdates && hasTauriRuntime() && can_install && !justFailed) {
          await postUpdateDownload(boot, res.newer).catch((err: unknown) => {
            if (!silent) reportError("下载更新", err);
          });
        }
      } catch {
        set((s) => ({
          update: { ...s.update, state: silent ? "idle" : "failed", current: boot.version },
        }));
      }
    },

    setAutoDownloadUpdates: (enabled) => {
      writeStorage(NO_UPDATE_DOWNLOAD_KEY, enabled ? "0" : "1");
      set({ autoDownloadUpdates: enabled });
    },

    downloadUpdate: async (version) => {
      const boot = requireEngine();
      if (boot) await postUpdateDownload(boot, version).catch((err: unknown) => reportError("下载更新", err));
    },

    retryUpdate: async () => {
      await get().checkUpdate(true);
      const { update, snapshot } = get();
      const version = update.newer ?? snapshot.update.version;
      if (version) await get().downloadUpdate(version);
    },

    cancelUpdate: async () => {
      const boot = requireEngine();
      if (boot) await postUpdateCancel(boot).catch((err: unknown) => reportError("取消下载", err));
    },

    installUpdate: async () => {
      const boot = requireEngine();
      if (!boot || !(await settingsReady("暂未重启更新"))) return;
      await postUpdateInstall(boot).catch((err: unknown) => {
        // The program may be gone before it has answered.
        if (err instanceof HttpError) reportError("更新", err);
      });
    },

    skipUpdate: (version) => {
      writeStorage(SKIPPED_UPDATE_KEY, version);
      set({ skippedUpdate: version });
    },

    refreshNotices: async (silent = false) => {
      const boot = get().bootstrap;
      if (!boot || get().connection === "demo") return;
      try {
        const { items } = await fetchNotices(boot);
        set({ notices: items });
      } catch (err) {
        if (!silent) reportError("读取公告", err);
      }
    },

    dismissNotice: (id) => {
      const next = Array.from(new Set([...get().dismissedNoticeIds, id])).slice(-50);
      writeStorage(DISMISSED_NOTICES_KEY, JSON.stringify(next));
      set({ dismissedNoticeIds: next });
    },

    sendTestNotification: async () => {
      const boot = requireEngine();
      const owner = get().config.ops.active_profile;
      if (!boot || !(await settingsReady("未发送测试通知"))) return;
      try {
        if (owner !== confirmedConfig?.ops.active_profile) throw new HttpError(409, "config_outdated", "");
        const { delivered } = await postTestWebhook(boot, configRev);
        if (delivered) get().showToast("ok", "测试通知已送达");
        else get().showToast("warn", "请先填写 PushPlus token 或 Webhook 地址");
      } catch (err) {
        if (err instanceof HttpError && err.code === "config_outdated") await reloadConfig(boot);
        reportError("发送测试通知", err);
      }
    },
  };
});
