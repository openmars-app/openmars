import { useCallback, useEffect, useRef, useState } from "react";
import { apiService } from "@/services/apiService.ts";
import type { GameSummaryDto } from "@/types/generated/api-types.ts";

export function useBrowseGames() {
  const [games, setGames] = useState<GameSummaryDto[]>();
  const [failed, setFailed] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const request = useRef<AbortController | null>(null);

  const refresh = useCallback(async (background = false) => {
    if (request.current || document.hidden) {
      return;
    }
    const controller = new AbortController();
    request.current = controller;
    if (!background) {
      setRefreshing(true);
    }
    try {
      const results = await apiService.listGames(
        AbortSignal.any([controller.signal, AbortSignal.timeout(15_000)]),
      );
      if (!controller.signal.aborted) {
        setGames(results.filter((game) => game.resumeLobby || game.status !== "completed"));
        setFailed(false);
      }
    } catch {
      if (!controller.signal.aborted) {
        setFailed(true);
      }
    } finally {
      if (request.current === controller) {
        request.current = null;
        setRefreshing(false);
      }
    }
  }, []);

  useEffect(() => {
    const cancel = () => {
      request.current?.abort();
      request.current = null;
    };
    const onVisibilityChange = () => {
      if (document.hidden) {
        cancel();
      } else {
        void refresh(true);
      }
    };
    void refresh();
    const timer = window.setInterval(() => void refresh(true), 30_000);
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      cancel();
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [refresh]);

  return { games, failed, refreshing, refresh };
}
