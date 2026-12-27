import { useEffect, useState } from "react";
import { useStudioStore } from "../store/useStudioStore";
import type { CatalogIdKind, CatalogItemMap, CatalogKind } from "../types/studio";
import { searchCatalog } from "./transport";

/** All trainees and all cards, so the list can also be looked through. */
const SEARCH_LIMIT = 1000;
const SEARCH_DELAY_MS = 180;

/** Names already looked up in this session, so lists do not flicker when reopened. */
const known = new Map<string, CatalogItemMap[CatalogKind]>();

function remember<K extends CatalogKind>(kind: K, items: readonly CatalogItemMap[K][]): void {
  for (const item of items) known.set(`${kind}:${"id" in item ? item.id : item.name}`, item);
}

/** The service to query, or null when name data is missing or this is the demo. */
function useCatalogSource() {
  const bootstrap = useStudioStore((s) => s.bootstrap);
  const ready = useStudioStore((s) => s.snapshot.sidecars_ready.game_catalog);
  return ready ? bootstrap : null;
}

export function useCatalogSearch<K extends "trainees" | "supports" | "events">(
  kind: K,
  query: string,
): { items: CatalogItemMap[K][]; state: "unavailable" | "loading" | "ready" | "failed" } {
  const source = useCatalogSource();
  const demo = useStudioStore((s) => s.demoCatalog);
  const [found, setFound] = useState<CatalogItemMap[K][] | "failed" | null>(null);
  const text = query.trim();

  useEffect(() => {
    if (!source) return;
    let current = true;
    setFound(null);
    const timer = window.setTimeout(
      () => {
        searchCatalog(source, kind, { query: text, limit: SEARCH_LIMIT }).then(
          (items) => {
            remember(kind, items);
            if (current) setFound(items);
          },
          () => {
            if (current) setFound("failed");
          },
        );
      },
      text ? SEARCH_DELAY_MS : 0,
    );
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [source, kind, text]);

  if (demo) {
    const items: CatalogItemMap[K][] = demo[kind];
    return { items: items.filter((item) => item.name.includes(text)), state: "ready" };
  }
  if (!source) return { items: [], state: "unavailable" };
  if (found === null) return { items: [], state: "loading" };
  if (found === "failed") return { items: [], state: "failed" };
  return { items: found, state: "ready" };
}

const WHOLE_LIMIT = 1000;
type WholeKind = "courses" | "shop_skills" | "factors";
const whole = new Map<WholeKind, Promise<unknown>>();

/** A complete list, read once. Null while loading or when the data is missing. */
export function useWholeCatalog<K extends WholeKind>(kind: K): { items: CatalogItemMap[K][] | null; missing: boolean } {
  const source = useCatalogSource();
  const demo = useStudioStore((s) => s.demoCatalog);
  const [found, setFound] = useState<CatalogItemMap[K][] | "failed" | null>(null);

  useEffect(() => {
    if (!source) return;
    let current = true;
    const reading =
      (whole.get(kind) as Promise<CatalogItemMap[K][]> | undefined) ??
      searchCatalog(source, kind, { query: "", limit: WHOLE_LIMIT });
    whole.set(kind, reading);
    reading.then(
      (items) => {
        remember(kind, items);
        if (current) setFound(items);
      },
      () => {
        whole.delete(kind);
        if (current) setFound("failed");
      },
    );
    return () => {
      current = false;
    };
  }, [source, kind]);

  if (demo) return { items: demo[kind], missing: false };
  if (!source || found === "failed") return { items: null, missing: true };
  return { items: found, missing: false };
}

/** Looks up saved ids. The returned function gives undefined while a name is not known. */
export function useCatalogItems<K extends CatalogIdKind>(
  kind: K,
  ids: readonly number[],
): (id: number) => CatalogItemMap[K] | undefined {
  const source = useCatalogSource();
  const demo = useStudioStore((s) => s.demoCatalog);
  const [, setLoaded] = useState(0);
  const key = ids.join(",");

  useEffect(() => {
    if (!source || !key) return;
    let current = true;
    const missing = key.split(",").filter((id) => !known.has(`${kind}:${id}`));
    void Promise.allSettled(
      missing.map(async (id) => remember(kind, await searchCatalog(source, kind, { id: Number(id) }))),
    ).then(() => {
      if (current) setLoaded((n) => n + 1);
    });
    return () => {
      current = false;
    };
  }, [source, kind, key]);

  return (id) =>
    demo
      ? demo[kind].find((item) => item.id === id)
      : (known.get(`${kind}:${id}`) as CatalogItemMap[K] | undefined);
}
