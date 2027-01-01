package game_test

import (
	"testing"
	"time"

	"openmars/internal/game"
	"openmars/internal/game/player"
	"openmars/internal/game/shared"
	"openmars/test/testutil"
)

func activityFixture(t *testing.T, now *time.Time, config map[string]string) (*game.Game, *game.ActivityMonitor) {
	t.Helper()
	ctx := t.Context()
	repo := testutil.NewTestGameRepository(t).(*game.MemDBGameRepository)
	monitor, err := game.NewActivityMonitor(func() time.Time { return *now }, func(key string) string { return config[key] })
	testutil.AssertNoError(t, err, "monitor")
	repo.Activity = monitor
	g := game.NewGame(repo.DataStore(), "browse", "alice", shared.GameSettings{MaxPlayers: 2}, nil)
	testutil.AssertNoError(t, repo.Create(ctx, g), "register")
	for _, id := range []string{"alice", "bob"} {
		_, err := g.AddNewPlayer(ctx, id, id)
		testutil.AssertNoError(t, err, "add player")
	}
	testutil.StartTestGame(t, g)
	g.RecordMove(true)
	return g, monitor
}

func TestActivityWaitsForOutstandingChoices(t *testing.T) {
	now := time.Now()
	g, _ := activityFixture(t, &now, nil)
	ctx := t.Context()
	now = now.Add(15 * time.Minute)
	alice, bob := g.GetAllPlayers()[0], g.GetAllPlayers()[1]
	alice.SetConnected(false)
	testutil.AssertEqual(t, "stalled", g.Activity().Status, "offline current player")
	alice.SetPassed(true)
	testutil.AssertEqual(t, "idle", g.Activity().Status, "passed")
	alice.SetPassed(false)
	testutil.AssertNoError(t, g.UpdatePhase(ctx, shared.GamePhaseFinalPhase), "final greenery")
	testutil.AssertEqual(t, "stalled", g.Activity().Status, "offline final player")
	testutil.AssertNoError(t, g.SetPendingTileSelection(ctx, bob.ID(), &shared.PendingTileSelection{}), "pending tile")
	testutil.AssertEqual(t, "idle", g.Activity().Status, "online player owes a decision")
	alice.SetConnected(true)
	bob.SetConnected(false)
	testutil.AssertEqual(t, "stalled", g.Activity().Status, "pending choice overrides current turn")
	testutil.AssertNoError(t, g.SetPendingTileSelection(ctx, bob.ID(), nil), "clear tile")
	testutil.AssertNoError(t, g.UpdatePhase(ctx, shared.GamePhaseStartingSelection), "starting")
	testutil.AssertNoError(t, g.SetSelectCorporationPhase(ctx, bob.ID(), &shared.SelectCorporationPhase{}), "starting choice")
	testutil.AssertEqual(t, "stalled", g.Activity().Status, "incomplete starting choices")
	testutil.AssertNoError(t, g.SetSelectCorporationPhase(ctx, bob.ID(), nil), "complete")
	testutil.AssertEqual(t, "idle", g.Activity().Status, "completed starting choices")
	testutil.AssertNoError(t, g.UpdatePhase(ctx, shared.GamePhaseProductionAndCardDraw), "production")
	testutil.AssertNoError(t, g.SetProductionPhase(ctx, bob.ID(), &shared.ProductionPhase{}), "needs cards")
	testutil.AssertEqual(t, "stalled", g.Activity().Status, "incomplete production choices")
	testutil.AssertNoError(t, g.SetProductionPhase(ctx, bob.ID(), &shared.ProductionPhase{SelectionComplete: true}), "complete")
	testutil.AssertEqual(t, "idle", g.Activity().Status, "completed production choices")
	bob.SetExited(true)
	testutil.AssertEqual(t, 1, g.Activity().Humans, "exited players excluded")
}

func TestActivitySeparatesHumanAndBotMoves(t *testing.T) {
	now := time.Now()
	g, monitor := activityFixture(t, &now, nil)
	players := g.GetAllPlayers()
	players[0].SetPlayerType(player.PlayerTypeBot)
	now = now.Add(time.Hour)
	g.RecordMove(false)
	a := g.Activity()
	testutil.AssertEqual(t, "inactive", a.Status, "bot cannot revive human game")
	testutil.AssertEqual(t, 1, a.Online, "bot excluded from online count")
	testutil.AssertEqual(t, 1, a.Bots, "bot count")
	players[1].SetPlayerType(player.PlayerTypeBot)
	testutil.AssertEqual(t, "live", g.Activity().Status, "bot game")
	now = now.Add(20 * time.Minute)
	testutil.AssertEqual(t, "idle", g.Activity().Status, "bot game cannot wait for disconnected humans")
	g.RecordMove(false)
	testutil.AssertEqual(t, "live", g.Activity().Status, "bot progressed")
	testutil.AssertEqual(t, 0, monitor.Sample([]*game.Game{g})[0].Reached, "exclude bot-only gaps")
}

func TestActivityRecoveryCounts(t *testing.T) {
	now := time.Now()
	g, m := activityFixture(t, &now, nil)
	games := []*game.Game{g}
	now = now.Add(15 * time.Minute)
	first := m.Sample(games)
	testutil.AssertEqual(t, 1, first[0].Reached, "5m crossed")
	testutil.AssertEqual(t, 1, first[1].Reached, "15m crossed")
	testutil.AssertEqual(t, 0, m.Sample(games)[1].Reached, "count each gap once")
	now = now.Add(24 * time.Hour)
	g.RecordMove(true)
	counts := m.Sample(games)
	for i, c := range counts {
		testutil.AssertEqual(t, 1, c.Resumed, "each threshold resumed")
		testutil.AssertEqual(t, 1, first[i].Reached+c.Reached, "include crossings between samples")
	}
	now = now.Add(5 * time.Minute)
	g.RecordMove(true)
	testutil.AssertEqual(t, 1, m.Sample(games)[0].Resumed, "count new gap")
}

func TestActivityThresholds(t *testing.T) {
	for _, d := range []string{"bad", "0s", "15m", "25m"} {
		_, err := game.NewActivityMonitor(nil, func(k string) string {
			if k == "OPENMARS_ACTIVITY_IDLE_AFTER" {
				return d
			}
			return ""
		})
		if err == nil {
			t.Fatalf("accepted invalid idle duration %q", d)
		}
	}
}

func TestCleanupRetention(t *testing.T) {
	now := time.Now()
	g, _ := activityFixture(t, &now, map[string]string{
		"OPENMARS_CLEANUP_COMPLETED_AFTER": "2h",
		"OPENMARS_CLEANUP_DORMANT_AFTER":   "48h",
	})
	bot, human := g.GetAllPlayers()[0], g.GetAllPlayers()[1]
	bot.SetPlayerType(player.PlayerTypeBot)
	human.SetConnected(false)
	now = now.Add(48 * time.Hour)
	testutil.AssertTrue(t, g.Expired(), "offline humans with an idle bot")
	g.RecordMove(false)
	testutil.AssertEqual(t, "dormant", g.Activity().Status, "human activity is still dormant")
	testutil.AssertFalse(t, g.Expired(), "recent bot gameplay protects a mixed game")
	now = now.Add(48*time.Hour - time.Nanosecond)
	testutil.AssertFalse(t, g.Expired(), "before retention deadline")
	now = now.Add(time.Nanosecond)
	testutil.AssertTrue(t, g.Expired(), "at retention deadline")
	human.SetConnected(true)
	testutil.AssertFalse(t, g.Expired(), "connected human")
	human.SetConnected(false)
	g.SetResumeLobby(&game.ResumeLobby{})
	testutil.AssertFalse(t, g.Expired(), "pending save import")
	g.SetResumeLobby(nil)
	g.RecordMove(true)
	testutil.AssertFalse(t, g.Expired(), "human gameplay resets retention")

	testutil.AssertNoError(t, g.UpdateStatus(t.Context(), shared.GameStatusCompleted), "complete")
	now = now.Add(time.Hour)
	testutil.AssertFalse(t, g.Expired(), "completed retention still running")
	testutil.AssertNoError(t, g.UpdateStatus(t.Context(), shared.GameStatusCompleted), "repeat status")
	now = now.Add(time.Hour)
	testutil.AssertTrue(t, g.Expired(), "retention begins at the first completion")
}

func TestCleanupRequiresDormancy(t *testing.T) {
	now := time.Now()
	g, _ := activityFixture(t, &now, map[string]string{"OPENMARS_CLEANUP_DORMANT_AFTER": "1h"})
	for _, p := range g.GetAllPlayers() {
		p.SetConnected(false)
	}
	now = now.Add(2 * time.Hour)
	testutil.AssertFalse(t, g.Expired(), "inactive games are not yet dormant")
	now = now.Add(22 * time.Hour)
	testutil.AssertTrue(t, g.Expired(), "both deadlines have passed")
}

func TestCleanupInvalidRetention(t *testing.T) {
	for _, name := range []string{"OPENMARS_CLEANUP_COMPLETED_AFTER", "OPENMARS_CLEANUP_DORMANT_AFTER"} {
		for _, invalid := range []string{"bad", "0s", "-24h"} {
			_, err := game.NewActivityMonitor(nil, func(key string) string {
				if key == name {
					return invalid
				}
				return ""
			})
			if err == nil {
				t.Fatalf("accepted %s=%q", name, invalid)
			}
		}
	}
}
