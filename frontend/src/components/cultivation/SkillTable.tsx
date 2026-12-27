import { useMemo, useState } from "react";
import { ClipboardPaste, Copy } from "lucide-react";
import { APTITUDE_LABELS, STYLE_LABELS } from "../../lib/labels";
import {
  SKILL_COLORS,
  SKILL_EFFECTS,
  colorName,
  SKILL_RANKS,
  ranksFromText,
  ranksToText,
  withOrder,
  withRank,
  type SkillRank,
} from "../../lib/skillRanks";
import type { AppConfig, CatalogShopSkill, SkillColor } from "../../types/studio";
import { ChipGroup } from "../ui/ChipGroup";
import { SearchField } from "../ui/Primitives";
import { SkillIcon } from "../icons/SkillIcon";

type SkillPrefs = AppConfig["skill_prefs"];
type Limit = CatalogShopSkill["styles"][number] | CatalogShopSkill["distances"][number] | "general";
type Brush = SkillRank | "clear";

const COLORS = (Object.keys(SKILL_COLORS) as SkillColor[]).map((value) => ({ value, label: colorName(value) }));
const LIMITS: readonly { value: Limit; label: string }[] = [
  { value: "general", label: "通用" },
  ...(["end", "late", "pace", "front"] as const).map((value) => ({ value, label: STYLE_LABELS[value] })),
  ...(["sprint", "mile", "medium", "long"] as const).map((value) => ({ value, label: APTITUDE_LABELS[value] })),
];
const CLEAR = { value: "clear", label: "拿掉", about: "从单子里拿掉" } as const;
const RANK_LOOK: Record<SkillRank, [string, string]> = {
  must: ["var(--cs-gold-soft)", "var(--cs-gold-text)"],
  high: ["var(--cs-primary-soft)", "var(--cs-primary-text)"],
  mid: ["var(--cs-primary-soft)", "var(--cs-primary-text)"],
  low: ["var(--cs-primary-soft)", "var(--cs-primary-text)"],
  end: ["var(--cs-inset-hover)", "var(--cs-ink-soft)"],
  ban: ["var(--cs-danger-soft)", "var(--cs-danger-text)"],
};

const limitsOf = (skill: CatalogShopSkill): Limit[] => [...skill.styles, ...skill.distances];
const labelOf = (limit: Limit) => LIMITS.find((l) => l.value === limit)?.label ?? STYLE_LABELS.runaway;

/** Every skill that can be bought. Pick one of the offered ranks, then click the skills that get it. */
export function SkillTable({
  offer,
  skills,
  ranks,
  prefs,
  onChange,
}: {
  offer: readonly SkillRank[];
  skills: readonly CatalogShopSkill[];
  ranks: ReadonlyMap<number, SkillRank>;
  prefs: SkillPrefs;
  onChange: (change: Partial<SkillPrefs>) => void;
}) {
  const [colors, setColors] = useState<SkillColor[]>(["gold_blue"]);
  const [limits, setLimits] = useState<Limit[]>([]);
  const [query, setQuery] = useState("");
  const [brush, setBrush] = useState<Brush>(offer.includes("mid") ? "mid" : offer[0]!);
  const [note, setNote] = useState("");
  const [pasting, setPasting] = useState(false);
  const text = query.trim();

  const shown = useMemo(
    () =>
      skills.filter((skill) => {
        if (text) return skill.name.includes(text) || SKILL_EFFECTS[skill.effect].includes(text);
        const own = limitsOf(skill);
        return (
          (!colors.length || colors.includes(skill.color)) &&
          (!limits.length || (own.length ? own.some((l) => limits.includes(l)) : limits.includes("general")))
        );
      }),
    [skills, colors, limits, text],
  );
  const target = brush === "clear" ? null : brush;
  const single = offer.length === 1;
  const brushes: { value: Brush; label: string; about: string }[] = [...SKILL_RANKS.filter(({ value }) => offer.includes(value)), CLEAR];
  const brushLabel = brushes.find((b) => b.value === brush)?.label;

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(ranksToText(prefs, skills));
      setNote("已复制，可以发给别人粘贴");
    } catch {
      setNote("没能复制，请再试一次");
    }
  };
  const paste = (pasted: string) => {
    const { found, unknown } = ranksFromText(pasted, skills);
    const count = found.reduce((sum, { ids }) => sum + ids.length, 0);
    if (!count) {
      setNote("没认出技能，每行要写成“高：深呼吸，直线恢复”");
      return;
    }
    let next = prefs;
    for (const { rank, ids, placed } of found) {
      next = { ...next, ...withRank(next, ids, rank) };
      const order = next.skill_order;
      if (placed.length) next = { ...next, ...withOrder(next, ids.filter((id) => placed.includes(id) || order?.includes(id))) };
    }
    onChange(next);
    setPasting(false);
    setNote(`已设置 ${count} 个${unknown.length ? `，没找到：${unknown.join("，")}` : ""}`);
  };

  return (
    <div className="cs-inset flex w-full flex-col gap-3 p-3">
      <div className="flex flex-wrap items-center gap-x-5 gap-y-2">
        <ChipGroup label="颜色" options={COLORS} value={colors} onChange={setColors} disabled={!!text} />
        <ChipGroup label="跑法和距离" options={LIMITS} value={limits} onChange={setLimits} disabled={!!text} />
      </div>

      <div className="flex flex-wrap items-center gap-2 text-[12.5px]">
        <span className="font-semibold">{single ? "点一下加进来，再点一下拿掉" : "先选一档，再点技能"}</span>
        {!single && <span role="group" aria-label="点技能设成什么" className="flex flex-wrap gap-1.5">
          {brushes.map(({ value, label, about }) => {
            const on = value === brush;
            const [back, ink] = value === "clear" ? ["var(--cs-inset-hover)", "var(--cs-ink)"] : RANK_LOOK[value];
            return (
              <button
                key={value}
                type="button"
                aria-pressed={on}
                title={about}
                onClick={() => setBrush(value)}
                className="rounded-lg px-2.5 py-1 text-[12px] font-bold cursor-pointer"
                style={{ backgroundColor: back, color: ink, border: `2px solid ${on ? ink : "transparent"}` }}
              >
                {label}
              </button>
            );
          })}
        </span>}
        <button
          type="button"
          disabled={!shown.length}
          onClick={() => onChange(withRank(prefs, shown.map((skill) => skill.id), target))}
          className="cs-btn cs-btn-secondary py-1 px-2.5 text-[12px]"
        >
          这 {shown.length} 个都{brush === "clear" ? "拿掉" : single ? "加进来" : `设成${brushLabel}`}
        </button>
        <SearchField label="按名字或效果找" value={query} onChange={setQuery} className="ml-auto w-[180px]" />
      </div>

      {shown.length === 0 ? (
        <p className="py-4 text-center text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>
          没有符合的技能
        </p>
      ) : (
        <ul className="grid max-h-[420px] gap-1.5 overflow-y-auto pr-1 [grid-template-columns:repeat(auto-fill,minmax(230px,1fr))]">
          {shown.map((skill) => {
            const rank = ranks.get(skill.id);
            const [back, ink] = rank ? RANK_LOOK[rank] : ["transparent", "var(--cs-ink-muted)"];
            const limited = limitsOf(skill).map(labelOf).join("、");
            const about = [SKILL_EFFECTS[skill.effect], limited].filter(Boolean).join(" · ");
            return (
              <li key={skill.id}>
                <button
                  type="button"
                  aria-pressed={rank !== undefined}
                  onClick={() => onChange(withRank(prefs, [skill.id], rank === target ? null : target))}
                  className="flex h-full min-h-[44px] w-full items-center gap-2 rounded-lg px-2 py-1 text-left cursor-pointer hover:bg-[var(--cs-inset-hover)]"
                  style={{ border: "1px solid var(--cs-border)", backgroundColor: "var(--cs-surface)" }}
                >
                  <SkillIcon color={skill.color} effect={skill.effect} icon={skill.icon} size={28} />
                  <span className="min-w-0 flex-1">
                    <span
                      className="block truncate text-[12.5px] font-semibold"
                      style={{ textDecoration: rank === "ban" ? "line-through" : undefined }}
                    >
                      {skill.name}
                    </span>
                    <span className="block truncate text-[11px]" style={{ color: "var(--cs-ink-muted)" }} title={about}>
                      {about}
                    </span>
                  </span>
                  {rank && (
                    <span
                      className="shrink-0 rounded-md px-1.5 py-0.5 text-[11px] font-bold"
                      style={{ backgroundColor: back, color: ink }}
                    >
                      {SKILL_RANKS.find((r) => r.value === rank)?.label}
                    </span>
                  )}
                </button>
              </li>
            );
          })}
        </ul>
      )}

      {!single && <div className="flex flex-wrap items-center gap-2 text-[12px]">
        <button type="button" onClick={copy} disabled={!ranks.size} className="cs-btn cs-btn-ghost py-1 px-2">
          <Copy className="w-3.5 h-3.5" />
          复制我的设置
        </button>
        <button
          type="button"
          aria-expanded={pasting}
          onClick={() => setPasting(!pasting)}
          className="cs-btn cs-btn-ghost py-1 px-2"
        >
          <ClipboardPaste className="w-3.5 h-3.5" />
          粘贴别人的设置
        </button>
        <span role="status" style={{ color: "var(--cs-ink-muted)" }}>
          {note}
        </span>
      </div>}
      {pasting && (
        <textarea
          autoFocus
          rows={3}
          aria-label="粘贴别人的设置"
          placeholder={"高：深呼吸，直线恢复\n不买：钢铁意志"}
          onPaste={(e) => {
            e.preventDefault();
            paste(e.clipboardData.getData("text"));
          }}
          className="cs-input w-full"
        />
      )}
    </div>
  );
}
