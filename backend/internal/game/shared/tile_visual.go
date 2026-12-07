package shared

// CardStyle requests visuals by placement type without identifying models.
type CardStyle struct {
	Tiles map[string]*TileAppearanceRequest `json:"tiles,omitempty"`
}

// TileVisual freezes semantic appearance at placement. Clients choose geometry.
type TileVisual struct {
	Seed    uint32                 `json:"seed"`
	Request *TileAppearanceRequest `json:"request"`
}

func (s *CardStyle) Clone() *CardStyle {
	if s == nil {
		return nil
	}
	result := &CardStyle{Tiles: make(map[string]*TileAppearanceRequest, len(s.Tiles))}
	for key, value := range s.Tiles {
		result.Tiles[key] = value.Clone()
	}
	return result
}
func (v *TileVisual) Clone() *TileVisual {
	if v == nil {
		return nil
	}
	return &TileVisual{Seed: v.Seed, Request: v.Request.Clone()}
}
