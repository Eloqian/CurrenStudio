import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { ListChecks } from "lucide-react";
import { CATALOG_MISSING } from "../../lib/labels";
import { SKILL_RANKS, skillRanks, withOrder, withoutOrder, withRank, type SkillRank } from "../../lib/skillRanks";
import { arrowOf, gapSide, useChipDrag, type ChipSpot } from "../../lib/useChipDrag";
import { useWholeCatalog } from "../../lib/useCatalog";
import type { AppConfig } from "../../types/studio";
import { DraggedChip } from "../ui/DragParts";
import { SkillChip, nameOf } from "./SkillChip";
import { SkillIcon } from "../icons/SkillIcon";
import { SkillTable } from "./SkillTable";

type SkillPrefs = AppConfig["skill_prefs"];

/** A longer list folds up to this many. */
const FOLD = 12;

/** One list of skills with the table to choose them from. Several ranks are shown as rows. Skills are dragged to another rank, or into an order. */
export function SkillList({ offer, prefs, onChange, empty }: {
  offer: readonly SkillRank[];
  prefs: SkillPrefs;
  onChange: (change: Partial<SkillPrefs>) => void;
  empty: string;
}) {
  const [open, setOpen] = useState(false);
  const [unfolded, setUnfolded] = useState<SkillRank[]>([]);
  const { items, missing } = useWholeCatalog("shop_skills");
  const ranks = skillRanks(prefs);
  const skillOf = new Map(items?.map((skill) => [skill.id, skill]));
  const placed = new Set(prefs.skill_order);

  const rows = SKILL_RANKS.filter(({ value }) => offer.includes(value)).map((rank) => {
    const ids = [...ranks].filter(([, own]) => own === rank.value).map(([id]) => id);
    const names = new Set(ids.map((id) => skillOf.get(id)?.name));
    // Without a place a ◎ is bought after the others when its ○ is wanted as well.
    const waits = (id: number) => {
      const name = skillOf.get(id)?.name;
      return !placed.has(id) && !!name?.endsWith("◎") && names.has(name.replace("◎", "○"));
    };
    const ordered = ids.some((id) => placed.has(id));
    const folded = ids.length > FOLD + 3 && !unfolded.includes(rank.value);
    return { ...rank, ids: [...ids.filter((id) => !waits(id)), ...ids.filter(waits)], ordered, folded };
  });
  const rowOf = (rank: SkillRank) => rows.find(({ value }) => value === rank);
  const movable = !offer.includes("ban");
  const any = rows.some(({ ids }) => ids.length > 0);

  /** Another rank takes the skill at this spot only if it has an order. */
  const drop = (id: number, { row, at }: ChipSpot<SkillRank>) => {
    const target = rowOf(row);
    if (!target) return;
    const stays = ranks.get(id) === row;
    if (stays && target.ids.indexOf(id) === at) return;
    let change = stays ? {} : withRank(prefs, [id], row);
    if (stays || target.ordered) {
      const ids = target.ids.filter((other) => other !== id);
      ids.splice(at, 0, id);
      change = { ...change, ...withOrder({ ...prefs, ...change }, ids) };
    }
    onChange(change);
    // The moved skill stays in sight.
    const now = [...skillRanks({ ...prefs, ...change })].filter(([, rank]) => rank === row);
    if (now.findIndex(([own]) => own === id) >= FOLD && !unfolded.includes(row)) setUnfolded([...unfolded, row]);
  };
  const { box, drag, handlers } = useChipDrag<SkillRank, number>(drop);

  const focus = useRef<number | null>(null);
  useEffect(() => {
    if (focus.current === null) return;
    box.current?.querySelector<HTMLElement>(`[data-move="${focus.current}"]`)?.focus();
    focus.current = null;
  });
  const onArrow = (event: KeyboardEvent, id: number, row: number) => {
    const arrow = arrowOf(event);
    if (!arrow) return;
    event.preventDefault();
    const target = rows[row + arrow.across];
    if (!target) return;
    const shown = target.folded ? FOLD : target.ids.length;
    const at = arrow.along ? target.ids.indexOf(id) + arrow.along : shown;
    if (at < 0 || (arrow.along && at >= shown)) return;
    focus.current = id;
    drop(id, { row: target.value, at });
  };

  const dragged = drag ? skillOf.get(drag.id) : undefined;
  return (
    <div ref={box} className="flex w-full flex-col gap-2.5">
      {!any && <p className="text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>{empty}</p>}
      {any && rows.map(({ value, label, ids, ordered, folded }, row) => {
        const shown = folded ? ids.slice(0, FOLD) : ids;
        const others = shown.filter((id) => id !== drag?.id);
        const over = drag?.over?.row === value ? drag.over : null;
        const own = drag !== null && ids.includes(drag.id);
        // The skill would go into this gap, or anywhere into this row.
        const gap = over && (own || ordered) && !(own && ids.indexOf(drag!.id) === over.at) ? over.at : null;
        const whole = over !== null && !own && !ordered;
        return (
          <div key={value} className="flex items-start gap-3">
            {offer.length > 1 && <span className="w-[34px] shrink-0 pt-1 text-[12.5px] font-bold">{label}</span>}
            <ul
              data-row={value}
              className="-m-1 flex min-h-[36px] flex-1 flex-wrap items-center gap-1.5 rounded-xl p-1"
              style={whole ? { backgroundColor: "var(--cs-primary-soft)", boxShadow: "inset 0 0 0 1.5px var(--cs-primary)" } : undefined}
            >
              {shown.map((id) => (
                <SkillChip
                  key={id}
                  id={id}
                  skill={skillOf.get(id)}
                  place={placed.has(id) && movable ? ids.indexOf(id) + 1 : null}
                  gap={gapSide(others, id, gap)}
                  held={drag?.id === id}
                  move={movable ? { ...handlers(id), onKeyDown: (event) => onArrow(event, id, row) } : undefined}
                  onRemove={() => onChange(withRank(prefs, [id], null))}
                />
              ))}
              {ids.length === 0 && (
                <li className="px-1 text-[12px]" style={{ color: "var(--cs-ink-soft)" }}>可以拖到这里</li>
              )}
              {folded && (
                <li>
                  <button type="button" onClick={() => setUnfolded([...unfolded, value])} className="cs-btn cs-btn-ghost py-1 px-2 text-[12px]">
                    还有 {ids.length - FOLD} 个
                  </button>
                </li>
              )}
              {ordered && movable && (
                <li>
                  <button
                    type="button"
                    title="不按先后买，改回尽量多买几个"
                    onClick={() => onChange(withoutOrder(prefs, ids))}
                    className="cs-btn cs-btn-ghost py-1 px-2 text-[12px]"
                  >
                    取消先后
                  </button>
                </li>
              )}
            </ul>
          </div>
        );
      })}
      {any && movable && (
        <p className="text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>
          {offer.length > 1 ? "拖动技能可以换档，在同一档里拖可以排先后。" : "拖动技能可以排先后。"}
          排了先后就从 1 开始买，没排就尽量多买几个
        </p>
      )}
      <button
        type="button"
        aria-expanded={open}
        disabled={missing}
        onClick={() => setOpen(!open)}
        className="cs-btn cs-btn-secondary self-start py-1.5 px-3 text-[12.5px]"
      >
        <ListChecks className="w-4 h-4" />
        {open ? "选好了，收起" : "选技能"}
      </button>
      {missing && (
        <p className="text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>
          {CATALOG_MISSING}
        </p>
      )}
      {open && items && <SkillTable offer={offer} skills={items} ranks={ranks} prefs={prefs} onChange={onChange} />}
      {drag && (
        <DraggedChip left={drag.left} top={drag.top}>
          {dragged && <SkillIcon color={dragged.color} effect={dragged.effect} icon={dragged.icon} size={20} />}
          {nameOf(drag.id, dragged)}
        </DraggedChip>
      )}
    </div>
  );
}
