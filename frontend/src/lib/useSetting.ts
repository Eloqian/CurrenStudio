import { useStudioStore } from "../store/useStudioStore";
import type { AppConfig } from "../types/studio";

/** One config section and a function that saves changes to some of its fields. */
export function useSetting<K extends keyof AppConfig>(
  section: K,
): [AppConfig[K], (change: Partial<AppConfig[K]>) => void] {
  const value = useStudioStore((s) => s.config[section]);
  const updateConfig = useStudioStore((s) => s.updateConfig);
  const patch = (change: Partial<AppConfig[K]>): void => {
    void updateConfig((config) => ({ ...config, [section]: { ...config[section], ...change } }));
  };
  return [value, patch];
}
