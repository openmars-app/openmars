package e2e_test

import (
	"net/http"
	"sync/atomic"
	"testing"
	"time"

	"openmars/internal/delivery/dto"
	"openmars/test/e2e/harness"
	"openmars/test/testutil"
)

func TestBrowseActivity(t *testing.T) {
	t.Parallel()
	start := time.Date(2026, 1, 1, 12, 0, 0, 0, time.UTC)
	var elapsed atomic.Int64
	var lastMove time.Duration
	srv := harness.Start(t, harness.WithActivityClock(func() time.Time { return start.Add(time.Duration(elapsed.Load())) }))
	g := srv.Play(t, nil, "Alice", "Bob")
	current := g.Ready(t)
	other := g.Others(current)[0]
	check := func(age time.Duration, want, reason string, online int) {
		t.Helper()
		elapsed.Store(int64(lastMove + age))
		var list dto.ListGamesResponse
		status := srv.Request(t, http.MethodGet, "/api/v1/games?status=active", nil, &list)
		testutil.AssertEqual(t, http.StatusOK, status, "list")
		testutil.AssertEqual(t, 1, len(list.Games), "active game")
		game := list.Games[0]
		testutil.AssertEqual(t, want, game.Activity, "activity")
		testutil.AssertEqual(t, reason, game.StallReason, "reason")
		testutil.AssertEqual(t, online, game.OnlineCount, "online")
		testutil.AssertEqual(t, 2, game.HumanCount, "humans")
		testutil.AssertEqual(t, start.Add(lastMove).UnixMilli(), game.LastActivityAt, "last move")
	}
	check(5*time.Minute-time.Millisecond, "live", "", 2)
	check(5*time.Minute, "idle", "", 2)
	watcher := srv.Dial(t, "spectator")
	watcher.Spectate(t, g.ID, "watcher")
	watcher.Send(t, dto.MessageTypeChatMessage, map[string]any{"message": "still here"})
	watcher.Sync(t)
	other.Send(t, dto.MessageTypeActionSkipAction, map[string]any{})
	other.AwaitError(t)
	check(15*time.Minute, "idle", "", 2)
	srv.CloseAndWait(t, other)
	check(15*time.Minute, "idle", "", 1)
	srv.CloseAndWait(t, current)
	check(15*time.Minute, "stalled", "offline", 0)
	phone := srv.Dial(t, "phone")
	phone.Rejoin(t, g.ID, other.PlayerID(), other.Name)
	check(15*time.Minute, "stalled", "waiting", 1)
	check(time.Hour-time.Millisecond, "stalled", "waiting", 1)
	check(time.Hour, "inactive", "", 1)
	check(24*time.Hour-time.Millisecond, "inactive", "", 1)
	check(24*time.Hour, "dormant", "", 1)
	laptop := srv.Dial(t, "laptop")
	laptop.Rejoin(t, g.ID, current.PlayerID(), current.Name)
	check(24*time.Hour, "dormant", "", 2)
	laptop.Send(t, dto.MessageTypeActionSkipAction, map[string]any{})
	laptop.Sync(t)
	lastMove = 24 * time.Hour
	check(0, "live", "", 2)
	srv.CloseAndWait(t, laptop)
	srv.CloseAndWait(t, phone)
	check(time.Minute, "recent", "", 0)
	check(5*time.Minute, "idle", "", 0)
	check(15*time.Minute-time.Millisecond, "idle", "", 0)
	check(15*time.Minute, "stalled", "offline", 0)
}
