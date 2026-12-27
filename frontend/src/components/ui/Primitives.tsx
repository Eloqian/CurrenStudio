import { useEffect, useState, type ReactNode } from "react";
import { AlertTriangle, ChevronDown, Info, Search, type LucideIcon } from "lucide-react";
import type { ConfirmRequest } from "../../store/useStudioStore";

export type BadgeTone = "coral" | "mint" | "gold" | "sky" | "danger" | "neutral";
const BADGE_STYLES: Record<BadgeTone, { bg: string; border: string; color: string }> = {
  coral: {
    bg: "var(--cs-primary-soft)",
    border: "var(--cs-primary-border)",
    color: "var(--cs-primary-text)",
  },
  mint: {
    bg: "var(--cs-mint-soft)",
    border: "var(--cs-mint-border)",
    color: "var(--cs-mint-text)",
  },
  gold: {
    bg: "var(--cs-gold-soft)",
    border: "var(--cs-gold-border)",
    color: "var(--cs-gold-text)",
  },
  sky: {
    bg: "var(--cs-sky-soft)",
    border: "var(--cs-sky-border)",
    color: "var(--cs-sky-text)",
  },
  danger: {
    bg: "var(--cs-danger-soft)",
    border: "var(--cs-danger-border)",
    color: "var(--cs-danger-text)",
  },
  neutral: {
    bg: "var(--cs-inset)",
    border: "var(--cs-border)",
    color: "var(--cs-ink-muted)",
  },
};

export function Badge({
  tone = "neutral",
  children,
  className = "",
}: {
  tone?: BadgeTone;
  children: ReactNode;
  className?: string;
}) {
  const st = BADGE_STYLES[tone];
  return (
    <span
      className={`inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-semibold leading-4 tracking-[0.01em] whitespace-nowrap ${className}`}
      style={{ backgroundColor: st.bg, border: `1px solid ${st.border}`, color: st.color }}
    >
      {children}
    </span>
  );
}

export function Card({
  children,
  className = "",
  hero = false,
}: {
  children: ReactNode;
  className?: string;
  /** Accent for the one card that matters most on a page. */
  hero?: boolean;
}) {
  return <div className={`cs-card ${hero ? "cs-card-hero" : ""} ${className}`}>{children}</div>;
}

/** Icon on a tinted square, used in front of titles. */
export function IconTile({ icon: Icon, tone = "coral" }: { icon: LucideIcon; tone?: BadgeTone }) {
  const st = BADGE_STYLES[tone];
  return (
    <span
      className="inline-flex w-9 h-9 shrink-0 items-center justify-center rounded-xl"
      style={{ backgroundColor: st.bg, border: `1px solid ${st.border}`, color: st.color }}
    >
      <Icon className="w-[18px] h-[18px]" />
    </span>
  );
}

export function SectionTitle({
  title,
  subtitle,
  icon,
  tone,
  action,
}: {
  title: string;
  subtitle?: string;
  icon?: LucideIcon;
  tone?: BadgeTone;
  action?: ReactNode;
}) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-3">
      <div className="min-w-0 flex items-center gap-3">
        {icon && <IconTile icon={icon} tone={tone} />}
        <div className="min-w-0">
          <h3 className="text-[15px] font-extrabold tracking-tight" style={{ color: "var(--cs-ink)" }}>
            {title}
          </h3>
          {subtitle && (
            <p className="text-[12px] leading-snug mt-0.5" style={{ color: "var(--cs-ink-muted)" }}>
              {subtitle}
            </p>
          )}
        </div>
      </div>
      {action && <div className="shrink-0 flex items-center gap-1.5">{action}</div>}
    </div>
  );
}

export function Toggle({
  checked,
  onChange,
  label,
  disabled = false,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className="relative inline-flex h-[22px] w-[40px] shrink-0 items-center rounded-full transition-colors duration-150 cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed focus-visible:outline-2 focus-visible:outline-offset-2"
      style={{
        backgroundColor: checked ? "var(--cs-primary)" : "var(--cs-inset)",
        border: `1px solid ${checked ? "transparent" : "var(--cs-border-strong)"}`,
        outlineColor: "var(--cs-primary)",
      }}
    >
      <span
        className="inline-block h-4 w-4 rounded-full bg-white shadow-sm transition-transform duration-150"
        style={{ transform: checked ? "translateX(20px)" : "translateX(2px)" }}
      />
    </button>
  );
}

export function SegmentedTabs<T extends string>({
  value,
  onChange,
  items,
}: {
  value: T;
  onChange: (next: T) => void;
  items: readonly { id: T; label: string; icon?: LucideIcon; count?: number }[];
}) {
  return (
    <div
      className="inline-flex flex-wrap items-center gap-1 p-1 rounded-2xl"
      style={{ backgroundColor: "var(--cs-inset)", border: "1px solid var(--cs-border)" }}
    >
      {items.map((item) => {
        const active = item.id === value;
        return (
          <button
            key={item.id}
            type="button"
            aria-pressed={active}
            onClick={() => onChange(item.id)}
            className="inline-flex items-center gap-1.5 rounded-xl px-3.5 py-2 text-[13px] font-semibold transition-colors cursor-pointer"
            style={{
              backgroundColor: active ? "var(--cs-surface)" : "transparent",
              color: active ? "var(--cs-primary-text)" : "var(--cs-ink-muted)",
              border: `1px solid ${active ? "var(--cs-primary-border)" : "transparent"}`,
              boxShadow: active ? "var(--cs-shadow-sm)" : undefined,
            }}
          >
            {item.icon && <item.icon className="w-4 h-4" />}
            {item.label}
            {!!item.count && (
              <span
                className="cs-bib-num min-w-[18px] rounded-full px-1.5 py-0.5 text-center text-[10.5px]"
                style={{ backgroundColor: active ? "var(--cs-primary-soft)" : "var(--cs-surface)" }}
              >
                {item.count}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}

/** Settings most people never need, closed until asked for. */
export function CollapsibleSection({
  title,
  subtitle,
  icon,
  tone = "neutral",
  children,
}: {
  title: string;
  subtitle: string;
  icon?: LucideIcon;
  tone?: BadgeTone;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  return (
    <div className="cs-card overflow-hidden">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className="w-full flex items-center gap-3 px-5 py-3.5 text-left cursor-pointer hover:bg-[var(--cs-surface-elevated)]"
      >
        {icon && <IconTile icon={icon} tone={tone} />}
        <span className="min-w-0 flex-1">
          <span className="block text-[14px] font-extrabold tracking-tight" style={{ color: "var(--cs-ink)" }}>
            {title}
          </span>
          <span className="block text-[11.5px] leading-snug mt-0.5" style={{ color: "var(--cs-ink-muted)" }}>
            {subtitle}
          </span>
        </span>
        <ChevronDown
          className="w-4 h-4 shrink-0 transition-transform duration-200"
          style={{ color: "var(--cs-ink-muted)", transform: open ? "rotate(180deg)" : undefined }}
        />
      </button>
      {open && <div className="px-5 pb-5 pt-3 border-t cs-divider cs-fade-in">{children}</div>}
    </div>
  );
}

export function SettingRow({
  title,
  description,
  control,
}: {
  title: string;
  description?: string;
  control: ReactNode;
}) {
  return (
    <div className="cs-row">
      <div className="min-w-0 flex-1 pr-2">
        <span className="text-[12.5px] font-semibold leading-snug" style={{ color: "var(--cs-ink)" }}>
          {title}
        </span>
        {description && (
          <p className="text-[11.5px] leading-relaxed mt-0.5" style={{ color: "var(--cs-ink-muted)" }}>
            {description}
          </p>
        )}
      </div>
      <div className="shrink-0 flex items-center gap-2 text-[12.5px]">{control}</div>
    </div>
  );
}

/** A setting that is on or off. */
export function ToggleRow({ title, description, checked, onChange }: {
  title: string;
  description?: string;
  checked: boolean;
  onChange: (next: boolean) => void;
}) {
  return <SettingRow title={title} description={description} control={<Toggle label={title} checked={checked} onChange={onChange} />} />;
}

/** A few choices side by side, exactly one of them on. */
export function ChoicePills<T extends string | number>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: T;
  options: readonly { value: T; label: string }[];
  onChange: (next: T) => void;
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className="inline-flex flex-wrap items-center gap-0.5 p-0.5 rounded-xl"
      style={{ backgroundColor: "var(--cs-inset)", border: "1px solid var(--cs-border)" }}
    >
      {options.map((option) => {
        const on = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            aria-pressed={on}
            onClick={() => onChange(option.value)}
            className="rounded-[9px] px-2.5 py-1 text-[12px] font-semibold cursor-pointer transition-colors"
            style={{
              backgroundColor: on ? "var(--cs-surface)" : "transparent",
              color: on ? "var(--cs-primary-text)" : "var(--cs-ink-muted)",
              boxShadow: on ? "var(--cs-shadow-sm)" : undefined,
            }}
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}

/** A setting whose control needs the full width. */
export function FieldBlock({
  title,
  description,
  children,
}: {
  title: string;
  description?: string;
  children: ReactNode;
}) {
  return (
    <div className="cs-row flex-col items-stretch gap-2">
      <div>
        <div className="text-[12.5px] font-semibold leading-snug" style={{ color: "var(--cs-ink)" }}>
          {title}
        </div>
        {description && (
          <p className="text-[11.5px] leading-relaxed mt-0.5" style={{ color: "var(--cs-ink-muted)" }}>
            {description}
          </p>
        )}
      </div>
      <div className="flex flex-wrap items-center gap-2">{children}</div>
    </div>
  );
}

/** The first pattern that matches gives the badge its color. */
const RANK_TIERS: readonly (readonly [RegExp, string])[] = [
  [/^U[SAB]/, "prism"],
  [/^U/, "over"],
  [/^S/, "s"],
  [/^A/, "a"],
  [/^B/, "b"],
  [/^C/, "c"],
  [/^D/, "d"],
];

/** Stat rank in the game's letters, such as SS+ or UG3. */
export function StatRankSeal({ rank }: { rank: string }) {
  const tier = RANK_TIERS.find(([pattern]) => pattern.test(rank))?.[1] ?? "low";
  return (
    <span
      className="inline-flex items-center justify-center cs-bib-num min-w-[24px] h-[18px] px-1 text-[9.5px] rounded-md whitespace-nowrap"
      style={{
        background: `var(--cs-rank-${tier}-bg)`,
        border: `1px solid var(--cs-rank-${tier}-border)`,
        color: `var(--cs-rank-${tier}-text)`,
      }}
    >
      {rank}
    </span>
  );
}

export function Notice({
  tone = "gold",
  children,
  action,
}: {
  tone?: "gold" | "danger" | "sky" | "mint";
  children: ReactNode;
  action?: ReactNode;
}) {
  const st = BADGE_STYLES[tone];
  const NoticeIcon = tone === "gold" || tone === "danger" ? AlertTriangle : Info;
  return (
    <div
      role={tone === "danger" ? "alert" : "status"}
      className="rounded-xl px-3.5 py-2.5 flex items-center justify-between gap-3 text-[12px] leading-relaxed"
      style={{ backgroundColor: st.bg, border: `1px solid ${st.border}`, color: st.color }}
    >
      <div className="flex items-start gap-2 min-w-0">
        <NoticeIcon className="w-4 h-4 shrink-0 mt-0.5" />
        <div className="min-w-0">{children}</div>
      </div>
      {action && <div className="shrink-0">{action}</div>}
    </div>
  );
}

/** What is being typed. It follows the saved value and is saved by the caller, on blur. */
export function useDraft(value: string): [string, (next: string) => void] {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  return [draft, setDraft];
}

export function SearchField({ value, onChange, label, className = "", autoFocus = false }: {
  value: string;
  onChange: (next: string) => void;
  label: string;
  className?: string;
  autoFocus?: boolean;
}) {
  return (
    <span className={`relative block ${className}`}>
      <Search className="w-3.5 h-3.5 absolute left-2.5 top-1/2 -translate-y-1/2" style={{ color: "var(--cs-ink-soft)" }} />
      <input
        autoFocus={autoFocus}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={label}
        aria-label={label}
        className="cs-input w-full"
        style={{ paddingLeft: 30 }}
      />
    </span>
  );
}

/** Commits on blur or Enter, so half-typed numbers are never saved. */
export function NumberField({
  value,
  min,
  max,
  onCommit,
  label,
  className = "w-[76px]",
}: {
  value: number;
  min: number;
  max: number;
  onCommit: (next: number) => void;
  label: string;
  className?: string;
}) {
  const [draft, setDraft] = useDraft(String(value));

  const commit = () => {
    const parsed = Number(draft);
    if (draft.trim() === "" || !Number.isFinite(parsed)) {
      setDraft(String(value));
      return;
    }
    const next = Math.min(max, Math.max(min, Math.round(parsed)));
    setDraft(String(next));
    if (next !== value) onCommit(next);
  };

  return (
    <input
      type="number"
      min={min}
      max={max}
      value={draft}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
      }}
      className={`cs-input text-right cs-score-num font-bold py-1 ${className}`}
      aria-label={label}
    />
  );
}

export function SelectField<T extends string | number>({
  value,
  options,
  onChange,
  label,
}: {
  value: T;
  options: readonly { value: T; label: string }[];
  onChange: (next: T) => void;
  label: string;
}) {
  return (
    <select
      value={String(value)}
      onChange={(e) => {
        const picked = options.find((option) => String(option.value) === e.target.value);
        if (picked) onChange(picked.value);
      }}
      className="cs-select py-1 text-[12px]"
      aria-label={label}
    >
      {options.map((option) => (
        <option key={option.value} value={String(option.value)}>
          {option.label}
        </option>
      ))}
    </select>
  );
}

/** A window over the page. Escape closes it when `onClose` is given. The page behind has to be inert. */
export function Dialog({ title, note, onClose, wide = false, children }: {
  title: string;
  note?: string;
  onClose?: () => void;
  wide?: boolean;
  children: ReactNode;
}) {
  useEffect(() => {
    if (!onClose) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);
  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-4"
      style={{ backgroundColor: "rgba(16, 11, 20, 0.62)" }}
      role="dialog"
      aria-modal="true"
      aria-labelledby="cs-dialog-title"
    >
      <div className={`cs-card w-full p-6 flex flex-col gap-5 cs-fade-in ${wide ? "max-w-[560px]" : "max-w-md"}`}>
        <div className="flex items-start justify-between gap-3">
          <div>
            {note && (
              <p className="text-[11.5px] font-semibold mb-1" style={{ color: "var(--cs-ink-soft)" }}>
                {note}
              </p>
            )}
            <h2 id="cs-dialog-title" className="text-[17px] font-extrabold" style={{ color: "var(--cs-ink)" }}>
              {title}
            </h2>
          </div>
          {wide && onClose && (
            <button type="button" onClick={onClose} className="cs-btn cs-btn-ghost py-1">
              关闭
            </button>
          )}
        </div>
        {children}
      </div>
    </div>
  );
}

export function ConfirmDialog({ request, onClose }: { request: ConfirmRequest; onClose: () => void }) {
  return (
    <Dialog title={request.title} onClose={onClose}>
      <p className="text-[12.5px] leading-relaxed" style={{ color: "var(--cs-ink-muted)" }}>
        {request.description}
      </p>
      <div className="flex justify-end gap-2">
        <button type="button" autoFocus onClick={onClose} className="cs-btn cs-btn-secondary">
          取消
        </button>
        <button
          type="button"
          onClick={() => {
            request.onConfirm();
            onClose();
          }}
          className="cs-btn cs-btn-primary"
        >
          {request.confirmLabel}
        </button>
      </div>
    </Dialog>
  );
}
