import { useEngineStore } from "@/stores/engineStore";
import { Z_INDEX } from "@/constants/zIndex";

export default function BoardDownloadProgress({ inline = false }: { inline?: boolean }) {
  const progress = useEngineStore((state) => state.boardProgress);
  if (progress === null) return null;
  const percent = Math.round(progress * 100);
  const placement = inline
    ? "mx-auto mb-2 shrink-0"
    : "fixed left-1/2 -translate-x-1/2 bottom-[calc(var(--safe-bottom)+22px)] compact:bottom-auto compact:top-[calc(var(--safe-top)+18px)]";
  return (
    <div
      role="progressbar"
      aria-label="Downloading game assets"
      aria-valuenow={percent}
      className={`${placement} w-60 compact:w-52 pointer-events-none text-white font-orbitron text-[11px] drop-shadow-[0_1px_3px_black]`}
      style={{ zIndex: Z_INDEX.COST_DISPLAY }}
    >
      <div className="flex items-center justify-between mb-1.5">
        <span>Downloading game assets</span>
        <span className="font-semibold">{percent}%</span>
      </div>
      <div className="h-[3px] bg-white/25">
        <div className="h-full bg-[#a7c3ff]" style={{ width: `${percent}%` }} />
      </div>
    </div>
  );
}
