import { useEffect, useMemo, useState } from "react";
import type { GameSummaryDto } from "@/types/generated/api-types.ts";
import GameButton from "../ui/buttons/GameButton.tsx";

const sections = {
  lobby: "Open lobbies",
  resume: "Resume games",
  playing: "Playing now",
  stalled: "Stalled",
  inactive: "Inactive",
  dormant: "Dormant",
} as const;

type Section = keyof typeof sections;

const activityLabels = {
  live: ["Live", "text-emerald-300"],
  recent: ["Recently active", "text-emerald-200/75"],
  idle: ["Idle", "text-amber-200"],
  stalled: ["Stalled", "text-orange-300"],
  inactive: ["Inactive", "text-white/65"],
  dormant: ["Dormant", "text-white/60"],
} as const;

function sectionFor(game: GameSummaryDto): Section {
  if (game.resumeLobby) {
    return "resume";
  }
  if (game.status === "lobby") {
    return "lobby";
  }
  switch (game.activity) {
    case "stalled":
    case "inactive":
    case "dormant":
      return game.activity;
    default:
      return "playing";
  }
}

function full(game: GameSummaryDto) {
  return game.players.length >= game.settings.maxPlayers;
}

function groupGames(games: GameSummaryDto[], query: string) {
  const groups = new Map<Section, GameSummaryDto[]>();
  for (const game of games) {
    if (query && !game.players.some((player) => player.name.toLowerCase().includes(query))) {
      continue;
    }
    const key = sectionFor(game);
    const group = groups.get(key) ?? [];
    group.push(game);
    groups.set(key, group);
  }
  for (const [section, group] of groups) {
    group.sort((a, b) => {
      const order =
        section === "lobby"
          ? Number(full(a)) - Number(full(b))
          : (b.lastActivityAt ?? 0) - (a.lastActivityAt ?? 0);
      return order || a.id.localeCompare(b.id);
    });
  }
  return groups;
}

function displayName(id: string) {
  return id.replace(/[-_]+/g, " ").replace(/\b\w/g, (letter) => letter.toUpperCase());
}

function timeAgo(at: number, now: number) {
  const seconds = Math.max(0, Math.floor((now - at) / 1000));
  if (seconds < 60) {
    return `${seconds}s ago`;
  }
  if (seconds < 3600) {
    return `${Math.floor(seconds / 60)}m ago`;
  }
  if (seconds < 86400) {
    return `${Math.floor(seconds / 3600)}h ago`;
  }
  return `${Math.floor(seconds / 86400)}d ago`;
}

interface ListProps {
  games: GameSummaryDto[];
  search: string;
  mapNames: Record<string, string>;
  modeNames: Record<string, string>;
  onJoin: (id: string, anchor: HTMLButtonElement) => void;
  onSpectate: (id: string, anchor: HTMLButtonElement) => void;
}

type RowProps = Omit<ListProps, "games" | "search"> & { game: GameSummaryDto; now: number };

function GameRow({ game, now, mapNames, modeNames, onJoin, onSpectate }: RowProps) {
  const { settings, players, resumeLobby, activity, humanCount, botCount } = game;
  const host = players.find((player) => player.id === game.hostPlayerId);
  const isLobby = game.status === "lobby" && !resumeLobby;
  const map = mapNames[settings.mapId] ?? displayName(settings.mapId);
  const mode = modeNames[settings.gameModeId] ?? displayName(settings.gameModeId);
  const features = (settings.features ?? []).map(displayName);
  const status = activity && activityLabels[activity];
  const botLabel = botCount === 1 ? "1 bot" : `${botCount} bots`;

  return (
    <article
      aria-label={host?.name ?? "Unclaimed game"}
      className="grid text-left items-center grid-cols-[minmax(0,1fr)_8.5rem_11rem_12.5rem] gap-x-4 gap-y-2 py-4 border-b border-white/10 last:border-b-0 compact:py-2 max-[900px]:grid-cols-[minmax(0,1fr)_7rem_11rem_10rem] max-[900px]:gap-x-2 max-[680px]:grid-cols-[minmax(0,1fr)_auto] max-[680px]:gap-y-1"
    >
      <div className="min-w-0">
        <h3 className="text-[15px] font-medium truncate text-white compact:text-sm">
          {host?.name ?? "Unclaimed game"}
        </h3>
        <div className="flex flex-wrap gap-x-3 text-xs text-white/65 mt-1">
          <span className="text-white/75">{map}</span>
          <span>{mode}</span>
          {features.length > 0 && <span>{features.join(", ")}</span>}
        </div>
      </div>
      <div className="flex flex-col gap-1 text-[13px] max-[680px]:row-start-2 max-[680px]:col-start-1 max-[680px]:flex-row max-[680px]:flex-wrap max-[680px]:gap-x-3">
        {isLobby && (
          <span>
            {players.length}/{settings.maxPlayers} players
          </span>
        )}
        {resumeLobby && (
          <span>
            {resumeLobby.ready}/{resumeLobby.required} ready
          </span>
        )}
        {!isLobby && !resumeLobby && <span>Generation {game.generation}</span>}
        <span className="flex flex-wrap gap-x-2 text-white/60 text-xs">
          {humanCount > 0 && (
            <span>
              {game.onlineCount} of {humanCount} online
            </span>
          )}
          {humanCount === 0 && botCount > 0 && "Bots only"}
          {botCount > 0 && <span className="whitespace-nowrap">{botLabel}</span>}
        </span>
      </div>
      <div className="flex flex-col gap-1 text-right max-[680px]:max-w-40 max-[680px]:row-start-1 max-[680px]:col-start-2">
        {status && (
          <span
            className={`font-orbitron font-semibold text-[11px] uppercase tracking-wider ${status[1]}`}
          >
            {status[0]}
          </span>
        )}
        {game.lastActivityAt != null && (
          <span className="text-white/65 text-xs tabular-nums">
            Last move {timeAgo(game.lastActivityAt, now)}
          </span>
        )}
        {game.stallReason && (
          <span className="text-orange-200/80 text-xs">
            {game.stallReason === "offline"
              ? "All players offline"
              : "Waiting for disconnected player"}
          </span>
        )}
      </div>
      <div className="flex items-center justify-end gap-2">
        {!resumeLobby && (
          <GameButton
            emphasis="secondary"
            size="sm"
            className="compact:min-h-11"
            onClick={(event) => onSpectate(game.id, event.currentTarget)}
          >
            Spectate
          </GameButton>
        )}
        {(resumeLobby || isLobby) && (
          <GameButton
            size="sm"
            className="compact:min-h-11"
            disabled={isLobby && full(game)}
            onClick={(event) => onJoin(game.id, event.currentTarget)}
          >
            {isLobby && full(game) ? "Full" : "Join"}
          </GameButton>
        )}
      </div>
    </article>
  );
}

export function BrowseGameList({ games, search, ...rowProps }: ListProps) {
  const [expanded, setExpanded] = useState({ inactive: false, dormant: false });
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = window.setInterval(() => {
      if (!document.hidden) {
        setNow(Date.now());
      }
    }, 1000);
    return () => window.clearInterval(timer);
  }, []);
  const query = search.trim().toLowerCase();
  const groups = useMemo(() => groupGames(games, query), [games, query]);
  if (!groups.size) {
    return (
      <p className="text-white/60 py-8 text-center">
        {query ? "No matching games." : "No public games yet."}
      </p>
    );
  }
  return (
    <div className="flex flex-col gap-3 compact:gap-2">
      {(Object.keys(sections) as Section[]).map((key) => {
        const rows = groups.get(key);
        if (!rows) {
          return null;
        }
        const collapsible = !query && (key === "inactive" || key === "dormant");
        const visible = !collapsible || expanded[key];
        const heading = (
          <>
            {sections[key]}
            <span className="h-px flex-1 bg-white/15" />
          </>
        );
        return (
          <section key={key} aria-label={sections[key]}>
            <h2 className="flex items-center gap-3 text-white/80 font-orbitron font-semibold text-[12px] uppercase tracking-widest">
              {collapsible ? (
                <button
                  type="button"
                  className="flex w-full items-center gap-3 cursor-pointer min-h-11 uppercase tracking-widest hover:text-white"
                  aria-expanded={visible}
                  aria-label={`${visible ? "Hide" : "Show"} ${sections[key].toLowerCase()} games`}
                  onClick={() => setExpanded((prev) => ({ ...prev, [key]: !prev[key] }))}
                >
                  <svg
                    aria-hidden="true"
                    viewBox="0 0 16 16"
                    className={`size-3.5 ${visible ? "rotate-90" : ""}`}
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="2"
                  >
                    <path d="m5 2 6 6-6 6" />
                  </svg>
                  {heading}
                </button>
              ) : (
                heading
              )}
            </h2>
            {visible &&
              rows.map((game) => <GameRow key={game.id} game={game} now={now} {...rowProps} />)}
          </section>
        );
      })}
    </div>
  );
}
