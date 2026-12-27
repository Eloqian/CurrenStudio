import { useSetting } from "../../lib/useSetting";
import type { UafModel } from "../../types/studio";
import { ChoicePills, SelectField } from "../ui/Primitives";

const DEPTHS: readonly { value: UafModel; label: string; about: string }[] = [
  { value: "shared_r83_search_fast", label: "快速", about: "推演次数少，一般一眨眼就好。连续刷推荐用它" },
  { value: "shared_r83_search", label: "完整", about: "推演次数多好几倍，多数不到一秒，难选的要几秒。适合跟随建议" },
];

/** 0 stands for null, which a list cannot hold. */
const THREADS = [
  { value: 0, label: "自动" },
  ...[1, 2, 4, 6, 8, 12, 16].map((n) => ({ value: n, label: `${n} 个` })),
];

/** How far the AI looks ahead. It counts from the next decision on, also in the middle of a career. */
export function SearchDepth() {
  const [extras, setExtras] = useSetting("scenario_extras");
  return (
    <div className="flex flex-col gap-1.5 text-[12.5px]" style={{ color: "var(--cs-ink-muted)" }}>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <strong style={{ color: "var(--cs-ink)" }}>AI 推演</strong>
        <ChoicePills label="AI 推演" value={extras.uaf_model} options={DEPTHS} onChange={(uaf_model) => setExtras({ uaf_model })} />
        <label className="ml-auto flex items-center gap-2" title="只影响快慢，不影响选什么">
          线程
          <SelectField
            label="线程数"
            value={extras.uaf_search_threads ?? 0}
            options={THREADS}
            onChange={(threads) => setExtras({ uaf_search_threads: threads || null })}
          />
        </label>
      </div>
      <p>{DEPTHS.find(({ value }) => value === extras.uaf_model)?.about}。随时能换。</p>
    </div>
  );
}
