package cards_test

import (
	"bytes"
	"encoding/json"
	"openmars/internal/game/board"
	"openmars/internal/game/shared"
	"os"
	"reflect"
	"testing"
)

func TestTileAppearanceRequests(t *testing.T) {
	valid := []shared.TileAppearanceRequest{
		{Kind: "settlement", Cover: "none", Perimeter: &shared.TilePerimeterRequest{Kind: "fence", Style: "panel-wall", EntranceMin: 3, EntranceMax: 3, EntranceMode: "open"}, Parts: []shared.TilePartRequest{{Kind: "tree", Count: 1}}},
		{Kind: "settlement", Use: "research", Plan: "clustered", Cover: "dome", Perimeter: &shared.TilePerimeterRequest{Kind: "wall", Style: "pressure", EntranceMin: 1, EntranceMax: 2}, Parts: []shared.TilePartRequest{{Kind: "building", Use: "research", Construction: "assembled", Count: 2}, {Kind: "radar", Count: 1}, {Kind: "tree", Count: 8}}},
		{Kind: "site", Site: "mohole"},
		{Kind: "nature", Site: "greenery", Parts: []shared.TilePartRequest{{Kind: "tree", Count: 100}}},
		{Kind: "nature", Site: "world-tree"},
		{Kind: "terrain", Site: "ocean"},
	}
	for _, request := range valid {
		if err := request.Validate(); err != nil {
			t.Fatal(err)
		}
		data, err := json.Marshal(request)
		if err != nil {
			t.Fatal(err)
		}
		var decoded shared.TileAppearanceRequest
		if err = json.Unmarshal(data, &decoded); err != nil {
			t.Fatal(err)
		}
		if !reflect.DeepEqual(request, decoded) {
			t.Fatalf("round trip changed request: %s", data)
		}
	}
	invalid := []shared.TileAppearanceRequest{
		{Kind: "model.glb"}, {Kind: "site", Site: "missing"}, {Kind: "settlement", Site: "mine"},
		{Kind: "nature", Site: "mohole"}, {Kind: "settlement", Use: "unknown"},
		{Kind: "terrain", Site: "ocean", Parts: []shared.TilePartRequest{{Kind: "tree", Count: 1}}},
		{Kind: "settlement", Parts: []shared.TilePartRequest{{Kind: "building", Construction: "box", Count: 1}}},
		{Kind: "settlement", Parts: []shared.TilePartRequest{{Kind: "radar", Use: "research", Count: 1}}},
		{Kind: "settlement", Parts: []shared.TilePartRequest{{Kind: "building", Count: -1}}},
		{Kind: "settlement", Parts: []shared.TilePartRequest{{Kind: "building", Count: 1024}, {Kind: "radar", Count: 1}}},
		{Kind: "settlement", Perimeter: &shared.TilePerimeterRequest{Kind: "wall", Style: "pressure", EntranceMin: 2, EntranceMax: 1}},
		{Kind: "settlement", Perimeter: &shared.TilePerimeterRequest{Kind: "none", Style: "pressure"}},
	}
	for _, request := range invalid {
		if err := request.Validate(); err == nil {
			t.Fatalf("accepted invalid request: %+v", request)
		}
	}
}
func TestTileAppearanceCloneAndBestEffortCounts(t *testing.T) {
	request := &shared.TileAppearanceRequest{Kind: "settlement", Perimeter: &shared.TilePerimeterRequest{Kind: "wall", Style: "armour"}, Parts: []shared.TilePartRequest{{Kind: "building", Construction: "mixed", Count: 1024}}}
	if err := request.Validate(); err != nil {
		t.Fatalf("valid oversized composition must remain best effort: %v", err)
	}
	copy := request.Clone()
	copy.Parts[0].Count = 1
	copy.Perimeter.Style = "berm"
	if request.Parts[0].Count != 1024 || request.Perimeter.Style != "armour" {
		t.Fatal("clone aliases request")
	}
	var absent *shared.TileAppearanceRequest
	if absent.Clone() != nil || absent.Validate() == nil {
		t.Fatal("nil appearance handling")
	}
}

func TestTileAppearanceSharedRustFixtures(t *testing.T) {
	data, err := os.ReadFile("../../../../engine/scene/tests/fixtures/tile_appearance.json")
	if err != nil {
		t.Fatal(err)
	}
	var fixtures struct {
		Valid   []json.RawMessage `json:"valid"`
		Invalid []json.RawMessage `json:"invalid"`
	}
	if err = json.Unmarshal(data, &fixtures); err != nil {
		t.Fatal(err)
	}
	decode := func(data json.RawMessage) error {
		var request shared.TileAppearanceRequest
		decoder := json.NewDecoder(bytes.NewReader(data))
		decoder.DisallowUnknownFields()
		if err := decoder.Decode(&request); err != nil {
			return err
		}
		return request.Validate()
	}
	for _, data := range fixtures.Valid {
		if err := decode(data); err != nil {
			t.Fatalf("rejected %s: %v", data, err)
		}
	}
	for _, data := range fixtures.Invalid {
		if err := decode(data); err == nil {
			t.Fatalf("accepted %s", data)
		}
	}
}

func TestDefaultTileAppearancesCoverPlaceableTiles(t *testing.T) {
	for _, tile := range board.PlaceableTileTypes {
		if tile.Type == "clear" {
			continue
		}
		request := shared.DefaultTileAppearance(tile.Type)
		if request == nil {
			t.Fatalf("missing default for %s", tile.Type)
		}
		if err := request.Validate(); err != nil {
			t.Fatalf("%s: %v", tile.Type, err)
		}
	}
	first := shared.DefaultTileAppearance("natural-preserve")
	first.Perimeter.Style = "pressure"
	if shared.DefaultTileAppearance("natural-preserve").Perimeter.Style != "rampart" {
		t.Fatal("shared default mutated")
	}
}
