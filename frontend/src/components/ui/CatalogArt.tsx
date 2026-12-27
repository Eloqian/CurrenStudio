import { useEffect, useRef, useState } from "react";
import { CARD_TYPES, RARITY_LABELS } from "../../lib/labels";
import { usePicture } from "../../lib/usePicture";
import type { CatalogCard } from "../../types/studio";

export type ArtKind = "trainees" | "supports";

const RARITY_FRAMES = [
  "var(--cs-border-strong)",
  "linear-gradient(145deg, #dfe5ee, #8b97a8)",
  "linear-gradient(145deg, #ffe9a3, #d1921c)",
  "linear-gradient(135deg, #ff9ec4, #ffd66b 34%, #7fe0b2 62%, #86a8ff)",
];

/** True once the element has come near the visible part of its list. */
function useNear() {
  const ref = useRef<HTMLSpanElement>(null);
  const [near, setNear] = useState(false);
  useEffect(() => {
    if (near || !ref.current) return;
    const watch = new IntersectionObserver(([entry]) => entry.isIntersecting && setNear(true), { rootMargin: "300px" });
    watch.observe(ref.current);
    return () => watch.disconnect();
  }, [near]);
  return { ref, near };
}

/** Card art or a trainee's portrait. Without the picture, the first character of the name on the color of the type. */
export function CatalogArt({ kind, item, className = "", bare = false }: {
  kind: ArtKind;
  item: CatalogCard;
  className?: string;
  /** Without the type and the rarity, where the picture is too small for them. */
  bare?: boolean;
}) {
  const { ref, near } = useNear();
  const picture = usePicture(near ? `art/${kind}/${item.id}` : null);
  const card = kind === "supports";
  const type = CARD_TYPES[item.card_type ?? -1];
  const color = type?.color ?? "#f23d63";
  const rarity = item.rarity ?? 0;
  return (
    <span
      ref={ref}
      aria-hidden="true"
      className={`relative block shrink-0 overflow-hidden ${card ? "aspect-[3/4] rounded-[10px] p-[2px]" : "aspect-square rounded-[14px]"} ${className}`}
      style={{ background: card ? RARITY_FRAMES[rarity] : `linear-gradient(160deg, ${color}26, ${color}0d)`, containerType: "inline-size" }}
    >
      {picture ? (
        <img src={picture} alt="" draggable={false} className={`h-full w-full object-cover ${card ? "rounded-[8px] bg-[var(--cs-surface)]" : ""}`} />
      ) : (
        <span
          className={`flex h-full w-full items-center justify-center font-extrabold ${card ? "rounded-[8px]" : ""}`}
          style={{ color, fontSize: "44cqw", background: `linear-gradient(160deg, ${color}30, ${color}12), var(--cs-surface)` }}
        >
          {(item.character_name ?? item.name).trim().slice(0, 1)}
        </span>
      )}
      {!bare && card && type && (
        <span
          className="absolute right-[4px] top-[4px] flex h-[18px] min-w-[18px] items-center justify-center rounded-md px-1 text-[10.5px] font-extrabold leading-none text-white"
          style={{ backgroundColor: type.color, boxShadow: "0 1px 3px rgba(0,0,0,0.4)" }}
        >
          {type.label.slice(0, 1)}
        </span>
      )}
      {!bare && card && rarity > 0 && (
        <span
          className="absolute left-[4px] top-[4px] rounded-md px-1 py-[3px] text-[9.5px] font-extrabold leading-none text-white"
          style={{ backgroundColor: "rgba(20,14,24,0.72)" }}
        >
          {RARITY_LABELS[rarity]}
        </span>
      )}
    </span>
  );
}
