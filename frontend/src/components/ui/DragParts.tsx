import type { ReactNode } from "react";
import { createPortal } from "react-dom";
import { GripVertical } from "lucide-react";

/** The handle of a chip on a touch screen. */
export function Grip({ visible = false }: { visible?: boolean }) {
  return <GripVertical data-grip className={`h-3.5 w-3.5 shrink-0 touch-none ${visible ? "" : "hidden pointer-coarse:block"}`} style={{ color: "var(--cs-ink-soft)" }} />;
}

/** Where the dragged chip would go in, beside a chip with `relative`. */
export function GapMark({ side }: { side: "before" | "after" | null }) {
  return side && (
    <span
      aria-hidden
      className={`absolute inset-y-0 w-[3px] rounded-full ${side === "before" ? "-left-[6px]" : "-right-[6px]"}`}
      style={{ backgroundColor: "var(--cs-primary)" }}
    />
  );
}

/** The chip that goes with the pointer. */
export function DraggedChip({ left, top, children }: { left: number; top: number; children: ReactNode }) {
  return createPortal(
    <div
      aria-hidden
      className="cs-inset pointer-events-none fixed left-0 top-0 z-50 inline-flex items-center gap-1.5 px-2.5 py-1 text-[12px] font-semibold"
      style={{ transform: `translate(${left}px, ${top}px)`, borderColor: "var(--cs-primary)", boxShadow: "0 8px 20px rgba(0, 0, 0, 0.18)", color: "var(--cs-ink)" }}
    >
      {children}
    </div>,
    document.body,
  );
}
