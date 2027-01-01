package turn_management

import (
	"context"
	"encoding/json"
	"log/slog"
	"openmars/internal/game/shared"

	turnaction "openmars/internal/action/turn_management"
	"openmars/internal/delivery/dto"
	"openmars/internal/delivery/websocket/core"
	"openmars/internal/logger"
)

// Broadcaster interface for explicit broadcasting
type Broadcaster interface {
	GameplayCommitted(gameID string)
	BroadcastGameState(gameID string, playerIDs []string)
}

// SelectStartingChoicesHandler handles combined starting selection requests
type SelectStartingChoicesHandler struct {
	action      *turnaction.SelectStartingChoicesAction
	broadcaster Broadcaster
	logger      *slog.Logger
}

// NewSelectStartingChoicesHandler creates a new select starting choices handler
func NewSelectStartingChoicesHandler(action *turnaction.SelectStartingChoicesAction, broadcaster Broadcaster) *SelectStartingChoicesHandler {
	return &SelectStartingChoicesHandler{
		action:      action,
		broadcaster: broadcaster,
		logger:      logger.Get(),
	}
}

// HandleMessage implements the MessageHandler interface
func (h *SelectStartingChoicesHandler) HandleMessage(ctx context.Context, connection *core.Connection, message dto.WebSocketMessage) {
	log := h.logger.With(
		slog.String("connection_id", connection.ID),
		slog.String("message_type", string(message.Type)),
	)

	log.Debug("Processing select starting choices request")

	if connection.GameID() == "" || connection.PlayerID() == "" {
		log.Error("Missing connection context")
		connection.SendError(message.Type, "Not connected to a game")
		return
	}

	payloadMap, ok := message.Payload.(map[string]interface{})
	if !ok {
		log.Error("Invalid payload format")
		connection.SendError(message.Type, "Invalid payload format")
		return
	}

	corporationID, _ := payloadMap["corporationId"].(string)
	if corporationID == "" {
		log.Error("Missing corporationId")
		connection.SendError(message.Type, "Missing corporationId")
		return
	}

	var preludeIDs []string
	if preludeIDsInterface, ok := payloadMap["preludeIds"].([]interface{}); ok {
		preludeIDs = make([]string, len(preludeIDsInterface))
		for i, preludeID := range preludeIDsInterface {
			if preludeIDStr, ok := preludeID.(string); ok {
				preludeIDs[i] = preludeIDStr
			}
		}
	}

	var cardIDs []string
	if cardIDsInterface, ok := payloadMap["cardIds"].([]interface{}); ok {
		cardIDs = make([]string, len(cardIDsInterface))
		for i, cardID := range cardIDsInterface {
			if cardIDStr, ok := cardID.(string); ok {
				cardIDs[i] = cardIDStr
			}
		}
	}

	log.Debug("Parsed select starting choices request",
		slog.String("corporation_id", corporationID),
		slog.Any("prelude_ids", preludeIDs),
		slog.Any("card_ids", cardIDs))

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

	err := h.action.Execute(ctx, connection.GameID(), connection.PlayerID(), corporationID, preludeIDs, cardIDs, paymentEnvelope.Payment)
	if err != nil {
		log.Error("Failed to execute select starting choices action", slog.Any("error", err))
		connection.SendError(message.Type, err.Error())
		return
	}

	log.Debug("Starting choices selected")

	h.broadcaster.GameplayCommitted(connection.GameID())

}
