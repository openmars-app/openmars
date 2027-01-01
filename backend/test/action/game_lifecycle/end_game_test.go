package game_lifecycle_test

import (
	"testing"

	"openmars/internal/action/connection"
	"openmars/internal/game"
	"openmars/internal/game/datastore"
	"openmars/internal/game/shared"
	"openmars/test/testutil"
)

func newEndGameAction(repo game.GameRepository) *connection.EndGameAction {
	return connection.NewEndGameAction(repo, nil, testutil.TestLogger())
}

// ============================================================================
// Green Path
// ============================================================================

func TestEndGame_HostCanEndLobbyGame(t *testing.T) {
	g, repo := testutil.CreateTestGameWithPlayers(t, 2)
	ctx := testutil.TestContext()
	action := newEndGameAction(repo)

	hostID := g.HostPlayerID()
	gameID := g.ID()

	err := action.Execute(ctx, gameID, hostID)
	testutil.AssertNoError(t, err, "Host should be able to end game")

	testutil.AssertFalse(t, repo.Exists(ctx, gameID), "Game should be deleted from repository")
}

func TestEndGame_HostCanEndActiveGame(t *testing.T) {
	g, repo, _, _ := testutil.SetupMultiPlayerGame(t, 3)
	ctx := testutil.TestContext()
	action := newEndGameAction(repo)

	hostID := g.HostPlayerID()
	gameID := g.ID()

	ds := repo.DataStore()
	history, err := ds.GetGameHistory(gameID)
	testutil.AssertNoError(t, err, "read initial history")
	testutil.AssertTrue(t, len(history) > 0, "game has history")
	txn := ds.BeginTxn()
	defer txn.Abort()
	testutil.AssertNoError(t, txn.InsertSnapshot(&datastore.GameSnapshot{GameID: gameID}), "store snapshot")
	testutil.AssertNoError(t, txn.InsertDiffLog(&datastore.DiffLog{GameID: gameID}), "store diff log")
	txn.Commit()

	err = action.Execute(ctx, gameID, hostID)
	testutil.AssertNoError(t, err, "Host should be able to end active game")

	testutil.AssertFalse(t, repo.Exists(ctx, gameID), "Game should be deleted")
	history, err = ds.GetGameHistory(gameID)
	testutil.AssertNoError(t, err, "read deleted history")
	testutil.AssertEqual(t, 0, len(history), "deleted game history")
	lobby := shared.GameStatusLobby
	lobbies, err := ds.ListGames(&lobby)
	testutil.AssertNoError(t, err, "read status index")
	testutil.AssertEqual(t, 0, len(lobbies), "deleted game status index")
	check := ds.BeginTxn()
	defer check.Abort()
	snapshot, err := check.GetSnapshot(gameID)
	testutil.AssertNoError(t, err, "read deleted snapshot")
	log, err := check.GetDiffLog(gameID)
	testutil.AssertNoError(t, err, "read deleted diff log")
	testutil.AssertTrue(t, snapshot == nil && log == nil, "deleted game audit data")
}

// ============================================================================
// Validation
// ============================================================================

func TestEndGame_NonHostCannotEndGame(t *testing.T) {
	g, repo, _, playerIDs := testutil.SetupMultiPlayerGame(t, 2)
	ctx := testutil.TestContext()
	action := newEndGameAction(repo)

	hostID := g.HostPlayerID()
	var nonHostID string
	for _, id := range playerIDs {
		if id != hostID {
			nonHostID = id
			break
		}
	}

	err := action.Execute(ctx, g.ID(), nonHostID)
	testutil.AssertErrorContains(t, err, "only the host can end the game", "Non-host should not be able to end game")

	testutil.AssertTrue(t, repo.Exists(ctx, g.ID()), "Game should still exist")
}

func TestEndGame_InvalidGameID(t *testing.T) {
	_, repo, _, _ := testutil.SetupMultiPlayerGame(t, 2)
	ctx := testutil.TestContext()
	action := newEndGameAction(repo)

	err := action.Execute(ctx, "nonexistent-game", "some-player")
	testutil.AssertErrorContains(t, err, "game not found", "Should fail for nonexistent game")
}
