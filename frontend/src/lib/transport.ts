import type {
  AppConfig,
  AppNotice,
  BootstrapInfo,
  CatalogItemMap,
  CatalogKind,
  DailyAction,
  DiagnosticEvent,
  EnginePublicSnapshot,
  FrameHeader,
  MuMuInstanceInfo,
  PendingTxReviewRequest,
  RaceSchedulesMap,
} from "../types/studio";

interface TauriInternals {
  invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T>;
}

declare global {
  interface Window {
    __TAURI_INTERNALS__?: TauriInternals;
  }
}

export function hasTauriRuntime(): boolean {
  return typeof window !== "undefined" && typeof window.__TAURI_INTERNALS__?.invoke === "function";
}

type WindowCommand = "minimize" | "toggle_maximize" | "close" | "start_dragging" | "is_maximized";

/** The same page in the player's own browser, on this computer only. */
export const openInBrowser = (): Promise<void> => invokeTauri<void>("open_in_browser");

/** Acts on the desktop window that shows this page. */
export const windowCommand = <T = void>(command: WindowCommand): Promise<T> =>
  invokeTauri<T>(`plugin:window|${command}`);

export async function invokeTauri<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!window.__TAURI_INTERNALS__?.invoke) {
    throw new Error("desktop runtime is not available");
  }
  return window.__TAURI_INTERNALS__.invoke<T>(cmd, args);
}

const BOOTSTRAP_STORAGE_KEY = "curren_studio_bootstrap";
let pendingLaunchExchange: Promise<BootstrapInfo> | null = null;

function readCachedBootstrap(origin: string): BootstrapInfo | null {
  try {
    const raw = sessionStorage.getItem(BOOTSTRAP_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<BootstrapInfo>;
    if (
      typeof parsed.control_token === "string" &&
      parsed.control_token.length > 0 &&
      parsed.api_base_url === origin
    ) {
      return parsed as BootstrapInfo;
    }
  } catch {
    // Ignore invalid cached session state.
  }
  return null;
}

async function exchangeLaunchCode(origin: string, launchCode: string): Promise<BootstrapInfo> {
  const res = await fetch(`${origin}/_ui/bootstrap`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ code: launchCode }),
  });
  if (!res.ok) throw await readHttpError(res);
  const boot = (await res.json()) as BootstrapInfo;
  try {
    sessionStorage.setItem(BOOTSTRAP_STORAGE_KEY, JSON.stringify(boot));
  } catch {
    // Ignore storage quota restrictions.
  }
  return boot;
}

export async function fetchBootstrapInfo(): Promise<BootstrapInfo> {
  if (hasTauriRuntime()) return invokeTauri<BootstrapInfo>("get_bootstrap_info");
  if (pendingLaunchExchange) return pendingLaunchExchange;

  // In a browser: the program opens the page with a one-time launch code.
  const { hash, origin, pathname, search } = window.location;
  const launchCode = new URLSearchParams(hash.slice(1)).get("launch");
  if (launchCode) {
    window.history.replaceState(null, "", pathname + search);
    pendingLaunchExchange = exchangeLaunchCode(origin, launchCode).finally(() => {
      pendingLaunchExchange = null;
    });
    return pendingLaunchExchange;
  }

  const cached = readCachedBootstrap(origin);
  if (!cached) throw new Error("no launch code and no saved session");
  return cached;
}

const REQUEST_TIMEOUT_MS = 5000;

export class HttpError extends Error {
  constructor(
    readonly status: number,
    /** Stable code from docs/API_CONTRACT.md, or null when the body is not an API error. */
    readonly code: string | null,
    readonly detail: string,
  ) {
    super(`HTTP ${status} ${code ?? ""} ${detail}`.trim());
    this.name = "HttpError";
  }
}

async function readHttpError(res: Response): Promise<HttpError> {
  const body = await res.text();
  try {
    const parsed = JSON.parse(body) as { code?: unknown; detail?: unknown };
    if (typeof parsed.code === "string") {
      return new HttpError(res.status, parsed.code, String(parsed.detail ?? ""));
    }
  } catch {
    // Not JSON: keep the body as detail.
  }
  return new HttpError(res.status, null, body);
}

async function request<T>(
  boot: BootstrapInfo,
  method: "GET" | "POST" | "DELETE",
  path: string,
  payload?: unknown,
  timeoutMs: number = REQUEST_TIMEOUT_MS,
): Promise<T> {
  const headers: Record<string, string> = { Authorization: `Bearer ${boot.control_token}` };
  const init: RequestInit = { method, headers, signal: AbortSignal.timeout(timeoutMs) };
  if (payload !== undefined) {
    headers["Content-Type"] = "application/json";
    init.body = JSON.stringify(payload);
  }
  const res = await fetch(`${boot.api_base_url}${path}`, init);
  if (!res.ok) throw await readHttpError(res);
  return (await res.json()) as T;
}

const get = <T>(boot: BootstrapInfo, path: string) => request<T>(boot, "GET", path);

const post = (boot: BootstrapInfo, path: string, payload: unknown = null) =>
  request<EnginePublicSnapshot>(boot, "POST", path, payload);

export const fetchEngineState = (boot: BootstrapInfo) =>
  get<EnginePublicSnapshot>(boot, "/api/state");

export const fetchConfig = (boot: BootstrapInfo) => get<AppConfig>(boot, "/api/config");

export const fetchInstances = (boot: BootstrapInfo) =>
  get<MuMuInstanceInfo[]>(boot, "/api/instances");

export const fetchDiagnosticsExport = (boot: BootstrapInfo) =>
  get<Record<string, unknown>>(boot, "/api/diagnostics/export");

export const fetchDiagnosticLogs = (boot: BootstrapInfo) =>
  get<{ events: DiagnosticEvent[]; dropped_events: number }>(boot, "/api/logs");

export const fetchProfiles = (boot: BootstrapInfo) =>
  get<{ active: string; profiles: string[] }>(boot, "/api/profiles");

const profilePath = (name: string) => `/api/profiles/${encodeURIComponent(name)}`;

export const fetchProfile = (boot: BootstrapInfo, name: string) =>
  get<AppConfig>(boot, profilePath(name));

export const saveProfile = (boot: BootstrapInfo, name: string, config: AppConfig, rev: number) =>
  request<{ saved: string; profiles: string[] }>(boot, "POST", `${profilePath(name)}?rev=${rev}`, config);

export const deleteProfile = (boot: BootstrapInfo, name: string) =>
  request<{ deleted: string; profiles: string[] }>(boot, "DELETE", profilePath(name));

export const fetchProfileShare = (boot: BootstrapInfo, name: string) =>
  get<{ name: string; bundle: Record<string, AppConfig> }>(boot, `${profilePath(name)}/share`);

export const importProfilesBundle = (boot: BootstrapInfo, bundle: Record<string, unknown> | string) =>
  request<{ profiles: string[] }>(boot, "POST", "/api/profiles/import", { bundle });

export const fetchRaceSchedules = (boot: BootstrapInfo) =>
  get<{ schedules: RaceSchedulesMap }>(boot, "/api/race-schedules");

const schedulePath = (name: string) => `/api/race-schedules/${encodeURIComponent(name)}`;

export const saveRaceSchedule = (boot: BootstrapInfo, name: string, target_races_by_turn: Record<string, number>) =>
  request<{ saved: string; schedules: RaceSchedulesMap }>(boot, "POST", schedulePath(name), { target_races_by_turn });

export const deleteRaceSchedule = (boot: BootstrapInfo, name: string) =>
  request<{ deleted: string; schedules: RaceSchedulesMap }>(boot, "DELETE", schedulePath(name));

export const postUpdateCheck = (boot: BootstrapInfo) =>
  request<{ current: string; newer: string | null; release_url: string }>(boot, "POST", "/api/update/check", null, 12000);

export const postUpdateDownload = (boot: BootstrapInfo, version: string) =>
  post(boot, "/api/update/download", { version });

export const postUpdateCancel = (boot: BootstrapInfo) => post(boot, "/api/update/cancel");

export const postUpdateInstall = (boot: BootstrapInfo) => post(boot, "/api/update/install");

export const fetchNotices = (boot: BootstrapInfo) =>
  request<{ items: AppNotice[] }>(boot, "GET", "/api/notices", undefined, 12000);

export async function openReleasePage(boot: BootstrapInfo | null, fallbackUrl?: string | null): Promise<void> {
  if (hasTauriRuntime()) {
    await invokeTauri<void>("open_release_page");
    return;
  }
  const url = fallbackUrl || (boot?.repository_url ? `${boot.repository_url.replace(/\/$/, "")}/releases/latest` : null);
  if (url) window.open(url, "_blank", "noopener,noreferrer");
}

export async function openAllowedUrl(url: string): Promise<void> {
  if (hasTauriRuntime()) {
    await invokeTauri<void>("open_repo_url", { url });
    return;
  }
  window.open(url, "_blank", "noopener,noreferrer");
}

/** Refused with `config_outdated` when the settings have changed since revision `rev`. */
export const postConfig = (boot: BootstrapInfo, config: AppConfig, rev: number) =>
  post(boot, `/api/config?rev=${rev}`, config);

export const postRunAction = (boot: BootstrapInfo, action: "start" | "pause" | "stop") =>
  post(boot, "/api/control/run", { action });

export const postDailyAction = (boot: BootstrapInfo, action: DailyAction) =>
  post(boot, "/api/control/daily", { action });

export const postDailyReset = (boot: BootstrapInfo) => post(boot, "/api/control/daily/reset");

export const postArtPackRetry = (boot: BootstrapInfo) => post(boot, "/api/catalog/art-pack/retry");

export const postFollow = (boot: BootstrapInfo, enabled: boolean) =>
  post(boot, "/api/control/follow", { enabled });

export const postDeviceAction = (
  boot: BootstrapInfo,
  action: "connect" | "disconnect",
  instance_index: number,
) => post(boot, "/api/control/device", { action, instance_index });

export const postResolveTransaction = (boot: BootstrapInfo, review: PendingTxReviewRequest) =>
  post(boot, "/api/control/transactions/resolve", review);

export const postTestWebhook = (boot: BootstrapInfo, rev: number) =>
  request<{ delivered: boolean }>(boot, "POST", `/api/control/notify/test?rev=${rev}`, null);

/** A picture of the game from the player's own folder, or null when it is not there. */
export async function fetchPicture(boot: BootstrapInfo, path: string): Promise<string | null> {
  const res = await fetch(`${boot.api_base_url}/api/catalog/${path}`, { headers: { Authorization: `Bearer ${boot.control_token}` } });
  return res.ok ? URL.createObjectURL(await res.blob()) : null;
}

export async function searchCatalog<K extends CatalogKind>(
  boot: BootstrapInfo,
  kind: K,
  filter: { id: number } | { query: string; limit: number },
): Promise<CatalogItemMap[K][]> {
  const params = new URLSearchParams({ kind });
  if ("id" in filter) {
    params.set("id", String(filter.id));
  } else {
    params.set("q", filter.query);
    params.set("limit", String(filter.limit));
  }
  const { items } = await get<{ items: CatalogItemMap[K][] }>(boot, `/api/catalog/search?${params}`);
  return items;
}

/** `degraded_attach_only`: the emulator runs as administrator, so only this window could be moved. */
export const requestDockWindow = () =>
  invokeTauri<{ ok: boolean; degraded_attach_only: boolean; message: string }>("dock_window", { mode: "split" });

export async function requestCompactHud(compact: boolean): Promise<void> {
  if (hasTauriRuntime()) await invokeTauri<void>("set_hud_compact_mode", { compact });
}

export function openAuthedWebSocket(url: string, token: string): WebSocket {
  const ws = new WebSocket(url);
  ws.addEventListener("open", () => ws.send(JSON.stringify({ type: "auth", token })));
  return ws;
}

export function decodeAtomicFramePayload(buffer: ArrayBuffer): {
  header: FrameHeader;
  blob: Blob;
} {
  const view = new DataView(buffer);
  if (buffer.byteLength < 4) {
    throw new Error("frame message is shorter than its length field");
  }
  const headerLen = view.getUint32(0, false);
  if (buffer.byteLength < 4 + headerLen) {
    throw new Error("frame message header is cut off");
  }
  const headerSlice = new Uint8Array(buffer, 4, headerLen);
  const headerJson = new TextDecoder("utf-8").decode(headerSlice);
  const header = JSON.parse(headerJson) as FrameHeader;
  const imgSlice = new Uint8Array(buffer, 4 + headerLen);
  return {
    header,
    blob: new Blob([imgSlice], { type: header.mime || "image/jpeg" }),
  };
}
