import { Bell, ChevronDown, Eye, EyeOff, MoonStar, Send } from "lucide-react";
import { useState } from "react";
import { useSetting } from "../../lib/useSetting";
import { useStudioStore } from "../../store/useStudioStore";
import type { AppConfig } from "../../types/studio";
import { Card, CollapsibleSection, NumberField, SectionTitle, SelectField, SettingRow, Toggle, ToggleRow, useDraft } from "../ui/Primitives";

type Notifications = AppConfig["ops"]["notifications"];

const NOTIFY_ROWS: { key: Exclude<keyof Notifications, "webhook_url" | "pushplus_token">; title: string }[] = [
  { key: "notify_lifecycle", title: "暂停、被顶号或全部做完时" },
  { key: "notify_every_run_summary", title: "每跑完一局（含评价、五维与因子）" },
  { key: "notify_3star_factor", title: "留下的因子里有 3 星蓝色或红色时" },
];

/** Saved when it is left. A half-typed time would send the script to rest at once. */
function TimeField({ label, value, onCommit }: { label: string; value: string; onCommit: (next: string) => void }) {
  const [draft, setDraft] = useDraft(value);
  return (
    <input
      type="time"
      aria-label={label}
      value={draft}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={() => (draft ? draft !== value && onCommit(draft) : setDraft(value))}
      className="cs-input py-1"
    />
  );
}

function isValidPushPlusToken(raw: string): boolean {
  return raw.length <= 128 && !/\s/.test(raw);
}

function isValidWebhookUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw);
    if (parsed.username || parsed.password || !parsed.hostname) return false;
    if (parsed.protocol === "https:") return true;
    if (parsed.protocol === "http:") {
      const host = parsed.hostname.toLowerCase();
      return host === "127.0.0.1" || host === "localhost" || host === "[::1]" || host === "::1";
    }
    return false;
  } catch {
    return false;
  }
}

function PushPlusTokenField({ value, onCommit }: { value: string | null; onCommit: (next: string | null) => void }) {
  const [draft, setDraft] = useDraft(value ?? "");
  const [visible, setVisible] = useState(false);
  const [refused, setRefused] = useState(false);
  const dirty = (draft.trim() || null) !== (value ?? null);
  const commit = () => {
    const next = draft.trim() || null;
    const bad = next !== null && !isValidPushPlusToken(next);
    setRefused(bad);
    if (!bad && next !== (value ?? null)) onCommit(next);
  };
  return (
    <span className="flex flex-col gap-1">
      <span className="flex items-center gap-1.5">
        <input
          type={visible ? "text" : "password"}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => e.key === "Enter" && commit()}
          placeholder="粘贴 PushPlus 的 token"
          aria-label="PushPlus Token"
          autoComplete="off"
          className="cs-input w-[220px] py-1"
        />
        <button
          type="button"
          onClick={() => setVisible((v) => !v)}
          aria-label={visible ? "隐藏 token" : "显示 token"}
          title={visible ? "隐藏 token" : "显示 token"}
          className="cs-btn cs-btn-secondary px-2 py-1"
        >
          {visible ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />}
        </button>
        {dirty && (
          <button
            type="button"
            onMouseDown={(e) => e.preventDefault()}
            onClick={commit}
            className="cs-btn cs-btn-primary px-2.5 py-1 text-[12px]"
          >
            保存
          </button>
        )}
      </span>
      {refused && <span className="text-[11px]" style={{ color: "var(--cs-gold-text)" }}>token 格式不正确，不能包含空格或换行，没有保存</span>}
    </span>
  );
}

function WebhookField({ value, onCommit }: { value: string | null; onCommit: (next: string | null) => void }) {
  const [draft, setDraft] = useDraft(value ?? "");
  const [refused, setRefused] = useState(false);
  const commit = () => {
    const next = draft.trim() || null;
    const bad = next !== null && !isValidWebhookUrl(next);
    setRefused(bad);
    if (!bad && next !== value) onCommit(next);
  };
  return (
    <span className="flex flex-col gap-1">
      <input
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
        placeholder="https://... 或 http://127.0.0.1:端口/路径"
        aria-label="自定义 Webhook 地址"
        className="cs-input w-[260px] py-1"
      />
      {refused && (
        <span className="text-[11px]" style={{ color: "var(--cs-gold-text)" }}>
          远程地址请用 https://，只有本机才允许 http://，没有保存
        </span>
      )}
    </span>
  );
}

/** Breaks and recovery. */
export function RestCard() {
  const [ops, setOps] = useSetting("ops");
  const { scheduled_break: nightly, periodic_break: periodic } = ops;

  return (
    <Card className="p-5 flex flex-col gap-1">
      <SectionTitle icon={MoonStar} tone="mint" title="运行和休息" />
      <ToggleRow
        title="卡住或闪退时自动重启接着做"
        description="先重启游戏，还不行就重启这个模拟器，里面开着的别的程序也会关掉。模拟器被关掉也会重新打开并登录（每次开始最多 3 次），别的设备会被顶下线，想换设备玩请先点停止。一直过不去才会停。游戏提示账号在别的设备登录时，不会自动抢回来"
        checked={ops.auto_relaunch_game}
        onChange={(auto_relaunch_game) => setOps({ auto_relaunch_game })}
      />
      <SettingRow
        title="都做完以后"
        control={
          <SelectField
            label="都做完以后"
            value={ops.post_run.action}
            options={[
              { value: "keep_open", label: "留在游戏里" },
              { value: "close_app", label: "关掉游戏" },
            ]}
            onChange={(action) => setOps({ post_run: { ...ops.post_run, action } })}
          />
        }
      />
      <SettingRow
        title="每天固定时间休息"
        description="可以跨过半夜，例如 23:30 到 07:00"
        control={
          <>
            {nightly.enabled && (
              <>
                <TimeField
                  label="开始休息的时间"
                  value={nightly.start_hhmm}
                  onCommit={(start_hhmm) => setOps({ scheduled_break: { ...nightly, start_hhmm } })}
                />
                到
                <TimeField
                  label="结束休息的时间"
                  value={nightly.end_hhmm}
                  onCommit={(end_hhmm) => setOps({ scheduled_break: { ...nightly, end_hhmm } })}
                />
              </>
            )}
            <Toggle
              label="每天固定时间休息"
              checked={nightly.enabled}
              onChange={(enabled) =>
                setOps({
                  scheduled_break: {
                    enabled,
                    start_hhmm: nightly.start_hhmm || "23:30",
                    end_hhmm: nightly.end_hhmm || "07:00",
                  },
                })
              }
            />
          </>
        }
      />
      <SettingRow
        title="运行一段时间就休息"
        control={
          <>
            {periodic.enabled && (
              <>
                运行
                <NumberField
                  label="运行多少分钟"
                  value={periodic.run_minutes}
                  min={1}
                  max={1440}
                  onCommit={(run_minutes) => setOps({ periodic_break: { ...periodic, run_minutes } })}
                />
                分钟，休息
                <NumberField
                  label="休息多少分钟"
                  value={periodic.rest_minutes}
                  min={1}
                  max={1440}
                  onCommit={(rest_minutes) => setOps({ periodic_break: { ...periodic, rest_minutes } })}
                />
                分钟
              </>
            )}
            <Toggle
              label="运行一段时间就休息"
              checked={periodic.enabled}
              onChange={(enabled) => setOps({ periodic_break: { ...periodic, enabled } })}
            />
          </>
        }
      />
    </Card>
  );
}

function notificationSubtitle(pushplus: boolean, webhook: boolean): string {
  if (pushplus && webhook) return "已开启微信推送（PushPlus）和自定义 Webhook";
  if (pushplus) return "已开启微信推送（PushPlus）";
  if (webhook) return "已配置自定义 Webhook";
  return "支持微信推送（PushPlus）和自定义 Webhook，填好后可在手机收提醒";
}

export function NotificationsCard() {
  const notifications = useStudioStore((s) => s.config.ops.notifications);
  const updateConfig = useStudioStore((s) => s.updateConfig);
  const testNotification = useStudioStore((s) => s.sendTestNotification);
  const [guideOpen, setGuideOpen] = useState(false);
  const [sending, setSending] = useState(false);
  const hasPushPlus = Boolean(notifications.pushplus_token?.trim());
  const hasWebhook = Boolean(notifications.webhook_url?.trim());
  const hasChannel = hasPushPlus || hasWebhook;
  // A second window can change the token while this one edits a reminder.
  const set = (change: Partial<Notifications>) => void updateConfig((config) => ({
    ...config, ops: { ...config.ops, notifications: { ...config.ops.notifications, ...change } },
  }));

  const handleTest = async () => {
    setSending(true);
    try {
      await testNotification();
    } finally {
      setSending(false);
    }
  };

  return (
    <CollapsibleSection
      icon={Bell}
      tone={hasChannel ? "mint" : "neutral"}
      title="通知"
      subtitle={notificationSubtitle(hasPushPlus, hasWebhook)}
    >
      <SettingRow
        title="微信推送（PushPlus Token）"
        description="用微信公众号【pushplus 推送加】在手机微信收消息，填好 token 即可使用"
        control={
          <PushPlusTokenField
            value={notifications.pushplus_token ?? null}
            onCommit={(pushplus_token) => set({ pushplus_token })}
          />
        }
      />
      <div className="pb-2">
        <button
          type="button"
          onClick={() => setGuideOpen((o) => !o)}
          className="inline-flex items-center gap-1 text-[12px] font-medium cursor-pointer"
          style={{ color: "var(--cs-primary-text)" }}
        >
          <ChevronDown
            className="w-3.5 h-3.5 transition-transform duration-150"
            style={{ transform: guideOpen ? "rotate(180deg)" : "rotate(0deg)" }}
          />
          怎么获取 PushPlus token？
        </button>
        {guideOpen && (
          <ol
            className="mt-2 rounded-xl px-3.5 py-2.5 text-[12px] leading-relaxed list-decimal list-inside space-y-0.5"
            style={{
              backgroundColor: "var(--cs-inset)",
              border: "1px solid var(--cs-border)",
              color: "var(--cs-ink-muted)",
            }}
          >
            <li>微信搜索并关注公众号 <strong>pushplus 推送加</strong></li>
            <li>在公众号聊天框发送 <strong>激活消息</strong>，再发送 <strong>token</strong></li>
            <li>复制公众号回复的那串 token，粘贴到上面的输入框</li>
            <li>勾选下方提醒时机，点 <strong>发一条试试</strong>，微信收到消息即配置成功</li>
          </ol>
        )}
      </div>
      <SettingRow
        title="自定义 Webhook（可选）"
        description="支持任意远程 https:// 地址，或本机 http://127.0.0.1 / http://localhost 地址"
        control={<WebhookField value={notifications.webhook_url} onCommit={(webhook_url) => set({ webhook_url })} />}
      />
      {hasChannel && (
        <>
          {NOTIFY_ROWS.map(({ key, title }) => (
            <ToggleRow key={key} title={title} checked={notifications[key]} onChange={(on) => set({ [key]: on })} />
          ))}
          <div className="pt-2">
            <button
              type="button"
              disabled={sending}
              onClick={() => void handleTest()}
              className="cs-btn cs-btn-secondary inline-flex items-center gap-1.5"
            >
              <Send className="w-3.5 h-3.5" />
              {sending ? "发送中…" : "发一条试试"}
            </button>
          </div>
        </>
      )}
    </CollapsibleSection>
  );
}
