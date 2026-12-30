import type { AppConfig } from "../types/studio";

type Targets = AppConfig["factor_targets"];

export function moveItem<T>(items: readonly T[], item: T, at: number): T[] | null {
  const from = items.indexOf(item);
  if (from < 0 || from === at || at < 0 || at >= items.length) return null;
  const next = items.slice();
  next.splice(from, 1);
  next.splice(at, 0, item);
  return next;
}

/** The service stores scores in a sorted map. Only the player can supply the order within a score. */
export function whiteRows({ white_weights: weights, white_order: order }: Targets) {
  const groups = new Map<number, string[]>();
  for (const name of new Set([...(order ?? []), ...Object.keys(weights)])) {
    if (!Object.hasOwn(weights, name)) continue;
    const score = weights[name];
    const row = groups.get(score);
    if (row) row.push(name);
    else groups.set(score, [name]);
  }
  return [...groups].sort(([a], [b]) => b - a).map(([score, names]) => ({ score, names }));
}

export function giveWhite(targets: Targets, names: readonly string[], score: number | null): Partial<Targets> {
  const white_weights = { ...targets.white_weights };
  for (const name of names) {
    if (score === null) delete white_weights[name];
    else white_weights[name] = score;
  }
  const white_order = targets.white_order?.filter((name) => Object.hasOwn(white_weights, name));
  return { white_weights, white_order };
}

/** The drop index counts the gap after removing the held chip, just as it does for skills. */
export function moveWhite(targets: Targets, name: string, score: number, at: number, replay = false): Partial<Targets> | null {
  const rows = whiteRows(targets);
  const source = rows.find((row) => row.score === targets.white_weights[name]);
  const dest = rows.find((row) => row.score === score);
  if (!source || at < 0) return null;
  const from = source.names.indexOf(name);
  if (from < 0 || (source === dest && from === at)) return null;
  // The user dropped on an existing row. After a conflicting edit, keep its score
  // even if the row is gone, or append if it now has fewer names.
  if (!dest) return replay ? giveWhite(targets, [name], score) : null;
  source.names.splice(from, 1);
  if (!replay && at > dest.names.length) return null;
  dest.names.splice(at, 0, name);
  const white_order = rows.flatMap((row) => row.names);
  return source === dest ? { white_order } : { white_order, white_weights: { ...targets.white_weights, [name]: score } };
}
