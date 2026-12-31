import { createContext, useContext, useEffect, useId, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { CARD_TYPES } from "../../lib/labels";
import type { FollowPartner } from "../../types/studio";

type Anchor = { id: string; box: DOMRect };
const Hints = createContext<{ active: Anchor | null; show: (next: Anchor | null) => void } | null>(null);

/** Hover and keyboard focus share a single tooltip across all five columns. */
export function PartnerHints({ children }: { children: ReactNode }) {
  const [active, show] = useState<Anchor | null>(null);
  useEffect(() => {
    if (!active) return;
    const close = () => show(null);
    window.addEventListener("scroll", close, true);
    window.addEventListener("resize", close);
    return () => {
      window.removeEventListener("scroll", close, true);
      window.removeEventListener("resize", close);
    };
  }, [active]);
  return <Hints.Provider value={{ active, show }}>{children}</Hints.Provider>;
}

function Partner({ person }: { person: FollowPartner }) {
  const id = useId();
  const { active, show } = useContext(Hints)!;
  const anchor = active?.id === id ? active.box : null;
  const open = (e: { currentTarget: HTMLElement }) => show({ id, box: e.currentTarget.getBoundingClientRect() });
  const close = () => { if (anchor) show(null); };
  const [broken, setBroken] = useState<string>();
  const type = person.card_type === null ? undefined : CARD_TYPES[person.card_type];
  const color = type?.color ?? "var(--cs-ink-soft)";
  const photo = person.name && person.portrait !== broken ? person.portrait : undefined;
  const name = person.name ?? "身份未确认";
  const bond = person.bond === null ? "羁绊未读到" : `羁绊 ${person.bond}`;
  const facts = [type?.label, bond, person.friendship && "友情训练", person.hint && "有技能提示"].filter(Boolean);

  return (
    <span
      className="cs-training-partner"
      role="img"
      tabIndex={0}
      aria-label={[name, ...facts].join("，")}
      onMouseEnter={open}
      onMouseLeave={close}
      onFocus={open}
      onBlur={close}
      onKeyDown={(e) => { if (e.key === "Escape") close(); }}
      style={{
        color, borderColor: color,
        boxShadow: person.friendship ? "0 0 0 2px var(--cs-gold)" : undefined,
      }}
    >
      {photo ? (
        <img
          src={`data:image/jpeg;base64,${photo}`}
          alt=""
          draggable={false}
          className="h-full w-full rounded-full object-cover"
          onError={() => setBroken(photo)}
        />
      ) : type?.label[0] ?? "?"}
      {person.hint && <span className="cs-training-hint" aria-hidden="true">!</span>}
      {anchor && createPortal(
        <span
          role="tooltip"
          className="pointer-events-none fixed z-[100] flex w-[180px] flex-col gap-1 rounded-xl border px-3 py-2 text-[12px] leading-snug"
          style={{
            left: Math.max(6, Math.min(window.innerWidth - 186, anchor.x + anchor.width / 2 - 90)),
            ...(anchor.top > 120 ? { bottom: window.innerHeight - anchor.top + 8 } : { top: anchor.bottom + 8 }),
            color: "var(--cs-ink)", background: "var(--cs-surface)", borderColor: "var(--cs-border)", boxShadow: "var(--cs-shadow)",
          }}
        >
          <span className="flex items-center gap-2">
            {photo && (
              <img
                src={`data:image/jpeg;base64,${photo}`}
                alt=""
                className="size-9 shrink-0 rounded-full border-2"
                style={{ borderColor: color }}
              />
            )}
            <span className="flex min-w-0 flex-col gap-0.5">
              <b className="text-[13px]">{name}</b>
              <span style={{ color: "var(--cs-ink-muted)" }}>{type?.label} {bond}</span>
            </span>
          </span>
          {(person.hint || person.friendship) && (
            <span className="flex gap-2 font-bold">
              {person.friendship && <span style={{ color: "var(--cs-gold-text)" }}>友情训练</span>}
              {person.hint && <span style={{ color: "var(--cs-danger-text)" }}>有技能提示</span>}
            </span>
          )}
        </span>,
        document.body,
      )}
    </span>
  );
}

/** The same five columns in the main window and the compact follow view. */
export function TrainingPartners({ partners }: { partners: FollowPartner[] }) {
  return (
    <span className="cs-training-partners">
      {partners.map((person, i) => <Partner key={`${i}-${person.name ?? person.card_type}`} person={person} />)}
    </span>
  );
}
