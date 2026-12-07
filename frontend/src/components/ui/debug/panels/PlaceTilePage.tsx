import { useState } from "react";
import { globalWebSocketManager } from "@/services/globalWebSocketManager";
import {
  type GameDto,
  type PlaceableTileTypeDto,
  type StartTileSelectionAdminCommand,
  AdminCommandTypeStartTileSelection,
} from "@/types/generated/api-types";
import PlayerSelector from "../PlayerSelector";
import TilePicker, { tilePickerKey } from "../TilePicker";

interface PlaceTilePageProps {
  gameState: GameDto;
  selectedPlayerId: string;
  onPlayerChange: (id: string) => void;
}

export default function PlaceTilePage({
  gameState,
  selectedPlayerId,
  onPlayerChange,
}: PlaceTilePageProps) {
  const [pending, setPending] = useState<string>();
  const [error, setError] = useState("");
  const players = [gameState.currentPlayer, ...gameState.otherPlayers].map(({ id, name }) => ({
    id,
    name,
  }));
  const select = async (tile: PlaceableTileTypeDto) => {
    if (!selectedPlayerId || pending) return;
    setPending(tilePickerKey(tile));
    setError("");
    const payload: StartTileSelectionAdminCommand = {
      playerId: selectedPlayerId,
      tileType: tile.type,
      cardId: tile.cardId,
    };
    try {
      await globalWebSocketManager.sendAdminCommand({
        commandType: AdminCommandTypeStartTileSelection,
        payload,
      });
    } catch {
      setError("Could not start placement. Select the tile again to retry.");
    } finally {
      setPending(undefined);
    }
  };
  return (
    <div className="flex flex-col gap-5">
      <PlayerSelector players={players} selectedId={selectedPlayerId} onChange={onPlayerChange} />
      {error && (
        <p role="alert" className="text-xs text-red-300">
          {error}
        </p>
      )}
      <TilePicker
        tiles={gameState.placeableTileTypes}
        disabled={!selectedPlayerId}
        pending={pending}
        onSelect={(tile) => void select(tile)}
      />
    </div>
  );
}
