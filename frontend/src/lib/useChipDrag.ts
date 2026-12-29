import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type PointerEvent } from "react";

/** Between two chips of a row, counted without the dragged one. */
export interface ChipSpot<R extends string> {
  row: R;
  at: number;
}
export interface ChipDrag<R extends string, I extends string | number> {
  id: I;
  /** Where the top left corner of the dragged chip is on the screen: level with the pointer and to the right of it, so that the gap stays in sight. */
  left: number;
  top: number;
  over: ChipSpot<R> | null;
}

/** A shorter way is a click. */
const START_PX = 4;
const BESIDE_PX = 12;
/** The nearest row takes a chip that is let go this far outside of it. */
const REACH_PX = 40;

/** The spot under the pointer. Rows carry `data-row`, chips `data-chip`. */
function spotAt<R extends string>(box: HTMLElement, id: string | number, x: number, y: number, mode: "insert" | "swap"): ChipSpot<R> | null {
  const sides = box.getBoundingClientRect();
  if (x < sides.left - REACH_PX || x > sides.right + REACH_PX) return null;
  let [nearest, distance]: [HTMLElement | null, number] = [null, REACH_PX];
  const rows = box.hasAttribute("data-row") ? [box] : box.querySelectorAll<HTMLElement>("[data-row]");
  for (const row of rows) {
    const { top, bottom } = row.getBoundingClientRect();
    const away = Math.max(top - y, y - bottom, 0);
    if (away < distance) [nearest, distance] = [row, away];
  }
  if (!nearest) return null;
  const chips = [...nearest.querySelectorAll<HTMLElement>("[data-chip]")]
    .map((chip) => ({ chip, edge: chip.getBoundingClientRect() }));
  // A score belongs to a fixed factor. Swap with the tile under the pointer, never the gap beside it.
  if (mode === "swap") {
    const at = chips.findIndex(({ edge }) => x >= edge.left && x <= edge.right && y >= edge.top && y <= edge.bottom);
    return at < 0 ? null : { row: nearest.dataset.row as R, at };
  }
  // Above, below and between the lines the nearest line of chips counts.
  const lines = chips.map(({ edge }) => edge.top + edge.height / 2);
  const line = lines.reduce((best, own) => (Math.abs(own - y) < Math.abs(best - y) ? own : best), lines[0] ?? y);
  const before = chips.filter(({ chip, edge }, i) =>
    chip.dataset.chip !== String(id) && (lines[i]! < line - 1 || (lines[i]! <= line + 1 && edge.left + edge.width / 2 < x)));
  return { row: nearest.dataset.row as R, at: before.length };
}

/** Which side of a chip the gap is on, for `others` without the dragged chip. */
export function gapSide<I>(others: readonly I[], id: I, gap: number | null): "before" | "after" | null {
  const n = others.indexOf(id);
  if (gap === null || n < 0) return null;
  return n === gap ? "before" : n === others.length - 1 && gap > n ? "after" : null;
}

/**
 * Drags chips inside and between the rows of `box`. The desktop window keeps the drag and drop of
 * the browser for files, so this follows the pointer itself. On a touch screen only an element with
 * `data-grip` starts a drag, the rest of the chip scrolls the page.
 */
export function useChipDrag<R extends string, I extends string | number>(
  onDrop: (id: I, spot: ChipSpot<R>) => void,
  mode: "insert" | "swap" = "insert",
) {
  const box = useRef<HTMLDivElement>(null);
  const start = useRef<{ x: number; y: number; top: number } | null>(null);
  const moved = useRef(false);
  const [drag, setDrag] = useState<ChipDrag<R, I> | null>(null);
  const cancel = () => {
    start.current = null;
    setDrag(null);
  };
  const dragging = drag !== null;
  useEffect(() => {
    if (!dragging) return;
    const onKey = (event: globalThis.KeyboardEvent) => event.key === "Escape" && cancel();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [dragging]);

  const handlers = (id: I) => ({
    onPointerDown: (event: PointerEvent<HTMLElement>) => {
      moved.current = false;
      const gripped = event.pointerType !== "touch" || (event.target as Element).closest("[data-grip]");
      const chip = event.currentTarget.closest("[data-chip]");
      // The browser still reports the pointer over a button that is switched off.
      if (event.button !== 0 || !gripped || !chip || event.currentTarget.matches(":disabled")) return;
      start.current = { x: event.clientX, y: event.clientY, top: chip.getBoundingClientRect().top };
      event.currentTarget.setPointerCapture(event.pointerId);
    },
    onPointerMove: (event: PointerEvent<HTMLElement>) => {
      const from = start.current;
      if (!from || !box.current) return;
      const [dx, dy] = [event.clientX - from.x, event.clientY - from.y];
      if (!dragging && Math.hypot(dx, dy) < START_PX) return;
      moved.current = true;
      setDrag({ id, left: event.clientX + BESIDE_PX, top: from.top + dy, over: spotAt<R>(box.current, id, event.clientX, event.clientY, mode) });
    },
    onPointerUp: (event: PointerEvent<HTMLElement>) => {
      // The last picture can be a move behind.
      const over = start.current && moved.current && box.current && spotAt<R>(box.current, id, event.clientX, event.clientY, mode);
      cancel();
      if (over) onDrop(id, over);
    },
    onPointerCancel: cancel,
    // The browser ends a drag with a click on the chip. One from the keyboard has no `detail`.
    onClickCapture: (event: MouseEvent<HTMLElement>) => {
      if (moved.current && event.detail > 0) event.stopPropagation();
    },
  });
  return { box, drag, handlers };
}

/** The arrow keys do the same without a mouse: along the row, or to the row above or below. */
export function arrowOf(event: KeyboardEvent): { along: number; across: number } | null {
  switch (event.key) {
    case "ArrowLeft": return { along: -1, across: 0 };
    case "ArrowRight": return { along: 1, across: 0 };
    case "ArrowUp": return { along: 0, across: -1 };
    case "ArrowDown": return { along: 0, across: 1 };
    default: return null;
  }
}
