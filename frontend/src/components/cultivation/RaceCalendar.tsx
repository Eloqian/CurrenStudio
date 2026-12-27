import { useMemo, useState } from "react";
import { CalendarDays, ClipboardPaste, Copy, Sun, Trash2, TrendingUp, X } from "lucide-react";
import { STYLE_LABELS } from "../../lib/labels";
import {
  RACE_SETS,
  RACE_YEARS,
  cellDate,
  isSummerCamp,
  offDay,
  racesByTurn,
  scheduleFromText,
  scheduleOf,
  scheduleToText,
  type RaceSet,
} from "../../lib/races";
import { turnLabel } from "../../lib/turnCalendar";
import { useWholeCatalog } from "../../lib/useCatalog";
import { useSetting } from "../../lib/useSetting";
import { useStudioStore } from "../../store/useStudioStore";
import type { CatalogRace, RunningStyle } from "../../types/studio";
import { Badge, Card, Notice, SearchField, SectionTitle, SelectField, type BadgeTone } from "../ui/Primitives";
import { SavedSchedulesBar } from "./SavedSchedulesBar";

const GRADED = ["GⅠ", "GⅡ", "GⅢ"];
const GRADE_TONES: Record<string, { tone: BadgeTone; name: string }> = {
  GⅠ: { tone: "coral", name: "primary" },
  GⅡ: { tone: "sky", name: "sky" },
  GⅢ: { tone: "mint", name: "mint" },
};
const gradeColors = (grade: string) => {
  const name = GRADE_TONES[grade]?.name ?? "gold";
  return {
    solid: `var(--cs-${name})`,
    soft: `var(--cs-${name}-soft)`,
    border: `var(--cs-${name}-border)`,
    text: `var(--cs-${name}-text)`,
  };
};

const SURFACES = [
  { value: "", label: "全部场地" },
  { value: "草地", label: "草地" },
  { value: "泥地", label: "泥地" },
];
const GRADES = [
  { value: "graded", label: "G1 到 G3" },
  { value: "GⅠ", label: "G1" },
  { value: "GⅡ", label: "G2" },
  { value: "GⅢ", label: "G3" },
  { value: "", label: "连 OP 一起" },
];
const DISTANCES = [
  { value: "", label: "全部距离" },
  ...["短距离", "英里", "中距离", "长距离"].map((value) => ({ value, label: value })),
];
const STYLE_OPTIONS = [
  { value: "", label: "和默认一样" },
  ...(Object.keys(STYLE_LABELS) as RunningStyle[]).map((value) => ({ value, label: STYLE_LABELS[value] })),
];

function DayCell({
  turn,
  picked,
  options,
  style,
  open,
  locked,
  onOpen,
}: {
  turn: number;
  picked: { name: string; race?: CatalogRace } | null;
  options: readonly CatalogRace[];
  style?: RunningStyle;
  open: boolean;
  locked: boolean;
  onOpen: () => void;
}) {
  const colors = picked && gradeColors(picked.race?.grade ?? "");
  const best = options.find((race) => race.grade === "GⅠ") ?? options[0];
  const off = picked?.race !== undefined && offDay(picked.race, turn);
  const summary = picked
    ? `已选${picked.name}${off ? "，这天不举办" : ""}`
    : options.length > 0
      ? `${options.length} 场可选`
      : "没有符合的比赛";
  return (
    <button
      type="button"
      disabled={locked || (!picked && options.length === 0)}
      aria-expanded={open}
      aria-label={`${turnLabel(turn + 1)}，${summary}`}
      onClick={onOpen}
      className="cs-day lg:[grid-column-start:var(--month)]"
      style={
        {
          "--month": (turn % 12) + 1,
          ...(colors && { backgroundColor: colors.soft, borderColor: colors.solid }),
          ...(!picked && isSummerCamp(turn) && { borderColor: "var(--cs-gold-border)" }),
        } as React.CSSProperties
      }
    >
      <span className="flex items-center justify-between gap-1 text-[11px] font-bold tabular-nums whitespace-nowrap">
        <span style={{ color: "var(--cs-ink-muted)" }}>{cellDate(turn)}</span>
        {picked?.race ? (
          <span className="cs-bib-num text-[10.5px]" style={{ color: colors?.text }}>
            {picked.race.grade}
          </span>
        ) : (
          best && (
            <span className="cs-bib-num text-[10.5px]" style={{ color: gradeColors(best.grade).text }}>
              {best.grade}
            </span>
          )
        )}
      </span>
      {picked ? (
        <span className="block min-w-0">
          <span className="line-clamp-2 text-[12px] leading-[1.25] font-extrabold" style={{ color: colors?.text }}>
            {picked.name}
          </span>
          <span
            className="flex flex-wrap justify-between gap-x-1.5 text-[10.5px] tabular-nums"
            style={{ color: "var(--cs-ink-muted)" }}
          >
            {off ? (
              <strong style={{ color: "var(--cs-gold-text)" }}>这天不举办</strong>
            ) : (
              <>
                {picked.race ? `${picked.race.distance} 米` : "　"}
                {style && <strong>{STYLE_LABELS[style]}</strong>}
              </>
            )}
          </span>
        </span>
      ) : (
        <span className="block truncate text-[11px]" style={{ color: "var(--cs-ink-soft)" }}>
          {options.length === 1 ? best.name : options.length > 1 ? `${options.length} 场可选` : "—"}
        </span>
      )}
    </button>
  );
}

/** Races of one date, opened under the year it belongs to. */
function DayPanel({
  turn,
  options,
  pickedId,
  onPick,
  onClose,
}: {
  turn: number;
  options: readonly CatalogRace[];
  pickedId: number | undefined;
  onPick: (id: number | null) => void;
  onClose: () => void;
}) {
  const [races, setRaces] = useSetting("races");
  // The chosen race stays in view whatever the filters say.
  const listed = [...options].sort((a, b) => Number(b.id === pickedId) - Number(a.id === pickedId));
  const setStyle = (style: string) => {
    const { [String(pickedId)]: _, ...others } = races.per_race_style_overrides;
    setRaces({
      per_race_style_overrides: style ? { ...others, [String(pickedId)]: style as RunningStyle } : others,
    });
  };
  return (
    <div className="cs-inset cs-fade-in mt-3 p-3 flex flex-col gap-2.5">
      <div className="flex flex-wrap items-center gap-2 text-[12.5px]">
        <strong style={{ color: "var(--cs-ink)" }}>{turnLabel(turn + 1)}</strong>
        {isSummerCamp(turn) && (
          <Badge tone="gold">
            <Sun className="w-3 h-3" />
            夏季合宿，训练收益更高
          </Badge>
        )}
        <span className="ml-auto flex items-center gap-2" style={{ color: "var(--cs-ink-muted)" }}>
          {pickedId !== undefined && (
            <>
              这个比赛的跑法（每年都一样）
              <SelectField
                label="这个比赛的跑法"
                value={races.per_race_style_overrides[String(pickedId)] ?? ""}
                options={STYLE_OPTIONS}
                onChange={setStyle}
              />
              <button type="button" onClick={() => onPick(null)} className="cs-btn cs-btn-ghost py-1">
                <Trash2 className="w-3.5 h-3.5" />
                不跑了
              </button>
            </>
          )}
          <button type="button" onClick={onClose} className="cs-btn cs-btn-ghost p-1.5" aria-label="收起">
            <X className="w-3.5 h-3.5" />
          </button>
        </span>
      </div>
      <div className="grid gap-2 grid-cols-[repeat(auto-fill,minmax(270px,1fr))]">
        {listed.length === 0 && (
          <p className="text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>
            没有符合筛选的比赛
          </p>
        )}
        {listed.map((race) => {
          const on = race.id === pickedId;
          const colors = gradeColors(race.grade);
          return (
            <button
              key={race.id}
              type="button"
              aria-pressed={on}
              onClick={() => onPick(on ? null : race.id)}
              className="flex items-center gap-2.5 rounded-xl px-3 py-2 text-left cursor-pointer"
              style={{
                backgroundColor: on ? colors.soft : "var(--cs-surface)",
                border: `1.5px solid ${on ? colors.solid : "var(--cs-border)"}`,
              }}
            >
              <span
                className="cs-bib-num rounded-md px-1.5 py-1 text-[11px]"
                style={{ backgroundColor: colors.soft, border: `1px solid ${colors.border}`, color: colors.text }}
              >
                {race.grade}
              </span>
              <span className="min-w-0 flex-1">
                <span className="block truncate text-[13px] font-bold" style={{ color: "var(--cs-ink)" }}>
                  {race.name}
                </span>
                <span className="block text-[11.5px]" style={{ color: "var(--cs-ink-muted)" }}>
                  {[race.track, `${race.surface} ${race.distance} 米`].filter(Boolean).join(" · ")}
                </span>
                {!!race.required_fans && (
                  <span className="block text-[11.5px]" style={{ color: "var(--cs-ink-soft)" }}>
                    要有 {race.required_fans.toLocaleString("zh-CN")} 粉丝
                  </span>
                )}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}

/** Three years of half months. Keys of the saved schedule count turns from 0. */
export function RaceCalendar() {
  const [settings, setSettings] = useSetting("races");
  const schedule = settings.target_races_by_turn;
  const { items: races, missing } = useWholeCatalog("courses");
  const requestConfirm = useStudioStore((s) => s.requestConfirm);
  const showToast = useStudioStore((s) => s.showToast);
  const [surface, setSurface] = useState("");
  const [grade, setGrade] = useState("graded");
  const [distance, setDistance] = useState("");
  const [query, setQuery] = useState("");
  const [openTurn, setOpenTurn] = useState<number | null>(null);
  const [pasting, setPasting] = useState(false);

  const nameOf = useMemo(() => new Map(races?.map((race) => [race.id, race])), [races]);
  const options = useMemo(
    () =>
      racesByTurn(
        (races ?? []).filter(
          (race) =>
            (!surface || race.surface === surface) &&
            (!grade || (grade === "graded" ? GRADED.includes(race.grade) : race.grade === grade)) &&
            (!distance || race.distance_type === distance) &&
            race.name.includes(query.trim()),
        ),
      ),
    [races, surface, grade, distance, query],
  );

  const count = Object.keys(schedule).length;
  const offDays = Object.entries(schedule).filter(([turn, id]) => {
    const race = nameOf.get(id);
    return race !== undefined && offDay(race, Number(turn));
  }).length;
  const save = (next: Record<string, number>) => setSettings({ target_races_by_turn: next });
  const pick = (turn: number, id: number | null) => {
    const { [turn]: old, ...others } = schedule;
    const next = id === null ? others : { ...others, [turn]: id };
    const styles = { ...settings.per_race_style_overrides };
    // A style nobody sees any more would still apply when the race is a goal.
    if (old !== undefined && !Object.values(next).includes(old)) delete styles[String(old)];
    setSettings({ target_races_by_turn: next, per_race_style_overrides: styles });
  };
  const open = (turn: number) => {
    if (openTurn === turn) {
      setOpenTurn(null);
      return;
    }
    const only = options.get(turn);
    if (only?.length === 1 && schedule[turn] === undefined) pick(turn, only[0].id);
    setOpenTurn(turn);
  };
  const replace = (next: Record<string, number>, label: string) => {
    setOpenTurn(null);
    if (count === 0) {
      save(next);
      return;
    }
    requestConfirm({
      title: "换掉现在的赛程？",
      description: `现在选了 ${count} 场，会换成${label}的 ${Object.keys(next).length} 场。`,
      confirmLabel: "换掉",
      onConfirm: () => save(next),
    });
  };
  const ownRaces = settings.enable_optional_g1 || settings.enable_fan_farming;
  const clear = () =>
    requestConfirm({
      title: "清空赛程？",
      description: `选好的 ${count} 场会全部去掉，不能撤销。想留着就先点“复制赛程”。${ownRaces ? "清空后会按“怎么跑”里的设置自动选比赛。" : ""}`,
      confirmLabel: "清空",
      onConfirm: () => {
        setOpenTurn(null);
        setSettings({ target_races_by_turn: {}, per_race_style_overrides: {} });
      },
    });
  // Without a schedule the other settings would enter races of their own.
  const storyOnly = () =>
    requestConfirm({
      title: "只跑养成目标里的比赛？",
      description: count > 0
        ? `现在选的 ${count} 场会清掉。想留着的话，先点“复制赛程”。`
        : "会关掉自动选比赛，只参加养成目标要求的比赛。",
      confirmLabel: "只跑目标赛",
      onConfirm: () => {
        setOpenTurn(null);
        setSettings({
          target_races_by_turn: {},
          per_race_style_overrides: {},
          enable_optional_g1: false,
          enable_fan_farming: false,
          follow_reservations: false,
        });
      },
    });
  const applySet = (set: RaceSet) => replace(scheduleOf(set, races ?? []), `“${set.label}”`);
  const paste = (text: string) => {
    const { schedule: next, dropped } = scheduleFromText(text, races ?? []);
    if (Object.keys(next).length === 0) {
      showToast("warn", "没认出赛程，请粘贴“复制赛程”得到的整段文字。");
      return;
    }
    if (dropped > 0) showToast("warn", `有 ${dropped} 场对不上日期，已经去掉。`);
    setPasting(false);
    replace(next, "粘贴");
  };
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(scheduleToText(schedule));
      showToast("ok", "赛程已复制，可以发给别人。");
    } catch {
      showToast("error", "复制没成功，请再试一次。");
    }
  };

  return (
    <>
      <Card hero className="p-5 flex flex-col gap-4">
        <SectionTitle
          icon={CalendarDays}
          title="三年赛程"
          subtitle={
            count > 0
              ? "跑你选的比赛，养成目标要求的会自动参加。出道战没赢，或目标要的粉丝、名次快来不及时，会在空闲的日期加赛"
              : "点日期选比赛。一场都不选，就按下面的设置自动决定，养成目标要求的比赛、粉丝和名次总会安排"
          }
          action={
            <>
              <button type="button" disabled={count === 0} onClick={() => void copy()} className="cs-btn cs-btn-secondary py-1.5">
                <Copy className="w-3.5 h-3.5" />
                复制赛程
              </button>
              <button
                type="button"
                disabled={!races}
                aria-expanded={pasting}
                onClick={() => setPasting(!pasting)}
                className="cs-btn cs-btn-secondary py-1.5"
              >
                <ClipboardPaste className="w-3.5 h-3.5" />
                粘贴赛程
              </button>
              <button
                type="button"
                disabled={count === 0}
                onClick={clear}
                className="cs-btn cs-btn-ghost py-1.5"
              >
                <Trash2 className="w-3.5 h-3.5" />
                清空
              </button>
            </>
          }
        />
        {missing && <Notice>缺少比赛数据，现在不能改赛程。已经选好的仍然有效。</Notice>}
        {offDays > 0 && <Notice>有 {offDays} 场不在选的那天举办，在下面标出来了。养成照常开始，只是不参加这些比赛。</Notice>}
        {pasting && (
          <input
            autoFocus
            aria-label="粘贴赛程文字"
            placeholder="在这里粘贴别人发来的赛程"
            className="cs-input w-full"
            onPaste={(e) => {
              e.preventDefault();
              paste(e.clipboardData.getData("text"));
            }}
          />
        )}
        <div className="flex flex-wrap items-center gap-2 text-[12.5px]" style={{ color: "var(--cs-ink-muted)" }}>
          一键填入 G1：
          {RACE_SETS.map((set) => (
            <button
              key={set.label}
              type="button"
              disabled={!races}
              onClick={() => applySet(set)}
              className="cs-btn cs-btn-secondary rounded-full py-1 px-3 text-[12px]"
            >
              {set.label}
            </button>
          ))}
          <button
            type="button"
            disabled={count === 0 && !ownRaces}
            onClick={storyOnly}
            className="cs-btn cs-btn-secondary rounded-full py-1 px-3 text-[12px]"
          >
            <TrendingUp className="w-3.5 h-3.5" style={{ color: "var(--cs-primary)" }} />
            评分优先：只跑目标赛
          </button>
          <span className="text-[12px]" style={{ color: "var(--cs-ink-soft)" }}>
            比赛越多，G1 因子机会越多，总评越低
          </span>
        </div>
        <SavedSchedulesBar current={schedule} disabled={!races} onApply={replace} />
        <div className="flex flex-wrap items-center gap-2 pt-3.5 border-t cs-divider">
          <SelectField label="场地" value={surface} options={SURFACES} onChange={setSurface} />
          <SelectField label="等级" value={grade} options={GRADES} onChange={setGrade} />
          <SelectField label="距离" value={distance} options={DISTANCES} onChange={setDistance} />
          <SearchField label="找比赛" value={query} onChange={setQuery} className="flex-1 min-w-[150px]" />
        </div>
      </Card>

      {!races && !missing && (
        <p className="py-6 text-center text-[13px]" style={{ color: "var(--cs-ink-muted)" }}>
          正在读取比赛…
        </p>
      )}
      {(races || missing) && RACE_YEARS.map(({ label, first, last }) => {
        const turns = Array.from({ length: last - first + 1 }, (_, i) => first + i);
        const chosen = turns.filter((turn) => schedule[turn] !== undefined).length;
        const openHere = openTurn !== null && openTurn >= first && openTurn <= last ? openTurn : null;
        return (
          <Card key={label} className="p-4">
            <div className="flex items-center gap-2 mb-3">
              <h4 className="text-[14px] font-extrabold" style={{ color: "var(--cs-ink)" }}>
                {label}
              </h4>
              {chosen > 0 && <Badge tone="coral">{chosen} 场</Badge>}
              {last > 24 && (
                <span
                  className="ml-auto inline-flex items-center gap-1 text-[11.5px]"
                  style={{ color: "var(--cs-ink-soft)" }}
                >
                  <Sun className="w-3.5 h-3.5" style={{ color: "var(--cs-gold)" }} />
                  金边是夏季合宿
                </span>
              )}
            </div>
            <div className="grid grid-cols-4 sm:grid-cols-6 lg:grid-cols-12 gap-1.5" role="group" aria-label={`${label}赛程`}>
              {turns.map((turn) => {
                const id = schedule[turn];
                const race = id === undefined ? undefined : nameOf.get(id);
                return (
                  <DayCell
                    key={turn}
                    turn={turn}
                    picked={id === undefined ? null : { name: race?.name ?? `编号 ${id}`, race }}
                    options={options.get(turn) ?? []}
                    style={settings.per_race_style_overrides[String(id)]}
                    open={openTurn === turn}
                    locked={missing}
                    onOpen={() => open(turn)}
                  />
                );
              })}
            </div>
            {openHere !== null && (
              <DayPanel
                turn={openHere}
                options={options.get(openHere) ?? []}
                pickedId={schedule[openHere]}
                onPick={(id) => pick(openHere, id)}
                onClose={() => setOpenTurn(null)}
              />
            )}
          </Card>
        );
      })}
    </>
  );
}
