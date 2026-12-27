/** Several on/off choices in one row. */
export function ChipGroup<T extends string | number>({
  options,
  value,
  onChange,
  label,
  disabled = false,
}: {
  options: readonly { value: T; label: string }[];
  value: readonly T[];
  onChange: (next: T[]) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <div role="group" aria-label={label} className="flex flex-wrap gap-1.5">
      {options.map((option) => {
        const on = value.includes(option.value);
        return (
          <button
            key={option.value}
            type="button"
            aria-pressed={on}
            disabled={disabled}
            onClick={() =>
              onChange(on ? value.filter((v) => v !== option.value) : [...value, option.value])
            }
            className="rounded-lg px-2.5 py-1 text-[12px] font-semibold cursor-pointer transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
            style={{
              backgroundColor: on ? "var(--cs-primary-soft)" : "var(--cs-inset)",
              border: `1px solid ${on ? "var(--cs-primary-border)" : "var(--cs-border)"}`,
              color: on ? "var(--cs-primary-text)" : "var(--cs-ink-muted)",
            }}
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}
