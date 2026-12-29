import { useEffect, useRef, type ReactNode } from "react";
import { X } from "lucide-react";

/** Native modal focus and Escape work in both the desktop and the browser. */
export function ReportDialog({ label, onClose, children }: {
  label: string;
  onClose: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    return () => dialog.close();
  }, []);
  return (
    <dialog ref={ref} aria-label={label} className="cs-report-dialog cs-card" onCancel={(event) => { event.stopPropagation(); onClose(); }}
      onClick={(e) => {
        if (e.target !== e.currentTarget) return;
        const b = e.currentTarget.getBoundingClientRect();
        if (e.clientX < b.left || e.clientX > b.right || e.clientY < b.top || e.clientY > b.bottom) onClose();
      }}>
      <button className="cs-btn cs-btn-ghost cs-report-close" aria-label="关闭" type="button" onClick={onClose}>
        <X size={17} />
      </button>
      {children}
    </dialog>
  );
}
