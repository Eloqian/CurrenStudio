import { useState } from "react";
import { ChevronDown, Plus, X } from "lucide-react";
import { answerEffect } from "../../lib/eventEffects";
import { CATALOG_MISSING } from "../../lib/labels";
import { useCatalogItems, useCatalogSearch } from "../../lib/useCatalog";
import { useStudioStore } from "../../store/useStudioStore";
import type { AppConfig, CatalogEvent } from "../../types/studio";
import { SearchField } from "../ui/Primitives";

type Answers = AppConfig["events"]["overrides"];
const SHOWN = 200;
const muted = { color: "var(--cs-ink-muted)" };
const ownerOf = (event: CatalogEvent) => (event.owner === "scenario" ? "剧本" : event.owner_name);

/** The answers of an event in the order of the game. The chosen one is marked. */
function Choices({ event, picked, onPick }: { event: CatalogEvent; picked?: number; onPick: (index: number) => void }) {
  return (
    <ol className="flex flex-col gap-1.5" aria-label={`${event.name}选哪项`}>
      {event.choices.map((choice, i) => (
        <li key={i}>
          <button
            type="button"
            aria-pressed={picked === i}
            onClick={() => onPick(i)}
            className="w-full rounded-lg px-3 py-2 text-left text-[12.5px] cursor-pointer hover:bg-[var(--cs-inset-hover)]"
            style={{ border: `1px solid ${picked === i ? "var(--cs-primary)" : "var(--cs-border-strong)"}` }}
          >
            <span className="block font-semibold">{i + 1}. {choice.option}</span>
            <span className="block text-[11.5px]" style={muted}>{answerEffect(choice)}</span>
          </button>
        </li>
      ))}
    </ol>
  );
}

/** Events that always get the same answer: the list, and a search to add one. */
export function EventAnswers({ answers, onChange }: { answers: Answers; onChange: (next: Answers) => void }) {
  const [adding, setAdding] = useState(false);
  const [open, setOpen] = useState<number | null>(null);
  const ready = useStudioStore((s) => s.snapshot.sidecars_ready.game_catalog || s.demoCatalog !== null);
  const ids = Object.keys(answers).map(Number);
  const eventOf = useCatalogItems("events", ids);
  const known = ids.map(eventOf).filter((event) => event !== undefined);
  const unknown = ids.filter((id) => !eventOf(id));
  const without = (gone: readonly number[]) => Object.fromEntries(Object.entries(answers).filter(([id]) => !gone.includes(Number(id))));

  return (
    <div className="cs-row flex-col items-stretch gap-2.5">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <span className="min-w-0 flex-1">
          <span className="block text-[13px] font-semibold">单独指定某个事件选哪项</span>
          <span className="block text-[11.5px]" style={muted}>先照这里的选，不看上面的设置</span>
        </span>
        <button type="button" aria-expanded={adding} disabled={!ready} onClick={() => setAdding(!adding)} className="cs-btn cs-btn-secondary">
          {adding ? <X className="w-3.5 h-3.5" /> : <Plus className="w-3.5 h-3.5" />}
          {adding ? "收起" : "加一个事件"}
        </button>
      </div>
      {!ready && <p className="text-[12px]" style={muted}>{CATALOG_MISSING}</p>}
      {adding && <EventSearch answers={answers} onChange={onChange} />}
      {known.length > 0 && (
        <ul className="flex flex-col gap-1.5">
          {known.map((event) => {
            const picked = answers[event.id]!;
            return (
              <li key={event.id} className="cs-inset flex flex-col gap-2 p-2 pl-3">
                <div className="flex items-center gap-2 text-[12.5px]">
                  <button
                    type="button"
                    aria-expanded={open === event.id}
                    onClick={() => setOpen(open === event.id ? null : event.id)}
                    className="min-w-0 flex-1 flex items-center gap-2 text-left cursor-pointer"
                  >
                    <ChevronDown className="w-3.5 h-3.5 shrink-0" style={{ transform: open === event.id ? "rotate(180deg)" : undefined }} />
                    <span className="min-w-0">
                      <span className="block truncate font-semibold">
                        {event.name} <span className="font-normal" style={muted}>{ownerOf(event)}</span>
                      </span>
                      <span className="block truncate text-[11.5px]" style={muted}>
                        {event.choices[picked] ? `选第 ${picked + 1} 项：${event.choices[picked].option}` : `没有第 ${picked + 1} 项，请重新选`}
                      </span>
                    </span>
                  </button>
                  <button type="button" onClick={() => onChange(without([event.id]))} className="cs-btn cs-btn-ghost p-1" aria-label={`不再指定${event.name}`}>
                    <X className="w-3.5 h-3.5" />
                  </button>
                </div>
                {open === event.id && <Choices event={event} picked={picked} onPick={(i) => onChange({ ...answers, [event.id]: i })} />}
              </li>
            );
          })}
        </ul>
      )}
      {ready && unknown.length > 0 && (
        <p className="flex flex-wrap items-center gap-2 text-[12px]" style={muted}>
          还有 {unknown.length} 个以前存的事件在数据里找不到，不起作用
          <button type="button" onClick={() => onChange(without(unknown))} className="cs-btn cs-btn-secondary py-1 px-2.5 text-[12px]">
            去掉
          </button>
        </p>
      )}
    </div>
  );
}

function EventSearch({ answers, onChange }: { answers: Answers; onChange: (next: Answers) => void }) {
  const [query, setQuery] = useState("");
  const { items, state } = useCatalogSearch("events", query);
  return (
    <div className="cs-inset flex flex-col gap-2 p-3">
      <SearchField autoFocus label="事件名、角色名或协助卡名" value={query} onChange={setQuery} />
      <p className="text-[11.5px]" style={muted}>
        {state === "loading" ? "正在查找……"
          : state === "failed" ? "查找出错了，改一下名字再试。"
          : items.length === 0 ? "没有符合的事件。"
          : `${items.length >= SHOWN ? `只显示前 ${SHOWN} 个，请写得更具体。` : ""}点一项就会记下来。选项文字可能和游戏里略有不同，按从上到下的顺序对应`}
      </p>
      {items.length > 0 && (
        <ul className="flex max-h-[420px] flex-col gap-4 overflow-y-auto pr-1">
          {items.map((event) => (
            <li key={event.id} className="flex flex-col gap-1.5">
              <span className="text-[12.5px] font-bold">
                {event.name} <span className="font-normal" style={muted}>{ownerOf(event)}</span>
              </span>
              <Choices event={event} picked={answers[event.id]} onPick={(i) => onChange({ ...answers, [event.id]: i })} />
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
