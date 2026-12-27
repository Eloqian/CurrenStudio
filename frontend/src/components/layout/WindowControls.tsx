import { Copy, Minus, Square, X } from "lucide-react";
import { useEffect, useState } from "react";
import { windowCommand } from "../../lib/transport";

/** Height of the page header, which doubles as the window's title bar. */
const DRAG_HEIGHT = 56;
const INTERACTIVE = "button, a, input, select, textarea, label, [role=dialog] > *";

/** The desktop window has no system title bar: the page header moves it, and these buttons control it. */
export function WindowControls({ compact }: { compact: boolean }) {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    const drag = (ev: MouseEvent) => {
      const target = ev.target as Element;
      if (ev.button !== 0 || ev.clientY > DRAG_HEIGHT || target.closest(INTERACTIVE)) return;
      ev.preventDefault();
      void windowCommand(ev.detail === 2 ? "toggle_maximize" : "start_dragging");
    };
    const readSize = () => void windowCommand<boolean>("is_maximized").then(setMaximized);
    readSize();
    document.addEventListener("mousedown", drag);
    window.addEventListener("resize", readSize);
    return () => {
      document.removeEventListener("mousedown", drag);
      window.removeEventListener("resize", readSize);
    };
  }, []);

  return (
    <div className="cs-window-controls" data-compact={compact} role="group" aria-label="窗口">
      <button type="button" aria-label="最小化" title="最小化" onClick={() => void windowCommand("minimize")}>
        <Minus className="w-4 h-4" />
      </button>
      {!compact && (
        <button
          type="button"
          aria-label={maximized ? "还原" : "最大化"}
          title={maximized ? "还原" : "最大化"}
          onClick={() => void windowCommand("toggle_maximize")}
        >
          {maximized ? <Copy className="w-3.5 h-3.5 -scale-x-100" /> : <Square className="w-3.5 h-3.5" />}
        </button>
      )}
      <button type="button" className="cs-window-close" aria-label="关闭" title="关闭" onClick={() => void windowCommand("close")}>
        <X className="w-4 h-4" />
      </button>
    </div>
  );
}
