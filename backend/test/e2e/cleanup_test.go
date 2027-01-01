package e2e_test

import (
	"context"
	"net/http"
	"sync/atomic"
	"testing"
	"time"

	"openmars/internal/delivery/dto"
	"openmars/internal/service/bot"
	"openmars/test/e2e/harness"
	"openmars/test/testutil"
)

func cleanupServer(t *testing.T, opts ...harness.Option) (*harness.Server, func(time.Duration)) {
	t.Helper()
	var elapsed atomic.Int64
	opts = append(opts, harness.WithActivityClock(func() time.Time {
		return time.Unix(0, elapsed.Load())
	}))
	srv := harness.Start(t, opts...)
	return srv, func(age time.Duration) { elapsed.Store(int64(age)) }
}

// Let the greeting finish, then keep the bot's first turn in flight until cleanup.
type waitingBot struct {
	started chan context.Context
}

func (b waitingBot) Run(ctx context.Context, inv bot.Invocation) (bot.Result, error) {
	if inv.MCP == nil {
		return bot.Result{}, nil
	}
	select {
	case b.started <- ctx:
		<-ctx.Done()
	case <-ctx.Done():
	}
	return bot.Result{}, ctx.Err()
}

func TestCleanupStopsPendingBot(t *testing.T) {
	t.Parallel()
	runner := waitingBot{started: make(chan context.Context)}
	srv, setTime := cleanupServer(t, harness.WithBotRunner(runner))
	g := srv.Lobby(t, nil, "Host")
	host := g.Host()
	host.Send(t, dto.MessageTypeUpdateGameSettings, map[string]any{"claudeOAuthToken": "fake-runner"})
	host.Send(t, dto.MessageTypeAddBot, map[string]any{})
	host.AwaitState(t, "bot ready", func(state dto.GameDto) bool {
		return len(state.OtherPlayers) == 1 && state.OtherPlayers[0].BotStatus == "ready"
	})
	host.Send(t, dto.MessageTypeActionStartGame, map[string]any{})
	select {
	case turn := <-runner.started:
		srv.CloseAndWait(t, host)
		setTime(7 * 24 * time.Hour)
		srv.MaintainGames(t)
		testutil.AssertEqual(t, context.Canceled, turn.Err(), "cleanup cancels the bot turn")
		testutil.AssertEqual(t, http.StatusNotFound, srv.Request(t, http.MethodGet, "/api/v1/games/"+g.ID, nil, nil), "expired bot game")
	case <-time.After(harness.Timeout()):
		t.Fatal("bot never started a turn")
	}
}

func checkGameData(t *testing.T, srv *harness.Server, id string, want int) {
	t.Helper()
	for _, suffix := range []string{"", "/history", "/logs"} {
		path := "/api/v1/games/" + id + suffix
		testutil.AssertEqual(t, want, srv.Request(t, http.MethodGet, path, nil, nil), path)
	}
}

func TestCleanupDormantOnlyWhenEveryoneIsOffline(t *testing.T) {
	t.Parallel()
	srv, setTime := cleanupServer(t)
	g := srv.Play(t, nil, "Alice", "Bob")
	g.Ready(t).StandardProject(t, "power-plant")
	lobby := srv.Lobby(t, nil, "Carol")
	for _, c := range g.Players {
		srv.CloseAndWait(t, c)
	}

	const week = 7 * 24 * time.Hour
	setTime(week - time.Millisecond)
	srv.MaintainGames(t)
	checkGameData(t, srv, g.ID, http.StatusOK)
	phone := srv.Dial(t, "phone")
	phone.Rejoin(t, g.ID, g.Host().PlayerID(), g.Host().Name)
	setTime(week)
	srv.MaintainGames(t)
	checkGameData(t, srv, g.ID, http.StatusOK)

	watcher := srv.Dial(t, "watcher")
	watcher.Spectate(t, g.ID, "watcher")
	srv.CloseAndWait(t, phone)
	srv.MaintainGames(t)
	checkGameData(t, srv, g.ID, http.StatusOK)
	srv.CloseAndWait(t, watcher)
	srv.MaintainGames(t)
	checkGameData(t, srv, g.ID, http.StatusNotFound)
	srv.MaintainGames(t)
	var list dto.ListGamesResponse
	srv.Request(t, http.MethodGet, "/api/v1/games", nil, &list)
	testutil.AssertEqual(t, 1, len(list.Games), "only the unrelated lobby remains")
	testutil.AssertEqual(t, lobby.ID, list.Games[0].ID, "lobby preserved")
}

func TestCleanupCompletedFromFinalScoring(t *testing.T) {
	t.Parallel()
	srv, setTime := cleanupServer(t)
	g := srv.Play(t, harness.DevMode, "Alice", "Bob")
	g.Ready(t).StandardProject(t, "power-plant")
	setTime(48 * time.Hour)
	g.Host().Admin(t, dto.AdminCommandTypeSetGlobalParams, map[string]any{"globalParameters": map[string]any{
		"temperature": 8, "oxygen": 14, "oceans": 9, "venus": 0,
	}})
	g.PassAll(t)
	g.ConfirmProduction(t)
	g.PassAll(t)
	for _, c := range g.Players {
		c.AwaitState(t, "final scores", func(state dto.GameDto) bool { return state.Status == dto.GameStatusCompleted })
	}
	setTime(72*time.Hour - time.Millisecond)
	srv.CloseAndWait(t, g.Players[1])
	srv.MaintainGames(t)
	checkGameData(t, srv, g.ID, http.StatusOK)
	setTime(72 * time.Hour)
	srv.MaintainGames(t)
	g.Host().Await(t, dto.MessageTypeGameEnded, nil)
	g.Host().AwaitClosed(t)
	checkGameData(t, srv, g.ID, http.StatusNotFound)
}
