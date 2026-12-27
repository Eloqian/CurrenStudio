import { useEffect, useState } from "react";
import { useStudioStore } from "../store/useStudioStore";
import { fetchPicture } from "./transport";

/** Each picture is read once. A missing one is asked for again when another picture pack is installed. */
const pictures = new Map<string, string | null>();
let pack: number | null = null;
const reading = new Map<string, Promise<void>>();

/** A picture of the game, such as "skill-icon/20011". Null while it is read, when the player has none, and without a path. */
export function usePicture(path: string | null): string | null {
  const boot = useStudioStore((s) => s.bootstrap);
  const version = useStudioStore((s) => s.snapshot.art_pack.version);
  const [, setRead] = useState(0);
  useEffect(() => {
    if (version !== pack) {
      pack = version;
      for (const [key, url] of pictures) if (url === null) pictures.delete(key);
    }
    if (!boot || path === null || pictures.has(path)) return;
    let current = true;
    const work =
      reading.get(path) ??
      fetchPicture(boot, path)
        .then((url) => void pictures.set(path, url))
        // The next one that shows it asks again.
        .catch(() => undefined)
        .finally(() => reading.delete(path));
    reading.set(path, work);
    void work.then(() => current && setRead((n) => n + 1));
    return () => {
      current = false;
    };
  }, [boot, path, version]);
  return path === null ? null : (pictures.get(path) ?? null);
}
