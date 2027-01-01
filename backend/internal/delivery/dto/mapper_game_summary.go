package dto

import (
	"openmars/internal/game"
	"openmars/internal/game/player"
)

// ToGameSummaryDto deliberately excludes boards, chat, hands, credentials and
// the details of pending decisions, even when the game is being resumed.
func ToGameSummaryDto(g *game.Game) GameSummaryDto {
	settings := g.Settings()
	a := g.Activity()
	out := GameSummaryDto{
		ID: g.ID(), HostPlayerID: g.HostPlayerID(), Status: GameStatus(g.Status()), Generation: g.Generation(),
		Settings:   GameSummarySettingsDto{MapID: settings.MapID, GameModeID: settings.GameModeID, GameModeParameters: settings.GameModeParameters, Features: settings.Features, MaxPlayers: settings.MaxPlayers},
		HumanCount: a.Humans, OnlineCount: a.Online, BotCount: a.Bots, Activity: a.Status, StallReason: a.StallReason,
		Players: []GameSummaryPlayerDto{},
	}
	if !a.LastMove.IsZero() {
		out.LastActivityAt = a.LastMove.UnixMilli()
	}
	lobby := g.ResumeLobby()
	if lobby != nil {
		out.ResumeLobby = &ResumeSummaryDto{}
	}
	for _, p := range g.GetAllPlayers() {
		out.Players = append(out.Players, GameSummaryPlayerDto{ID: p.ID(), Name: p.Name()})
		if lobby == nil || p.HasExited() {
			continue
		}
		out.ResumeLobby.Required++
		if (p.IsBot() && p.BotStatus() == player.BotStatusReady) || (!p.IsBot() && lobby.Claimed[p.ID()] && p.IsConnected()) {
			out.ResumeLobby.Ready++
		}
	}
	return out
}
