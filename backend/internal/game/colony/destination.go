package colony

// DestinationBody identifies the rendered body for a public colony location.
func DestinationBody(location string) *string {
	var body string
	switch location {
	case "luna", "moon":
		body = "luna"
	case "mercury", "venus", "earth", "ceres", "jupiter", "ganymede", "io", "europa", "callisto", "enceladus", "titan", "miranda", "triton", "pluto", "saturn", "uranus", "neptune":
		body = location
	default:
		return nil
	}
	return &body
}
