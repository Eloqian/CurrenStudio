import { type ReactNode, useEffect, useRef, useState } from "react";
import { decodeAtomicFramePayload, openAuthedWebSocket } from "../../lib/transport";
import { useStudioStore } from "../../store/useStudioStore";

const RETRY_MS = 2000;

/**
 * The emulator's picture. Frames are only received while this is on screen, so other pages
 * and a hidden window cost nothing. Drawing skips to the newest frame and never goes through the store.
 */
export function LiveScreen({ className, fallback = null }: { className: string; fallback?: ReactNode }) {
  const boot = useStudioStore((s) => s.bootstrap);
  const ready = useStudioStore((s) => s.connection === "live" && s.snapshot.capture.connected);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [hasFrame, setHasFrame] = useState(false);

  useEffect(() => {
    if (!boot || !ready) return;
    let socket: WebSocket | null = null;
    let retry = 0;
    let newest: Blob | null = null;
    let drawing = false;
    let ended = false;

    const draw = async () => {
      drawing = true;
      try {
        while (newest && !ended) {
          const blob = newest;
          newest = null;
          const picture = await createImageBitmap(blob);
          const canvas = canvasRef.current;
          if (canvas && !ended) {
            if (canvas.width !== picture.width) canvas.width = picture.width;
            if (canvas.height !== picture.height) canvas.height = picture.height;
            canvas.getContext("2d")?.drawImage(picture, 0, 0);
            setHasFrame(true);
          }
          picture.close();
        }
      } finally {
        drawing = false;
      }
    };

    const close = () => {
      window.clearTimeout(retry);
      const closing = socket;
      socket = null;
      closing?.close();
    };
    const open = () => {
      if (socket) return;
      const ws = openAuthedWebSocket(boot.ws_frames_url, boot.control_token);
      ws.binaryType = "arraybuffer";
      ws.onmessage = (ev) => {
        if (ws !== socket || !(ev.data instanceof ArrayBuffer)) return;
        newest = decodeAtomicFramePayload(ev.data).blob;
        if (!drawing) void draw();
      };
      ws.onclose = () => {
        if (ws !== socket) return;
        socket = null;
        retry = window.setTimeout(open, RETRY_MS);
      };
      socket = ws;
    };
    const followVisibility = () => (document.hidden ? close() : open());

    followVisibility();
    document.addEventListener("visibilitychange", followVisibility);
    return () => {
      ended = true;
      document.removeEventListener("visibilitychange", followVisibility);
      close();
      setHasFrame(false);
    };
  }, [boot, ready]);

  return (
    <>
      <canvas ref={canvasRef} role="img" aria-label="模拟器当前画面" hidden={!hasFrame} className={className} />
      {!hasFrame && fallback}
    </>
  );
}
