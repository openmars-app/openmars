import React, { useEffect, useRef, useState } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { apiService } from "../../services/apiService";
import { GameDto } from "../../types/generated/api-types.ts";
import GameButton from "../ui/buttons/GameButton.tsx";
import { BrowseGameList } from "./BrowseGameList.tsx";
import { useBrowseGames } from "@/hooks/useBrowseGames.ts";
import BackButton from "../ui/buttons/BackButton.tsx";
import { MainMenuDrawerButton } from "../ui/buttons/MainMenuHamburger.tsx";
import { useLayoutMode } from "@/hooks/useLayoutMode.ts";
import { useEscapeBack } from "@/hooks/useEscapeBack.ts";
import { Z_INDEX, getZIndex } from "@/constants/zIndex.ts";
import EnterCodePopover from "../ui/popover/EnterCodePopover.tsx";
import SpectatePopover from "../ui/popover/SpectatePopover.tsx";
import JoinGamePopover from "../ui/popover/JoinGamePopover.tsx";
import { useNotifications } from "../../contexts/NotificationContext.tsx";

const UUID_V4_REGEX = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;

const JoinGamePage: React.FC = () => {
  const { isCompact } = useLayoutMode();
  const navigate = useNavigate();
  const location = useLocation();
  const { showNotification } = useNotifications();
  const { games, failed, refreshing, refresh } = useBrowseGames();
  const [mapNames, setMapNames] = useState<Record<string, string>>({});
  const [modeNames, setModeNames] = useState<Record<string, string>>({});
  const [initialCode, setInitialCode] = useState<string | undefined>(undefined);
  const [isFadedIn, setIsFadedIn] = useState(false);

  const [showEnterCodePopover, setShowEnterCodePopover] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [spectateGameId, setSpectateGameId] = useState<string | null>(null);
  const [joinGame, setJoinGame] = useState<GameDto | null>(null);
  const enterCodeButtonRef = useRef<HTMLButtonElement>(null);
  const spectateAnchor = useRef<HTMLButtonElement | null>(null);
  const joinAnchor = useRef<HTMLButtonElement | null>(null);

  useEffect(() => {
    setTimeout(() => {
      setIsFadedIn(true);
    }, 10);
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    void apiService
      .getGameOptions(controller.signal)
      .then((options) => {
        if (!controller.signal.aborted) {
          setModeNames(Object.fromEntries(options.gameModes.map((mode) => [mode.id, mode.name])));
          setMapNames(Object.fromEntries(options.availableMaps.map((map) => [map.id, map.name])));
        }
      })
      .catch(() => {});
    return () => controller.abort();
  }, []);

  useEffect(() => {
    const urlParams = new URLSearchParams(location.search);
    const codeParam = urlParams.get("code");

    if (codeParam && UUID_V4_REGEX.test(codeParam)) {
      setInitialCode(codeParam);
      setShowEnterCodePopover(true);
    }
  }, [location.search]);

  const handleBackToHome = () => {
    navigate("/");
  };
  useEscapeBack(handleBackToHome);

  const handleGameValidated = (game: GameDto) => {
    setShowEnterCodePopover(false);
    if (game.resumeLobby) {
      navigate(`/resume/${game.id}`);
      return;
    }
    joinAnchor.current = enterCodeButtonRef.current;
    setJoinGame(game);
  };

  const handleJoinGame = async (id: string, anchor: HTMLButtonElement) => {
    try {
      const existingGame = await apiService.getGame(id);
      if (!existingGame || existingGame.status === "completed") {
        showNotification({ message: "Game is no longer available", type: "info" });
        void refresh();
        return;
      }
      if (existingGame.resumeLobby) {
        navigate(`/resume/${existingGame.id}`);
        return;
      }
      if (existingGame.status === "active") {
        navigate(`/game/${existingGame.id}`);
        return;
      }
      joinAnchor.current = anchor;
      setJoinGame(existingGame);
    } catch {
      showNotification({ message: "Could not load the game. Try again.", type: "error" });
    }
  };

  const searchField = (
    <div className="relative flex-1 min-w-[180px] max-[640px]:basis-full">
      <svg
        xmlns="http://www.w3.org/2000/svg"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth={2}
        strokeLinecap="round"
        strokeLinejoin="round"
        className="w-4 h-4 absolute left-3 top-1/2 -translate-y-1/2 text-white/40 pointer-events-none"
        style={{ zIndex: getZIndex("LOCAL", 10) }}
      >
        <circle cx="11" cy="11" r="8" />
        <path d="M21 21l-4.35-4.35" />
      </svg>
      <input
        type="text"
        value={searchQuery}
        onChange={(e) => setSearchQuery(e.target.value)}
        aria-label="Search games"
        placeholder="Search by player name"
        spellCheck={false}
        autoComplete="off"
        className="w-full bg-space-black-darker/80 border border-white/20 rounded-none py-2 pl-10 pr-3 text-white text-sm compact:text-base compact:min-h-11 outline-none placeholder:text-white/40 focus:border-white/40 transition-colors backdrop-blur-space"
      />
    </div>
  );

  const refreshIcon = (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={2}
      strokeLinecap="round"
      strokeLinejoin="round"
      className="w-5 h-5"
    >
      <path d="M21 12a9 9 0 1 1-6.22-8.56" />
      <polyline points="21 3 21 9 15 9" />
    </svg>
  );

  const warning = failed && (
    <p
      role="status"
      className="text-sm text-amber-200/90 pb-3 compact:pb-2 compact:px-3 compact:text-xs"
    >
      {games
        ? "Refresh failed. Showing the last available games."
        : "Could not load games. Try refreshing."}
    </p>
  );

  const gameList = (
    <>
      {!games && !failed && (
        <div className="text-white/50 text-sm text-center py-8">Loading games...</div>
      )}
      {games && (
        <BrowseGameList
          games={games}
          search={searchQuery}
          mapNames={mapNames}
          modeNames={modeNames}
          onJoin={(id, anchor) => void handleJoinGame(id, anchor)}
          onSpectate={(id, anchor) => {
            spectateAnchor.current = anchor;
            setSpectateGameId(id);
          }}
        />
      )}
    </>
  );

  const desktopView = (
    <div className="menu-shell relative" style={{ zIndex: Z_INDEX.UI_BASE }}>
      <div
        className="menu-chrome-top-left menu-chrome-back"
        style={{ zIndex: Z_INDEX.TOP_MENU_BAR }}
      >
        <BackButton onClick={handleBackToHome} />
      </div>
      <div className="w-full">
        <div className="text-left">
          <h1 className="menu-title">Browse games</h1>

          <div className="game-panel p-5 sm:p-8">
            <div className="flex flex-wrap items-center gap-3 mb-6 max-[640px]:gap-2">
              {searchField}
              <GameButton
                as="link"
                to="/create"
                className="mr-auto max-[640px]:mr-0 max-[640px]:flex-1 max-[640px]:min-h-11 max-[640px]:px-2"
              >
                Create game
              </GameButton>
              <GameButton
                ref={enterCodeButtonRef}
                emphasis="secondary"
                size="sm"
                onClick={() => setShowEnterCodePopover(true)}
                className="shrink-0 max-[640px]:flex-1 max-[640px]:min-h-11 max-[640px]:px-2"
              >
                Join with code
              </GameButton>
              <GameButton
                emphasis="secondary"
                size="sm"
                aria-label="Refresh games"
                onClick={() => void refresh()}
                disabled={refreshing}
                className={`shrink-0 p-2 transition-opacity duration-300 max-[640px]:min-h-11 max-[640px]:min-w-11 compact:min-h-11 compact:min-w-11${refreshing ? " opacity-40" : ""}`}
              >
                {refreshIcon}
              </GameButton>
            </div>

            <div className="flex flex-col h-[clamp(240px,100dvh-24rem,38rem)] max-[640px]:h-auto [@media(max-height:500px)]:h-auto">
              {warning}
              <div className="min-h-0 flex-auto overflow-y-auto max-[640px]:overflow-visible [@media(max-height:500px)]:overflow-visible">
                {gameList}
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );

  const compactView = (
    <div
      data-testid="mobile-browse-games"
      className="fixed inset-0 flex flex-col bg-[rgba(3,3,4,0.98)]"
      style={{
        zIndex: Z_INDEX.MENU_DROPDOWN,
        paddingTop: "var(--safe-top)",
        paddingRight: "var(--safe-right)",
        paddingBottom: "var(--safe-bottom)",
        paddingLeft: "var(--safe-left)",
      }}
    >
      <header className="shrink-0 h-11 flex items-center gap-1 pr-2 border-b border-white/15">
        <h1 className="sr-only">Browse games</h1>
        <MainMenuDrawerButton />
        <BackButton onClick={handleBackToHome} />
        <div className="flex-1" />
        <GameButton
          emphasis="secondary"
          size="sm"
          aria-label="Refresh games"
          onClick={() => void refresh()}
          disabled={refreshing}
          className={`shrink-0 !p-0 min-h-11 min-w-11 justify-center transition-opacity duration-300${refreshing ? " opacity-40" : ""}`}
        >
          {refreshIcon}
        </GameButton>
        <GameButton
          ref={enterCodeButtonRef}
          emphasis="secondary"
          size="sm"
          onClick={() => setShowEnterCodePopover(true)}
          className="shrink-0 min-h-11 whitespace-nowrap"
        >
          <span className="portrait:hidden">Join with code</span>
          <span className="hidden portrait:inline">Code</span>
        </GameButton>
        <GameButton
          as="link"
          to="/create"
          size="sm"
          className="shrink-0 ml-1 !min-h-9 whitespace-nowrap"
        >
          <span className="portrait:hidden">Create game</span>
          <span className="hidden portrait:inline">Create</span>
        </GameButton>
      </header>
      <div className="shrink-0 px-3 pt-3 pb-2">{searchField}</div>
      {warning}
      <div className="flex-1 min-h-0 overflow-y-auto overscroll-contain px-3 pb-3">{gameList}</div>
    </div>
  );

  return (
    <div
      className={`text-white transition-opacity duration-200 ${isFadedIn ? "opacity-100" : "opacity-0"}`}
    >
      {isCompact ? compactView : desktopView}

      {joinGame && (
        <JoinGamePopover
          isVisible={!!joinGame}
          onClose={() => setJoinGame(null)}
          game={joinGame}
          anchorRef={joinAnchor}
        />
      )}

      <EnterCodePopover
        isVisible={showEnterCodePopover}
        onClose={() => setShowEnterCodePopover(false)}
        onGameValidated={handleGameValidated}
        initialCode={initialCode}
        anchorRef={enterCodeButtonRef}
      />

      {spectateGameId && (
        <SpectatePopover
          isVisible={!!spectateGameId}
          onClose={() => setSpectateGameId(null)}
          gameId={spectateGameId}
          anchorRef={spectateAnchor}
        />
      )}
    </div>
  );
};

export default JoinGamePage;
