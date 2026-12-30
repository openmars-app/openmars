import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useBackDismiss } from "@/hooks/useBackDismiss";
import { useLayoutMode } from "@/hooks/useLayoutMode";
import { useVisualViewport } from "@/hooks/useVisualViewport";
import { useRenderPause } from "@/stores/renderPauseStore";
import { Z_INDEX } from "@/constants/zIndex";
import CloseButton from "../buttons/CloseButton";
import { FeedbackForm } from "../debug/FeedbackWindow";
import { FeedbackIcon } from "../menuIcons";
import GameMenuModal from "./GameMenuModal";

function ReportDialog({ onClose }: { onClose: () => void }) {
  const { isCompact } = useLayoutMode();
  const viewport = useVisualViewport(isCompact);
  const scrollArea = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const field = document.activeElement;
    if (field && scrollArea.current?.contains(field)) {
      field.scrollIntoView({ block: "nearest" });
    }
  }, [viewport.height, viewport.offsetTop]);
  useBackDismiss(onClose);
  useRenderPause("menu-report", true);
  const form = <FeedbackForm gameState={null} />;
  if (!isCompact) {
    return (
      <GameMenuModal
        title="Report issue"
        showBackdrop
        showCloseButton
        zIndex={Z_INDEX.APP_OVERLAY}
        onClose={onClose}
      >
        {form}
      </GameMenuModal>
    );
  }
  return (
    <section
      role="dialog"
      aria-modal="true"
      aria-label="Report issue"
      className="fixed inset-x-0 flex flex-col bg-black text-white pt-[var(--safe-top)] pb-[var(--safe-bottom)] pl-[var(--safe-left)] pr-[var(--safe-right)]"
      style={{ top: viewport.offsetTop, height: viewport.height, zIndex: Z_INDEX.APP_OVERLAY }}
    >
      <header className="flex shrink-0 items-center gap-3 border-b border-white/15 pl-4 pr-2">
        <span className="text-[#ffdb9d]">
          <FeedbackIcon />
        </span>
        <h1 className="m-0 flex-1 font-orbitron text-base font-semibold">Report issue</h1>
        <CloseButton onClick={onClose} label="Close report" />
      </header>
      <div
        ref={scrollArea}
        className="min-h-0 overflow-y-auto overscroll-contain"
        onFocus={(event) => event.target.scrollIntoView({ block: "nearest" })}
      >
        <div className="mx-auto max-w-xl px-4 py-3">{form}</div>
      </div>
    </section>
  );
}

export default function MenuReport() {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const toggle = () => setOpen((prev) => !prev);
    window.addEventListener("toggle-feedback-window", toggle);
    return () => window.removeEventListener("toggle-feedback-window", toggle);
  }, []);
  return open ? <ReportDialog onClose={() => setOpen(false)} /> : null;
}
