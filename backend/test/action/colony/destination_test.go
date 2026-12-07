package colony_test

import (
	"openmars/internal/game/colony"
	"testing"
)

func TestColonyDestinationsResolveOnlySupportedExactBodies(t *testing.T) {
	if colony.DestinationBody("unknown") != nil {
		t.Fatal("unknown colony resolved to a body")
	}
	definitions, err := colony.LoadColoniesFromJSON("../../../assets/colonies.json")
	if err != nil {
		t.Fatal(err)
	}
	for _, definition := range definitions {
		body := colony.DestinationBody(definition.Location)
		if body == nil || *body != definition.ID {
			t.Fatalf("colony %s requests %s", definition.ID, definition.Location)
		}
	}
}
