import { useStudioStore } from "../store/useStudioStore";
import type { AppConfig } from "../types/studio";

type Edit<T> = Partial<T> | ((current: T) => Partial<T>);
export type SetSection<K extends keyof AppConfig> = (change: Edit<AppConfig[K]>) => void;

/** One config section and a function that saves changes to some of its fields. */
export function useSetting<K extends keyof AppConfig>(
  section: K,
): [AppConfig[K], SetSection<K>] {
  const value = useStudioStore((s) => s.config[section]);
  const updateConfig = useStudioStore((s) => s.updateConfig);
  const patch: SetSection<K> = (change) => {
    void updateConfig((config) => {
      const current = config[section];
      const fields = typeof change === "function" ? change(current) : change;
      return { ...config, [section]: { ...current, ...fields } };
    });
  };
  return [value, patch];
}
