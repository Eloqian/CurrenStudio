import type { AppConfig } from "../types/studio";

type Events = AppConfig["events"];

/** A retry must edit the latest answers, including any just saved in another window. */
export function setAnswer(id: number, index: number) {
  return ({ overrides }: Events) => ({ overrides: { ...overrides, [id]: index } });
}

export function removeAnswers(ids: readonly number[]) {
  return ({ overrides }: Events) => ({
    overrides: Object.fromEntries(Object.entries(overrides).filter(([id]) => !ids.includes(Number(id)))),
  });
}
