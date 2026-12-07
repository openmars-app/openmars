package tiles_test

import (
	"context"
	"openmars/internal/game/shared"
	"openmars/test/testutil"
	"testing"
)

func TestQueuedPlacementsKeepTheirOwnSourceAndRestrictions(t *testing.T) {
	ctx := context.Background()
	g, _ := testutil.CreateTestGameWithPlayers(t, 1)
	testutil.StartTestGame(t, g)
	id := g.TurnOrder()[0]
	first := &shared.TileRestrictions{Area: "land"}
	second := &shared.TileRestrictions{Area: "ocean"}
	if err := g.AppendToPendingTileSelectionQueue(ctx, id, []string{"ocean", "ocean"}, "first", "116", first); err != nil {
		t.Fatal(err)
	}
	if err := g.AppendToPendingTileSelectionQueue(ctx, id, []string{"greenery"}, "second", "059", second); err != nil {
		t.Fatal(err)
	}
	first.Area = "mutated"
	second.Area = "mutated"
	queue := g.GetPendingTileSelectionQueue(id)
	if len(queue.Items) != 2 || queue.Items[0].SourceCardID != "116" || queue.Items[1].SourceCardID != "059" {
		t.Fatalf("lost per-placement source: %+v", queue)
	}
	if queue.Items[0].TileRestrictions.Area != "land" || queue.Items[1].TileRestrictions.Area != "ocean" {
		t.Fatal("restrictions alias input")
	}
	queue.Items[1].TileRestrictions.Area = "changed"
	if g.GetPendingTileSelectionQueue(id).Items[1].TileRestrictions.Area != "ocean" {
		t.Fatal("queue read aliases state")
	}
	if err := g.SetPendingTileSelection(ctx, id, nil); err != nil {
		t.Fatal(err)
	}
	if err := g.ProcessNextTile(ctx, id); err != nil {
		t.Fatal(err)
	}
	selection := g.GetPendingTileSelection(id)
	if selection.SourceCardID != "116" || selection.TileRestrictions.Area != "land" {
		t.Fatalf("wrong first queued selection: %+v", selection)
	}
	if err := g.SetPendingTileSelection(ctx, id, nil); err != nil {
		t.Fatal(err)
	}
	if err := g.ProcessNextTile(ctx, id); err != nil {
		t.Fatal(err)
	}
	selection = g.GetPendingTileSelection(id)
	if selection.SourceCardID != "059" || selection.TileType != "greenery" || selection.TileRestrictions.Area != "ocean" {
		t.Fatalf("wrong appended selection: %+v", selection)
	}
}

func TestPlacementQueueRejectsInvalidAppearanceBeforeMutating(t *testing.T) {
	ctx := context.Background()
	g, _ := testutil.CreateTestGameWithPlayers(t, 1)
	testutil.StartTestGame(t, g)
	id := g.TurnOrder()[0]
	err := g.AppendToPendingTileSelectionQueue(ctx, id, []string{"city"}, "test", "", nil, &shared.TileAppearanceRequest{Kind: "unknown"})
	if err == nil {
		t.Fatal("invalid visual request was accepted")
	}
	if queue := g.GetPendingTileSelectionQueue(id); queue != nil && len(queue.Items) != 0 {
		t.Fatal("invalid request changed queue")
	}
}
