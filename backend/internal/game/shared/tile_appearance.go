package shared

import "fmt"

// TileAppearanceRequest describes presentation intent, never model filenames or
// gameplay rules. Counts are targets; the client chooses fitting authored assets.
type TileAppearanceRequest struct {
	Kind          string                `json:"kind"`
	Site          string                `json:"site,omitempty"`
	Use           string                `json:"use,omitempty"`
	Plan          string                `json:"plan,omitempty"`
	Density       string                `json:"density,omitempty"`
	Heights       string                `json:"heights,omitempty"`
	Cover         string                `json:"cover,omitempty"`
	Perimeter     *TilePerimeterRequest `json:"perimeter,omitempty"`
	Connections   string                `json:"connections,omitempty"`
	Landscaping   string                `json:"landscaping,omitempty"`
	Lighting      string                `json:"lighting,omitempty"`
	PerimeterRoad string                `json:"perimeterRoad,omitempty"`
	Parts         []TilePartRequest     `json:"parts,omitempty"`
}

type TilePerimeterRequest struct {
	Kind         string `json:"kind"`
	Style        string `json:"style,omitempty"`
	EntranceMin  int    `json:"entranceMin,omitempty"`
	EntranceMax  int    `json:"entranceMax,omitempty"`
	EntranceMode string `json:"entranceMode,omitempty"`
}

type TilePartRequest struct {
	Kind         string `json:"kind"`
	Use          string `json:"use,omitempty"`
	Construction string `json:"construction,omitempty"`
	Count        int    `json:"count"`
}

func token(value string, allowed ...string) bool {
	for _, candidate := range allowed {
		if value == candidate {
			return true
		}
	}
	return false
}

func validUse(value string) bool {
	return token(value, "", "residential", "office", "industrial", "commercial", "research", "habitat")
}

// Validate rejects unsupported authoring vocabulary while leaving geometric
// feasibility to the client. A valid large request is not a gameplay error.
func (r *TileAppearanceRequest) Validate() error {
	if r == nil {
		return fmt.Errorf("tile appearance is required")
	}
	if !token(r.Kind, "settlement", "site", "nature", "terrain") {
		return fmt.Errorf("unknown tile appearance kind %q", r.Kind)
	}
	if !validUse(r.Use) {
		return fmt.Errorf("unknown tile use %q", r.Use)
	}
	if !token(r.Plan, "", "grid", "radial", "clustered", "courtyard") {
		return fmt.Errorf("unknown tile plan %q", r.Plan)
	}
	if !token(r.Density, "", "sparse", "balanced", "dense") {
		return fmt.Errorf("unknown tile density %q", r.Density)
	}
	if !token(r.Heights, "", "low", "mixed", "tall") {
		return fmt.Errorf("unknown tile heights %q", r.Heights)
	}
	if !token(r.Cover, "", "none", "dome") {
		return fmt.Errorf("unknown tile cover %q", r.Cover)
	}
	if !token(r.Connections, "", "paths", "skybridges", "enclosed") {
		return fmt.Errorf("unknown tile connections %q", r.Connections)
	}
	if !token(r.Landscaping, "", "none", "sparse", "parks", "lush") {
		return fmt.Errorf("unknown tile landscaping %q", r.Landscaping)
	}
	if !token(r.Lighting, "", "normal", "bright") {
		return fmt.Errorf("unknown tile lighting %q", r.Lighting)
	}
	if !token(r.PerimeterRoad, "", "none", "ring") {
		return fmt.Errorf("unknown perimeter road %q", r.PerimeterRoad)
	}
	switch r.Kind {
	case "settlement":
		if r.Site != "" {
			return fmt.Errorf("settlement cannot request a site")
		}
	case "site":
		if !token(r.Site, "capital", "underground-city", "lava-tube-settlement", "mine", "mohole", "volcano", "restricted-area", "land-claim") {
			return fmt.Errorf("unknown authored site %q", r.Site)
		}
	case "nature":
		if !token(r.Site, "greenery", "preserve", "ecological-zone", "world-tree") {
			return fmt.Errorf("unknown nature site %q", r.Site)
		}
	case "terrain":
		if !token(r.Site, "ocean", "nuclear-zone") {
			return fmt.Errorf("unknown terrain site %q", r.Site)
		}
		if r.Use != "" || r.Plan != "" || r.Density != "" || r.Heights != "" || r.Cover != "" || r.Perimeter != nil || r.Connections != "" || r.Landscaping != "" || r.Lighting != "" || r.PerimeterRoad != "" || len(r.Parts) != 0 {
			return fmt.Errorf("terrain request cannot contain structures")
		}
	}
	if p := r.Perimeter; p != nil {
		if !token(p.EntranceMode, "", "open", "gated") {
			return fmt.Errorf("invalid perimeter entrance mode")
		}
		if !token(p.Kind, "none", "wall", "fence") {
			return fmt.Errorf("unknown perimeter kind %q", p.Kind)
		}
		switch p.Kind {
		case "none":
			if p.Style != "" || p.EntranceMin != 0 || p.EntranceMax != 0 {
				return fmt.Errorf("open perimeter cannot contain gates or style")
			}
		case "wall":
			if !token(p.Style, "rampart", "armour", "berm", "pressure") {
				return fmt.Errorf("unknown wall style %q", p.Style)
			}
		case "fence":
			if !token(p.Style, "chainlink", "panel-wall", "railing", "cable-barrier") {
				return fmt.Errorf("unknown fence style %q", p.Style)
			}
		}
		if p.EntranceMin < 0 || p.EntranceMax < p.EntranceMin || p.EntranceMax > 6 {
			return fmt.Errorf("invalid perimeter entrance range")
		}
	}
	if len(r.Parts) > 256 {
		return fmt.Errorf("too many tile part requests")
	}
	total := 0
	for i, part := range r.Parts {
		if !token(part.Kind, "building", "capital", "headquarters", "hall", "observatory", "factory", "globe", "radar", "radome", "dish", "dish-array", "phased-array", "mast", "lab-module", "uplink", "vent", "shaft", "pipe", "smokestack", "tank", "ground-exhaust", "accent-light", "gatehouse", "solar", "container", "floodlight", "hvac", "tree", "bush", "grass", "flower", "rock") {
			return fmt.Errorf("part %d: unknown kind %q", i, part.Kind)
		}
		if !validUse(part.Use) {
			return fmt.Errorf("part %d: unknown use %q", i, part.Use)
		}
		if !token(part.Construction, "", "whole", "assembled", "mixed") {
			return fmt.Errorf("part %d: unknown construction %q", i, part.Construction)
		}
		if part.Kind != "building" && (part.Use != "" || part.Construction != "") {
			return fmt.Errorf("part %d: use and construction require a building", i)
		}
		if part.Count < 1 || part.Count > 1024 {
			return fmt.Errorf("part %d: invalid count", i)
		}
		total += part.Count
		if total > 1024 {
			return fmt.Errorf("tile part count exceeds limit")
		}
	}
	return nil
}

func (r *TileAppearanceRequest) Clone() *TileAppearanceRequest {
	if r == nil {
		return nil
	}
	result := *r
	result.Parts = append([]TilePartRequest(nil), r.Parts...)
	if r.Perimeter != nil {
		perimeter := *r.Perimeter
		result.Perimeter = &perimeter
	}
	return &result
}

// DefaultTileAppearance gives every supported placement a complete semantic
// identity, independent of card names and catalog iteration order.
func DefaultTileAppearance(tileType string) *TileAppearanceRequest {
	switch tileType {
	case "city":
		return &TileAppearanceRequest{Kind: "settlement", Use: "residential", Plan: "grid", Density: "dense", Heights: "low", Cover: "none", Connections: "paths"}
	case "commercial-district":
		return &TileAppearanceRequest{Kind: "settlement", Use: "commercial", Plan: "grid", Density: "dense", Heights: "mixed", Parts: []TilePartRequest{{Kind: "globe", Count: 1}}}
	case "industrial-center":
		return &TileAppearanceRequest{Kind: "settlement", Use: "industrial", Plan: "grid", Density: "dense", Heights: "low", Connections: "paths", Parts: []TilePartRequest{{Kind: "factory", Count: 1}, {Kind: "hall", Count: 6}, {Kind: "building", Count: 4, Use: "industrial", Construction: "mixed"}, {Kind: "container", Count: 2}, {Kind: "hvac", Count: 2}, {Kind: "shaft", Count: 1}, {Kind: "accent-light", Count: 2}, {Kind: "smokestack", Count: 2}, {Kind: "tank", Count: 4}, {Kind: "pipe", Count: 4}, {Kind: "ground-exhaust", Count: 1}}}
	case "mining":
		return &TileAppearanceRequest{Kind: "site", Site: "mine"}
	case "restricted":
		return &TileAppearanceRequest{Kind: "site", Site: "restricted-area"}
	case "land-claim":
		return &TileAppearanceRequest{Kind: "site", Site: "land-claim", Perimeter: &TilePerimeterRequest{Kind: "fence", Style: "chainlink", EntranceMin: 1, EntranceMax: 1}}
	case "mohole":
		return &TileAppearanceRequest{Kind: "site", Site: "mohole"}
	case "volcano":
		return &TileAppearanceRequest{Kind: "site", Site: "volcano"}
	case "greenery":
		return &TileAppearanceRequest{Kind: "nature", Site: "greenery"}
	case "natural-preserve":
		return &TileAppearanceRequest{Kind: "nature", Site: "preserve", Cover: "none", Perimeter: &TilePerimeterRequest{Kind: "wall", Style: "rampart", EntranceMin: 1, EntranceMax: 1}}
	case "ecological-zone":
		return &TileAppearanceRequest{Kind: "nature", Site: "ecological-zone", Cover: "none", Perimeter: &TilePerimeterRequest{Kind: "wall", Style: "rampart", EntranceMin: 1, EntranceMax: 1}}
	case "world-tree":
		return &TileAppearanceRequest{Kind: "nature", Site: "world-tree"}
	case "ocean":
		return &TileAppearanceRequest{Kind: "terrain", Site: "ocean"}
	case "nuclear-zone":
		return &TileAppearanceRequest{Kind: "terrain", Site: "nuclear-zone"}
	case "colony":
		return &TileAppearanceRequest{Kind: "settlement", Use: "habitat", Cover: "dome", Density: "sparse", Heights: "low"}
	default:
		return nil
	}
}
