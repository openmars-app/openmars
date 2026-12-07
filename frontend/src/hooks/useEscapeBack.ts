import { useEffect, useRef } from "react";
import { isPreviewEvent } from "@/contexts/OverlayEnvironment";
import { hasBackDismissLayers } from "@/hooks/useBackDismiss";

/**
 * Lets Escape step back out of a page, as its Back button does. Anything layered on top of the
 * page (a modal, popover, select or card inspection) takes Escape first and the page stays put.
 */
export function useEscapeBack(onBack: () => void) {
  const onBackRef = useRef(onBack);
  onBackRef.current = onBack;

  useEffect(() => {
    // Listening on window lets every document-level overlay handler run, and claim the key, first.
    const handleKeyDown = (event: KeyboardEvent) => {
      if (
        event.key !== "Escape" ||
        event.defaultPrevented ||
        event.repeat ||
        isPreviewEvent(event) ||
        hasBackDismissLayers()
      ) {
        return;
      }
      event.preventDefault();
      onBackRef.current();
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, []);
}
