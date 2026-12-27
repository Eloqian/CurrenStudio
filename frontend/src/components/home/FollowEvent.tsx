import { MessageCircleQuestion } from "lucide-react";
import { effectsOf, type Effect } from "../../lib/eventEffects";
import { useCatalogItems } from "../../lib/useCatalog";
import { useSkillByName } from "../../lib/useSkillByName";
import type { CatalogEvent, EventResult, FollowStatus } from "../../types/studio";
import { SkillIcon } from "../icons/SkillIcon";

const TONES: Record<Effect["tone"], { color: string; backgroundColor: string }> = {
  good: { color: "var(--cs-mint-text)", backgroundColor: "var(--cs-mint-soft)" },
  bad: { color: "var(--cs-danger-text)", backgroundColor: "var(--cs-danger-soft)" },
  plain: { color: "var(--cs-ink-soft)", backgroundColor: "var(--cs-inset-hover)" },
};

function Effects({ result, none }: { result: EventResult; none: string }) {
  const skillOf = useSkillByName();
  const effects = effectsOf(result);
  if (effects.length === 0) return <span style={{ color: "var(--cs-ink-muted)" }}>{none}</span>;
  return effects.map(({ text, tone, color, skills }) => (
    <span
      key={text}
      className="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 font-bold tabular-nums"
      style={color ? { color: `color-mix(in srgb, ${color} 72%, var(--cs-ink))`, backgroundColor: `color-mix(in srgb, ${color} 14%, transparent)` } : TONES[tone]}
    >
      {skills?.map((name) => {
        const skill = skillOf(name);
        return skill && <SkillIcon key={name} color={skill.color} effect={skill.effect} icon={skill.icon} size={18} />;
      })}
      {text}
    </span>
  ));
}

/** The effects of the events of 都留岐凉花 grow with her card. */
const ofRyoka = (id: number | null) => Math.floor((id ?? 0) / 1000) === 809044;

const ownerOf = (event: CatalogEvent) => (event.owner === "scenario" ? "剧本事件" : event.owner_name);

/** The event on screen with what each answer brings. The player chooses. */
export function FollowEvent({ event, traineeUnknown }: {
  event: NonNullable<FollowStatus["event"]>;
  /** Every trainee has her own effects for this event, and it is not known yet who is trained. */
  traineeUnknown: boolean;
}) {
  const known = useCatalogItems("events", event.id === null ? [] : [event.id])(event.id ?? 0);
  return (
    <section className="flex flex-col gap-2.5" aria-label={`事件：${event.name}`}>
      <div className="flex items-center gap-2.5">
        <MessageCircleQuestion className="h-6 w-6 shrink-0" style={{ color: "var(--cs-primary)" }} aria-hidden="true" />
        <h4 className="min-w-0 text-[19px] font-extrabold leading-tight" style={{ color: "var(--cs-ink)" }}>
          {event.name}
          {known && (
            <span className="ml-2 text-[12px] font-medium" style={{ color: "var(--cs-ink-muted)" }}>
              {ownerOf(known)}
            </span>
          )}
        </h4>
      </div>
      <ol className="flex flex-col gap-2">
        {event.options.map(({ label, answer }, i) => {
          const choice = answer === null ? undefined : known?.choices[answer];
          return (
            <li
              key={i}
              className="grid grid-cols-[1.5rem_minmax(0,1fr)] gap-x-2.5 gap-y-1.5 rounded-xl px-3 py-2.5"
              style={{ backgroundColor: "var(--cs-surface)", border: "1px solid var(--cs-border)", boxShadow: "var(--cs-shadow)" }}
            >
              <span
                className="flex h-6 w-6 items-center justify-center rounded-full text-[12.5px] font-extrabold"
                style={{ backgroundColor: "var(--cs-primary-soft)", color: "var(--cs-primary-text)" }}
              >
                {i + 1}
              </span>
              <b className="self-center text-[14.5px] leading-snug" style={{ color: label ? "var(--cs-ink)" : "var(--cs-ink-muted)" }}>
                {label || "这一行的字没看清"}
              </b>
              {choice && (
                <span className="col-start-2 flex flex-wrap items-center gap-1.5 text-[12px]">
                  <Effects result={choice} none="没有记录效果" />
                </span>
              )}
              {choice?.failure && (
                <span className="col-start-2 flex flex-wrap items-center gap-1.5 text-[12px]">
                  <span className="font-bold" style={{ color: "var(--cs-ink-muted)" }}>
                    失败时
                  </span>
                  <Effects result={choice.failure} none="没有效果" />
                </span>
              )}
            </li>
          );
        })}
      </ol>
      {ofRyoka(event.id) && (
        <p className="text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>
          数值按满破的协助卡算，没满破会少几点。
        </p>
      )}
      {event.id === null && (
        <p className="text-[12px]" style={{ color: "var(--cs-ink-muted)" }}>
          {traineeUnknown ? "这个事件每个角色的效果不一样，认出角色后就会列出来。" : "资料里还没有这个事件的效果。"}
        </p>
      )}
    </section>
  );
}
