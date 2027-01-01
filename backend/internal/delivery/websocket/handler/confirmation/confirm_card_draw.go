package confirmation

import (
	"context"
	"encoding/json"
	"log/slog"
	"openmars/internal/game/shared"

	confirmaction "openmars/internal/action/confirmation"
	"openmars/internal/delivery/dto"
	"openmars/internal/delivery/websocket/core"
	"openmars/internal/logger"
)

// ConfirmCardDrawHandler handles confirm card draw requests
type ConfirmCardDrawHandler struct {
	action      *confirmaction.ConfirmCardDrawAction
	broadcaster Broadcaster
	logger      *slog.Logger
}

// Broadcaster interface for explicit broadcasting
type Broadcaster interface {
	GameplayCommitted(gameID string)
	BroadcastGameState(gameID string, playerIDs []string)
}

// NewConfirmCardDrawHandler creates a new confirm card draw handler
func NewConfirmCardDrawHandler(action *confirmaction.ConfirmCardDrawAction, broadcaster Broadcaster) *ConfirmCardDrawHandler {
	return &ConfirmCardDrawHandler{
		action:      action,
		broadcaster: broadcaster,
		logger:      logger.Get(),
	}
}

// HandleMessage implements the MessageHandler interface
func (h *ConfirmCardDrawHandler) HandleMessage(ctx context.Context, connection *core.Connection, message dto.WebSocketMessage) {
	log := h.logger.With(
		slog.String("connection_id", connection.ID),
		slog.String("message_type", string(message.Type)),
	)

	log.Debug("Processing confirm card draw request")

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

	if message.Type == dto.MessageTypeActionAcknowledgeCardReceipt {
		id, _ := payloadMap["receiptId"].(string)
		if err := h.action.AcknowledgeReceipt(ctx, connection.GameID(), connection.PlayerID(), id); err != nil {
			connection.SendError(message.Type, err.Error())
			return
		}
		h.broadcaster.BroadcastGameState(connection.GameID(), []string{connection.PlayerID()})
		return
	}
	var cardsToTake []string
	if cardsInterface, ok := payloadMap["cardsToTake"].([]interface{}); ok {
		cardsToTake = make([]string, len(cardsInterface))
		for i, cardID := range cardsInterface {
			if cardIDStr, ok := cardID.(string); ok {
				cardsToTake[i] = cardIDStr
			}
		}
	}

	var cardsToBuy []string
	if cardsInterface, ok := payloadMap["cardsToBuy"].([]interface{}); ok {
		cardsToBuy = make([]string, len(cardsInterface))
		for i, cardID := range cardsInterface {
			if cardIDStr, ok := cardID.(string); ok {
				cardsToBuy[i] = cardIDStr
			}
		}
	}

	log.Debug("Parsed confirm card draw request",
		slog.Any("cards_to_take", cardsToTake),
		slog.Any("cards_to_buy", cardsToBuy))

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

	err := h.action.Execute(ctx, connection.GameID(), connection.PlayerID(), cardsToTake, cardsToBuy, paymentEnvelope.Payment)
	if err != nil {
		log.Error("Failed to execute confirm card draw action", slog.Any("error", err))
		connection.SendError(message.Type, err.Error())
		return
	}

	log.Debug("Card draw confirmed")

	h.broadcaster.GameplayCommitted(connection.GameID())
	log.Debug("Broadcasted game state to all players")

}
