import { useState, type UIEvent } from "react";
import { Check, Plus, X } from "lucide-react";
import { CARD_TYPES, CATALOG_MISSING, RARITY_LABELS } from "../../lib/labels";
import { useCatalogItems, useCatalogSearch } from "../../lib/useCatalog";
import type { CatalogCard } from "../../types/studio";
import { CatalogArt, type ArtKind } from "./CatalogArt";
import { ChipGroup } from "./ChipGroup";
import { SearchField } from "./Primitives";

const characterOf = (item: CatalogCard) => item.character_name ?? item.name;
/** The outfit or the title of the card. */
const titleOf = (item: CatalogCard) => (item.nickname ? `${item.name}（${item.nickname}）` : item.name);

/** Search by name or picture and keep a list of ids. With max 1, a new pick replaces the old one. */
export function CatalogPicker({ kind, value, onChange, max = Infinity, placeholder }: {
  kind: ArtKind;
  value: readonly number[];
  onChange: (next: number[]) => void;
  max?: number;
  placeholder: string;
}) {
  const [open, setOpen] = useState(false);
  const itemOf = useCatalogItems(kind, value);
  const drop = (id: number) => onChange(value.filter((v) => v !== id));

  const pick = (id: number) => {
    if (max === 1) {
      onChange([id]);
      setOpen(false);
    } else if (value.includes(id)) drop(id);
    else onChange([...value, id]);
  };

  return (
    <div className="flex flex-col gap-2.5 min-w-0 w-full">
      <div className="flex flex-wrap items-stretch gap-2">
        {value.map((id, i) => (
          <Picked key={id} kind={kind} id={id} item={itemOf(id)} place={max > 1 ? i + 1 : null} onRemove={() => drop(id)} />
        ))}
        <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="cs-btn cs-btn-secondary self-center py-1.5 px-3 text-[12px]">
          {open ? <X className="w-3.5 h-3.5" /> : <Plus className="w-3.5 h-3.5" />}
          {open ? "收起" : max === 1 && value.length === 1 ? "换一个" : "添加"}
        </button>
      </div>
      {open && <Results kind={kind} placeholder={placeholder} taken={value} numbered={max > 1} onPick={pick} onClose={() => setOpen(false)} />}
    </div>
  );
}

function Picked({ kind, id, item, place, onRemove }: {
  kind: ArtKind;
  id: number;
  item?: CatalogCard;
  /** Its turn in a list that is tried in order. */
  place: number | null;
  onRemove: () => void;
}) {
  return (
    <span className="cs-inset inline-flex max-w-full items-center gap-3 p-2 pr-1.5" style={{ color: "var(--cs-ink)" }}>
      {place !== null && <span className="cs-bib-num text-[13px] pl-0.5" style={{ color: "var(--cs-ink-muted)" }}>{place}</span>}
      {item && <CatalogArt kind={kind} item={item} className={kind === "supports" ? "w-[54px]" : "w-[60px]"} />}
      <span className="min-w-0 max-w-[190px]">
        <span className="block truncate text-[13px] font-bold">{item ? characterOf(item) : `编号 ${id}`}</span>
        {item?.character_name && (
          <span className="mt-0.5 block text-[11px] leading-snug" style={{ color: "var(--cs-ink-muted)" }}>{titleOf(item)}</span>
        )}
      </span>
      <button type="button" onClick={onRemove} className="cs-btn cs-btn-ghost self-start p-1" aria-label={`移除${item ? characterOf(item) : `编号 ${id}`}`}>
        <X className="w-3.5 h-3.5" />
      </button>
    </span>
  );
}

const STATE_TEXT = {
  unavailable: CATALOG_MISSING,
  loading: "正在查找…",
  failed: "查找出错了，改一下名字再试。",
} as const;

/** Tiles added at a time while the list is scrolled. */
const PAGE = 60;
const TYPE_OPTIONS = CARD_TYPES.map(({ label }, value) => ({ value, label }));
const RARITY_OPTIONS = [3, 2, 1].map((value) => ({ value, label: RARITY_LABELS[value] }));

/** Tiles with a search box. Rendered only while open, so closed pickers never query. */
function Results({ kind, placeholder, taken, numbered, onPick, onClose }: {
  kind: ArtKind;
  placeholder: string;
  taken: readonly number[];
  numbered: boolean;
  onPick: (id: number) => void;
  onClose: () => void;
}) {
  const [query, setQuery] = useState("");
  const [types, setTypes] = useState<number[]>([]);
  const [rarities, setRarities] = useState<number[]>([]);
  const { items, state } = useCatalogSearch(kind, query);
  const [count, setCount] = useState(PAGE);
  const cards = kind === "supports";
  const more = (e: UIEvent<HTMLElement>) => {
    const { scrollTop, clientHeight, scrollHeight } = e.currentTarget;
    if (scrollTop + clientHeight * 2 > scrollHeight && count < shown.length) setCount(count + PAGE);
  };
  const shown = items
    .filter((item) => (!types.length || types.includes(item.card_type ?? -1)) && (!rarities.length || rarities.includes(item.rarity ?? 0)))
    // The newest of the rarest cards are borrowed most.
    .sort((a, b) => (cards ? (b.rarity ?? 0) - (a.rarity ?? 0) || b.id - a.id : a.id - b.id));
  return (
    <div
      className="cs-inset p-3 flex flex-col gap-2.5 w-full"
      onKeyDown={(e) => {
        if (e.key === "Escape") onClose();
      }}
    >
      <SearchField autoFocus label={placeholder} value={query} onChange={setQuery} />
      {cards && (
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
          <ChipGroup label="类型" options={TYPE_OPTIONS} value={types} onChange={setTypes} />
          <ChipGroup label="稀有度" options={RARITY_OPTIONS} value={rarities} onChange={setRarities} />
        </div>
      )}
      {shown.length === 0 ? (
        <p className="text-[12px] px-1 py-2" style={{ color: "var(--cs-ink-muted)" }}>
          {state === "ready" ? "没有符合的结果，换个名字或筛选试试。" : STATE_TEXT[state]}
        </p>
      ) : (
        <>
          <ul
            // A new search or filter starts at the top again.
            key={`${query}|${types}|${rarities}`}
            onScroll={more}
            className="grid gap-x-2 gap-y-3 max-h-[440px] overflow-y-auto p-1 pr-2"
            style={{ gridTemplateColumns: "repeat(auto-fill, minmax(88px, 1fr))" }}
          >
            {shown.slice(0, count).map((item) => {
              const at = taken.indexOf(item.id);
              return <Tile key={item.id} kind={kind} item={item} mark={at < 0 ? null : numbered ? at + 1 : 0} onPick={() => onPick(item.id)} />;
            })}
          </ul>
          <p className="text-[11.5px] px-1" style={{ color: "var(--cs-ink-soft)" }}>
            共 {shown.length} {cards ? "张" : "位"}{numbered && "，再点一次取消"}
          </p>
        </>
      )}
    </div>
  );
}

/** mark: null when it is not picked, its place in an ordered list, or 0 for the only one. */
function Tile({ kind, item, mark, onPick }: { kind: ArtKind; item: CatalogCard; mark: number | null; onPick: () => void }) {
  const picked = mark !== null;
  const title = titleOf(item);
  return (
    <li>
      <button
        type="button"
        aria-pressed={picked}
        aria-label={[RARITY_LABELS[item.rarity ?? 0], CARD_TYPES[item.card_type ?? -1]?.label, characterOf(item), title].filter(Boolean).join(" ")}
        title={title}
        onClick={onPick}
        className="group w-full cursor-pointer rounded-xl p-1 text-left transition-colors hover:bg-[var(--cs-inset-hover)]"
        style={{ backgroundColor: picked ? "var(--cs-primary-soft)" : undefined, boxShadow: picked ? "0 0 0 2px var(--cs-primary)" : undefined }}
      >
        <span className="relative block">
          <CatalogArt kind={kind} item={item} className="w-full transition-transform duration-150 group-hover:-translate-y-0.5" />
          {picked && (
            <span
              className="absolute bottom-1 right-1 flex h-6 w-6 items-center justify-center rounded-full text-[12px] font-extrabold text-white"
              style={{ backgroundColor: "var(--cs-primary)", boxShadow: "0 1px 4px rgba(0,0,0,0.45)" }}
            >
              {mark || <Check className="w-3.5 h-3.5" strokeWidth={3} />}
            </span>
          )}
        </span>
        <span className="mt-1.5 block truncate text-center text-[12px] font-bold" style={{ color: "var(--cs-ink)" }}>{characterOf(item)}</span>
        {item.character_name && (
          <span className="block truncate text-center text-[10.5px]" style={{ color: "var(--cs-ink-muted)" }}>{title}</span>
        )}
      </button>
    </li>
  );
}
