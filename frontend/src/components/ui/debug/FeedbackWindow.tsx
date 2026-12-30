import FloatingWindow from "./FloatingWindow.tsx";
import GameButton from "@/components/ui/buttons/GameButton.tsx";
import React, { useEffect, useState } from "react";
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
const WINDOW_WIDTH = 400;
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
    height: 480,
    defaultPosition:
      typeof window !== "undefined"
        ? { x: Math.max(20, window.innerWidth / 2 - WINDOW_WIDTH / 2), y: 80 }
        : undefined,
    excludeSelectors: EXCLUDE_SELECTORS,
    isVisible,
  });

  const { getZIndex } = useWindowManager();

  if (!isVisible) return null;
  return (
    <FloatingWindow
      title="Feedback"
      onClose={onClose}
      onMouseDown={handleMouseDown}
      style={{
        top: position.y,
        left: position.x,
        width: WINDOW_WIDTH,
        maxHeight: "calc(100dvh - 100px)",
        zIndex: getZIndex(WINDOW_ID),
      }}
    >
      <FeedbackForm gameState={gameState} />
    </FloatingWindow>
  );
};

export function FeedbackForm({ gameState }: { gameState: GameDto | null }) {
  const { isCompact } = useLayoutMode();
  const [title, setTitle] = useState("");
  const [description, setDescription] = useState("");
  const [author, setAuthor] = useState("");
  const [tags, setTags] = useState<FeedbackTag[]>([]);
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
    if (report?.status !== "processing") return;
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

  const handleSubmit = async () => {
    if (title.trim().length === 0 || status.state !== "available") {
      return;
    }

    setErrorMessage(null);

    try {
      setIsSubmitting(true);

      const result = await apiService.submitFeedback({
        title: title.trim(),
        description: description.trim(),
        tags,
        author: author.trim() || gameState?.currentPlayer?.name,
        gameState: gameState ?? undefined,
      });

      setReport(result);
    } catch (err) {
      setErrorMessage(err instanceof Error ? err.message : "Failed to submit feedback");
    } finally {
      setIsSubmitting(false);
    }
  };

  const isProcessing = report !== null && report.status === "processing";
  const isCompleted = report !== null && report.status === "completed";
  const isFailed = report !== null && report.status === "failed";
  const showForm = status.state === "available" && !report && !isSubmitting;
  const canSubmit = showForm && title.trim().length > 0;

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

      {(isSubmitting || isProcessing) && (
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
          <svg width="48" height="48" viewBox="0 0 48 48" fill="none">
            <circle
              cx="24"
              cy="24"
              r="22"
              stroke="rgba(255, 255, 255, 0.15)"
              strokeWidth="2.5"
              fill="none"
            />
            <circle
              cx="24"
              cy="24"
              r="22"
              stroke={ACCENT}
              strokeWidth="2.5"
              fill="none"
              strokeLinecap="round"
              strokeDasharray="100 38"
            >
              <animateTransform
                attributeName="transform"
                type="rotate"
                from="0 24 24"
                to="360 24 24"
                dur="1s"
                repeatCount="indefinite"
              />
            </circle>
          </svg>

          <span
            style={{
              color: "rgba(255, 255, 255, 0.6)",
              fontSize: "13px",
              textAlign: "center",
            }}
          >
            {report?.statusMessage || "Submitting..."}
          </span>
        </div>
      )}

      {isCompleted && (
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
              {report.issueUrl}
            </a>
          )}
        </div>
      )}

      {isFailed && (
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
          <svg width="48" height="48" viewBox="0 0 48 48" fill="none">
            <circle cx="24" cy="24" r="22" stroke="#f87171" strokeWidth="2.5" fill="none" />
            <path
              d="M16 16L32 32M32 16L16 32"
              stroke="#f87171"
              strokeWidth="2.5"
              strokeLinecap="round"
              fill="none"
            />
          </svg>

          <span
            style={{
              color: "#f87171",
              fontSize: "13px",
              textAlign: "center",
            }}
          >
            {report.statusMessage}
          </span>
        </div>
      )}

      {showForm && (
        <form
          noValidate
          className="flex flex-col gap-2.5 compact:gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            void handleSubmit();
          }}
        >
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
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            aria-label="Title"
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
            className="game-input w-full resize-y min-h-[100px] text-sm compact:!text-base compact:!py-2 compact:min-h-20"
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            aria-label="Description"
            placeholder="What happened? What did you expect?"
            spellCheck={true}
            autoCorrect="off"
            autoComplete="off"
            maxLength={30000}
          />

          <div className="flex flex-col gap-2.5 compact:flex-row compact:gap-2">
            <input
              type="text"
              value={author}
              onChange={(e) => setAuthor(e.target.value)}
              aria-label="Your name"
              placeholder={`Your name${gameState?.currentPlayer?.name ? ` (default: ${gameState.currentPlayer.name})` : " (optional)"}`}
              spellCheck={false}
              autoCorrect="off"
              autoComplete="off"
              maxLength={100}
              className="game-input w-full text-sm compact:!text-base compact:!py-2 compact:min-h-11"
            />

            <GameButton
              type="submit"
              disabled={!canSubmit}
              className="w-full compact:w-auto compact:shrink-0 compact:!min-h-11"
            >
              {gameState ? "Submit" : "Submit report"}
            </GameButton>
          </div>

          {errorMessage && (
            <div role="alert" className="text-xs text-red-300 break-words">
              {errorMessage}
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
