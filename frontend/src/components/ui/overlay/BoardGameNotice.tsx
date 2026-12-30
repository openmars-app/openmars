import { useRef, useState } from "react";
import { assetImage } from "@/assets";
import { Z_INDEX } from "@/constants/zIndex";
import { useBackDismiss } from "@/hooks/useBackDismiss";
import { useLayoutMode } from "@/hooks/useLayoutMode";
import { useRenderPause } from "@/stores/renderPauseStore";
import { useVersionStore } from "@/stores/versionStore";
import GameButton from "../buttons/GameButton";
import { useModal } from "../GameModal/useModal";
import GameMenuModal from "./GameMenuModal";

const DISMISSED_KEY = "openmars.boardGameNotice.dismissed";
const TITLE = "The game behind Open Mars";

function readDismissed() {
  try {
    return localStorage.getItem(DISMISSED_KEY) === "true";
  } catch {
    return false;
  }
}

function BoardGameDialog({ onDismiss }: { onDismiss: () => void }) {
  const { isCompact } = useLayoutMode();
  const modalRef = useRef<HTMLDivElement>(null);
  useModal({
    modalRef,
    isVisible: true,
    onClose: onDismiss,
    focusContainer: true,
    closeOnEscape: false,
  });
  useBackDismiss(onDismiss);
  useRenderPause("board-game-notice", true);

  const photo = (
    <figure className="game-panel game-panel-clipped h-[clamp(140px,27dvh,230px)] p-px [--modal-accent:#d9ad7c] compact:h-auto compact:my-3 compact:ml-4 compact:min-h-0">
      <img
        {...assetImage("branding/terraforming-mars", isCompact ? "38vw" : "496px")}
        alt="The Terraforming Mars board game laid out on a table"
        className="game-panel-clipped block h-full w-full object-cover"
      />
      <figcaption className="game-panel-clipped absolute inset-px flex items-end justify-end bg-linear-to-t from-black/90 to-transparent to-[48px] text-xs text-white">
        <a
          href="https://fryxgames.se/product/terraforming-mars/"
          target="_blank"
          rel="noopener noreferrer"
          className="inline-flex h-12 items-end px-3 pb-2 underline decoration-white/60 underline-offset-2 hover:decoration-white focus-visible:-outline-offset-4"
        >
          Image from FryxGames
        </a>
      </figcaption>
    </figure>
  );
  const message = (
    <div className="space-y-3 text-left text-base leading-relaxed text-white/90 compact:space-y-2 compact:text-sm compact:leading-5">
      <p>
        Open Mars is a community-driven, unofficial project inspired by the board game{" "}
        <strong className="text-[#ffdb9d]">Terraforming Mars</strong> by FryxGames.
      </p>
      <p>
        If you enjoy playing Open Mars, please consider supporting the original creators by
        purchasing a copy of the physical board game.
      </p>
      <p className="text-xs leading-relaxed text-white/60 compact:leading-4">
        Open Mars is independent of FryxGames and claims no ownership of the original game's artwork
        or trademarks.
      </p>
    </div>
  );
  const footer = (
    <div className="flex shrink-0 justify-end pt-6 compact:px-4 compact:py-3">
      <GameButton onClick={onDismiss} height={44}>
        Dismiss
      </GameButton>
    </div>
  );

  if (isCompact) {
    return (
      <div
        ref={modalRef}
        tabIndex={-1}
        role="dialog"
        aria-modal="true"
        aria-label={TITLE}
        className="fixed inset-0 flex flex-col bg-black text-white outline-none pt-[var(--safe-top)] pb-[var(--safe-bottom)] pl-[var(--safe-left)] pr-[var(--safe-right)]"
        style={{ zIndex: Z_INDEX.APP_OVERLAY }}
      >
        <h1 className="shrink-0 border-b border-white/15 px-4 py-3 font-orbitron text-base font-bold">
          {TITLE}
        </h1>
        <div className="grid flex-1 min-h-0 grid-cols-[38%_1fr] grid-rows-1">
          {photo}
          <div className="flex flex-col min-h-0">
            <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 py-3">
              {message}
            </div>
            {footer}
          </div>
        </div>
      </div>
    );
  }

  return (
    <GameMenuModal
      ref={modalRef}
      layout="notice"
      title={TITLE}
      showBackdrop
      zIndex={Z_INDEX.APP_OVERLAY}
      footer={footer}
    >
      {photo}
      <div className="mt-5">{message}</div>
    </GameMenuModal>
  );
}

export default function BoardGameNotice({ active }: { active: boolean }) {
  const [dismissed, setDismissed] = useState(readDismissed);
  const changelogOpen = useVersionStore((state) => state.changelogOpen);
  if (!active || changelogOpen || dismissed) {
    return null;
  }

  const dismiss = () => {
    setDismissed(true);
    try {
      localStorage.setItem(DISMISSED_KEY, "true");
    } catch {
      // The in-memory dismissal still lasts for this visit.
    }
  };
  return <BoardGameDialog onDismiss={dismiss} />;
}
