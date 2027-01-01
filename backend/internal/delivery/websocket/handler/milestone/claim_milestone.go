package milestone

import (
	"context"
	"encoding/json"
	"log/slog"
	"openmars/internal/game/shared"

	milestoneaction "openmars/internal/action/milestone"
	"openmars/internal/delivery/dto"
	"openmars/internal/delivery/websocket/core"
	"openmars/internal/logger"
)

// Broadcaster defines the interface for broadcasting game state
type Broadcaster interface {
	GameplayCommitted(gameID string)
}

// ClaimMilestoneHandler handles claim milestone requests
type ClaimMilestoneHandler struct {
	action      *milestoneaction.ClaimMilestoneAction
	broadcaster Broadcaster
	logger      *slog.Logger
}

// NewClaimMilestoneHandler creates a new claim milestone handler
func NewClaimMilestoneHandler(action *milestoneaction.ClaimMilestoneAction, broadcaster Broadcaster) *ClaimMilestoneHandler {
	return &ClaimMilestoneHandler{
		action:      action,
		broadcaster: broadcaster,
		logger:      logger.Get(),
	}
}

// ClaimMilestonePayload represents the expected payload for claiming a milestone
type ClaimMilestonePayload struct {
	MilestoneType string `json:"milestoneType"`
}

// HandleMessage implements the MessageHandler interface
func (h *ClaimMilestoneHandler) HandleMessage(ctx context.Context, connection *core.Connection, message dto.WebSocketMessage) {
	log := h.logger.With(
		slog.String("connection_id", connection.ID),
		slog.String("message_type", string(message.Type)),
	)

	log.Debug("Processing claim milestone request")

	if connection.GameID() == "" || connection.PlayerID() == "" {
		log.Error("Missing connection context")
		connection.SendError(message.Type, "Not connected to a game")
		return
	}

	payloadBytes, err := json.Marshal(message.Payload)
	if err != nil {
		log.Error("Failed to marshal payload", slog.Any("error", err))
		connection.SendError(message.Type, "Invalid payload format")
		return
	}

	var payload ClaimMilestonePayload
	if err := json.Unmarshal(payloadBytes, &payload); err != nil {
		log.Error("Failed to unmarshal payload", slog.Any("error", err))
		connection.SendError(message.Type, "Invalid payload format")
		return
	}

	if payload.MilestoneType == "" {
		log.Error("Missing milestone type in payload")
		connection.SendError(message.Type, "Milestone type is required")
		return
	}

	var paymentEnvelope struct {
		Payment shared.Payment `json:"payment"`
	}
	paymentBytes, paymentErr := json.Marshal(message.Payload)
	if paymentErr != nil {
		connection.SendError(message.Type, "Invalid payment")
		return
	}
	if paymentErr = json.Unmarshal(paymentBytes, &paymentEnvelope); paymentErr != nil {
		connection.SendError(message.Type, "Invalid payment")
		return
	}

	err = h.action.Execute(ctx, connection.GameID(), connection.PlayerID(), payload.MilestoneType, paymentEnvelope.Payment)
	if err != nil {
		log.Error("Failed to execute claim milestone action", slog.Any("error", err))
		connection.SendError(message.Type, err.Error())
		return
	}

	log.Debug("Milestone claimed",
		slog.String("milestone_type", payload.MilestoneType))

	h.broadcaster.GameplayCommitted(connection.GameID())
	log.Debug("Broadcasted game state to all players")

}
