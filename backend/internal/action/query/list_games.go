package query

import (
	"context"

	"openmars/internal/game"
	"openmars/internal/game/shared"
)

// ListGamesAction reads the roster and activity on the same serialized path as moves.
type ListGamesAction struct {
	gameRepo game.GameRepository
	do       func(context.Context, func()) error
}

func NewListGamesAction(repo game.GameRepository, do func(context.Context, func()) error) *ListGamesAction {
	return &ListGamesAction{gameRepo: repo, do: do}
}

// Execute visits live games on the hub. Only detached summaries may escape the callback.
func (a *ListGamesAction) Execute(ctx context.Context, status *shared.GameStatus, visit func(*game.Game)) error {
	var listErr error
	err := a.do(ctx, func() {
		games, err := a.gameRepo.List(ctx, status)
		if err != nil {
			listErr = err
			return
		}
		for _, g := range games {
			visit(g)
		}
	})
	if err != nil {
		return err
	}
	return listErr
}
