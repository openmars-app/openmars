import { useBackDismiss } from "@/hooks/useBackDismiss";
import { useVisualViewport } from "@/hooks/useVisualViewport";
import { useRenderPause } from "@/stores/renderPauseStore";
import { Z_INDEX } from "@/constants/zIndex";
import CloseButton from "../buttons/CloseButton";
import { FeedbackIcon } from "../menuIcons";
import GameMenuModal from "../overlay/GameMenuModal";
import { ScreenshotPicker, useScreenshots } from "./ScreenshotPicker";
import FloatingWindow from "./FloatingWindow.tsx";
import GameButton from "@/components/ui/buttons/GameButton.tsx";
import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useWindowDrag, useWindowManager } from "./WindowManager.tsx";
import { useLayoutMode } from "@/hooks/useLayoutMode";
import { apiService } from "@/services/apiService.ts";
import { FeedbackDto, GameDto } from "@/types/generated/api-types.ts";

interface FeedbackWindowProps {
  isVisible: boolean;
  onClose: () => void;
  gameState: GameDto | null;
}

const WINDOW_ID = "feedback";
const WINDOW_WIDTH = 460;
const ACCENT = "#8aa7ed";
const EXCLUDE_SELECTORS = [".feedback-content-area"];
const POLL_INTERVAL_MS = 2000;

type FeedbackTag = "bug" | "feature-request";

type ServiceStatus =
  | { state: "loading" }
  | { state: "available" }
  | { state: "unavailable"; reason: string };

const FeedbackWindow: React.FC<FeedbackWindowProps> = ({ isVisible, onClose, gameState }) => {
  const { position, handleMouseDown } = useWindowDrag({
    windowId: WINDOW_ID,
    width: WINDOW_WIDTH,
    height: 565,
    defaultPosition:
      typeof window !== "undefined"
        ? { x: Math.max(20, window.innerWidth / 2 - WINDOW_WIDTH / 2), y: 24 }
        : undefined,
    excludeSelectors: EXCLUDE_SELECTORS,
    isVisible,
  });

  const { getZIndex } = useWindowManager();
  const { isCompact } = useLayoutMode();

  if (!isVisible) {
    return null;
  }
  if (isCompact) {
    return <ReportDialog gameState={gameState} onClose={onClose} />;
  }
  return (
    <FloatingWindow
      title="Feedback"
      onClose={onClose}
      onMouseDown={handleMouseDown}
      style={{
        top: position.y,
        left: position.x,
        width: WINDOW_WIDTH,
        maxHeight: "calc(100dvh - 48px)",
        zIndex: getZIndex(WINDOW_ID),
      }}
    >
      <FeedbackForm gameState={gameState} />
    </FloatingWindow>
  );
};

export function ReportDialog({ onClose, gameState }: Omit<FeedbackWindowProps, "isVisible">) {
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
  useRenderPause("issue-report", true);
  const form = <FeedbackForm gameState={gameState} />;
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
        <div className="mx-auto max-w-4xl px-4 py-2 text-left">{form}</div>
      </div>
    </section>
  );
}

function FeedbackForm({ gameState }: { gameState: GameDto | null }) {
  const { isCompact } = useLayoutMode();
  const screenshots = useScreenshots();
  const [snapshot] = useState(() => (gameState?.id && !gameState.isSpectator ? gameState : null));
  const [includeGame, setIncludeGame] = useState(!!snapshot);
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [author, setAuthor] = useState("");
  const [tags, setTags] = useState<FeedbackTag[]>([]);
  const titleRef = useRef<HTMLInputElement>(null);
  const descriptionRef = useRef<HTMLTextAreaElement>(null);
  const [attempted, setAttempted] = useState(false);
  const [isSubmitting, setIsSubmitting] = useState(false);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [report, setReport] = useState<FeedbackDto | null>(null);
  const [status, setStatus] = useState<ServiceStatus>({ state: "loading" });
  useEffect(() => {
    apiService
      .getBugReportStatus()
      .then((res) => {
        if (res.available) {
          setStatus({ state: "available" });
        } else {
          setStatus({ state: "unavailable", reason: res.reason || "Unknown reason" });
        }
      })
      .catch(() => {
        setStatus({ state: "unavailable", reason: "Could not reach server" });
      });
  }, []);

  useEffect(() => {
    if (report?.status !== "processing") {
      return;
    }
    const timer = setTimeout(() => {
      void apiService
        .getBugReport(report.id)
        .then(setReport)
        .catch(() => {
          setReport(null);
          setErrorMessage("Lost connection while processing feedback");
        });
    }, POLL_INTERVAL_MS);
    return () => clearTimeout(timer);
  }, [report]);

  const toggleTag = (tag: FeedbackTag) => {
    setTags((prev) => (prev.includes(tag) ? prev.filter((t) => t !== tag) : [...prev, tag]));
  };

  const submitLabel = gameState ? "Submit" : "Submit report";
  const busy = isSubmitting || report?.status === "processing";
  const missingTitle = !title.trim();
  const missingDescription = !description.trim();

  const handleSubmit = async () => {
    if (busy || status.state !== "available" || screenshots.checking) {
      return;
    }

    setErrorMessage(null);
    setReport(null);
    setAttempted(true);
    if (missingTitle || missingDescription) {
      (missingTitle ? titleRef : descriptionRef).current?.focus();
      return;
    }

    try {
      setIsSubmitting(true);

      const result = await apiService.submitFeedback(
        {
          title: title.trim(),
          description: description.trim(),
          tags,
          author: author.trim() || undefined,
        },
        screenshots.files,
        includeGame ? snapshot : null,
      );

      setReport(result);
    } catch (err) {
      setErrorMessage(err instanceof Error ? err.message : "Failed to submit feedback");
    } finally {
      setIsSubmitting(false);
    }
  };

  const failure = report?.status === "failed" ? report.statusMessage : errorMessage;
  const alert = useRef<HTMLDivElement>(null);
  useEffect(() => {
    alert.current?.scrollIntoView({ block: "nearest" });
  }, [failure]);

  return (
    <div
      className="feedback-content-area"
      style={{
        flex: 1,
        display: "flex",
        flexDirection: "column",
        gap: "10px",
      }}
    >
      {status.state === "loading" && <CenteredMessage text="Checking availability..." />}

      {status.state === "unavailable" && (
        <CenteredMessage text={`Feedback is not available: ${status.reason}`} />
      )}

      {report?.status === "completed" && (
        <div
          style={{
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            justifyContent: "center",
            minHeight: "160px",
            gap: "16px",
          }}
        >
          <span
            style={{
              color: "rgba(255, 255, 255, 0.8)",
              fontSize: "14px",
            }}
            className="font-orbitron"
          >
            {report.statusMessage || "Report submitted"}
          </span>

          <svg width="48" height="48" viewBox="0 0 48 48" fill="none">
            <circle cx="24" cy="24" r="22" stroke="#4ade80" strokeWidth="2.5" fill="none" />
            <path
              d="M14 24.5L21 31.5L34 18.5"
              stroke="#4ade80"
              strokeWidth="2.5"
              strokeLinecap="round"
              strokeLinejoin="round"
              fill="none"
            />
          </svg>

          {report.issueUrl && (
            <a
              href={report.issueUrl}
              target="_blank"
              rel="noopener noreferrer"
              style={{
                color: ACCENT,
                fontSize: "12px",
                wordBreak: "break-all",
              }}
            >
              {report.issueUrl.startsWith("https://github.com/")
                ? "View issue on GitHub"
                : "View local preview"}
            </a>
          )}
        </div>
      )}

      {status.state === "available" && report?.status !== "completed" && (
        <form
          noValidate
          onPaste={(event) => {
            if (event.clipboardData.files.length && !busy) {
              event.preventDefault();
              void screenshots.add(event.clipboardData.files);
            }
          }}
          onDragOver={(event) => {
            if (event.dataTransfer.types.includes("Files")) {
              event.preventDefault();
            }
          }}
          onDrop={(event) => {
            if (event.dataTransfer.files.length) {
              event.preventDefault();
              if (!busy) {
                void screenshots.add(event.dataTransfer.files);
              }
            }
          }}
          onSubmit={(event) => {
            event.preventDefault();
            void handleSubmit();
          }}
        >
          <fieldset
            disabled={busy}
            className="flex min-w-0 flex-col gap-2.5 compact:grid compact:grid-cols-2 compact:items-start compact:gap-x-4 compact:gap-y-2"
          >
            <div className="flex min-w-0 flex-col gap-2.5 compact:gap-2">
              <div className="flex gap-2">
                <TagChip
                  label="Bug"
                  selected={tags.includes("bug")}
                  onClick={() => toggleTag("bug")}
                  color="#f87171"
                />
                <TagChip
                  label="Feature Request"
                  selected={tags.includes("feature-request")}
                  onClick={() => toggleTag("feature-request")}
                  color="#60a5fa"
                />
              </div>

              <input
                type="text"
                ref={titleRef}
                value={title}
                onChange={(e) => setTitle(e.target.value)}
                aria-label="Title"
                aria-invalid={attempted && missingTitle}
                aria-required="true"
                autoFocus={!gameState && !isCompact}
                placeholder="Title"
                spellCheck={true}
                autoCorrect="off"
                autoComplete="off"
                maxLength={200}
                className="game-input w-full text-sm compact:!text-base compact:!py-2 compact:min-h-11"
              />

              <textarea
                className="game-input w-full resize-y min-h-[92px] text-sm compact:!text-base compact:!py-2 compact:min-h-20"
                ref={descriptionRef}
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                aria-label="Description"
                aria-required="true"
                aria-invalid={attempted && missingDescription}
                placeholder="What happened? What did you expect?"
                spellCheck={true}
                autoCorrect="off"
                autoComplete="off"
                maxLength={30000}
              />
            </div>
            <div className="border border-white/15 bg-white/[0.03] px-3 py-2 text-left">
              <ScreenshotPicker screenshots={screenshots} />
              {snapshot && (
                <label className="mt-2 flex min-h-11 cursor-pointer items-center gap-3 border-t border-white/10 pt-2 text-sm text-white/90">
                  <input
                    type="checkbox"
                    className="size-4 accent-[#9dbbff]"
                    checked={includeGame}
                    onChange={(event) => setIncludeGame(event.target.checked)}
                  />
                  <span>
                    <span className="block font-orbitron text-xs font-semibold">
                      Include game state
                    </span>
                    <span className="block text-xs text-white/65">Chat is excluded.</span>
                  </span>
                </label>
              )}
            </div>

            <div className="flex gap-2 compact:col-span-2">
              <input
                type="text"
                value={author}
                onChange={(e) => setAuthor(e.target.value)}
                aria-label="Your name"
                placeholder="Your name (optional)"
                spellCheck={false}
                autoCorrect="off"
                autoComplete="off"
                maxLength={100}
                className="game-input min-w-0 flex-1 text-sm compact:!text-base compact:!py-2 compact:min-h-11"
              />

              <GameButton
                type="submit"
                aria-label={submitLabel}
                loading={busy}
                disabled={screenshots.checking}
                className="shrink-0 !min-h-11"
              >
                {submitLabel}
              </GameButton>
            </div>
          </fieldset>
          <p className="mt-2 text-xs leading-4 text-white/60">
            GitHub issues are public. Attachments are private to the team.
          </p>
          {failure && (
            <div ref={alert} role="alert" className="mt-2 text-xs text-red-300 break-words">
              {failure}
            </div>
          )}
        </form>
      )}
    </div>
  );
}

const TagChip: React.FC<{
  label: string;
  selected: boolean;
  onClick: () => void;
  color: string;
}> = ({ label, selected, onClick, color }) => (
  <GameButton
    emphasis={selected ? "primary" : "secondary"}
    size="sm"
    className="compact:!min-h-11"
    selected={selected}
    aria-pressed={selected}
    accent={color}
    onClick={onClick}
  >
    {label}
  </GameButton>
);

const CenteredMessage: React.FC<{ text: string }> = ({ text }) => (
  <div
    style={{
      display: "flex",
      alignItems: "center",
      justifyContent: "center",
      minHeight: "160px",
      color: "rgba(255, 255, 255, 0.75)",
      fontSize: "13px",
      textAlign: "center",
      padding: "0 20px",
    }}
  >
    {text}
  </div>
);

export default FeedbackWindow;
