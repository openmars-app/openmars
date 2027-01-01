package game

import (
	"fmt"
	"time"

	"openmars/internal/game/shared"
)

// Activity belongs to the running session. Neither the clocks nor the analytics
// cursor should travel with a save or create another game history entry.
type sessionActivity struct {
	monitor              *ActivityMonitor
	lastGameplayActionAt time.Time
	lastHumanActionAt    time.Time
	completedAt          time.Time
	counted              int
}

type ActivitySnapshot struct {
	Humans, Online, Bots int
	LastMove             time.Time
	Status, StallReason  string
}

// ActivityMonitor is shared by the games on one hub. Its counters contain no
// player or game identifiers. All updates, including sampling, run on the hub.
type ActivityMonitor struct {
	now                func() time.Time
	thresholds         [4]time.Duration
	counts             [4]ActivityCounts
	completedRetention time.Duration
	dormantRetention   time.Duration
}

type ActivityCounts struct {
	After            time.Duration
	Reached, Resumed int
}

func NewActivityMonitor(now func() time.Time, getenv func(string) string) (*ActivityMonitor, error) {
	if now == nil {
		now = time.Now
	}
	m := &ActivityMonitor{
		now:                now,
		thresholds:         [4]time.Duration{5 * time.Minute, 15 * time.Minute, time.Hour, 24 * time.Hour},
		completedRetention: 24 * time.Hour,
		dormantRetention:   7 * 24 * time.Hour,
	}
	for key, retention := range map[string]*time.Duration{
		"OPENMARS_CLEANUP_COMPLETED_AFTER": &m.completedRetention,
		"OPENMARS_CLEANUP_DORMANT_AFTER":   &m.dormantRetention,
	} {
		if value := getenv(key); value != "" {
			d, err := time.ParseDuration(value)
			if err != nil || d <= 0 {
				return nil, fmt.Errorf("%s: expected a positive duration", key)
			}
			*retention = d
		}
	}
	for i, name := range []string{"IDLE", "STALLED", "INACTIVE", "DORMANT"} {
		key := "OPENMARS_ACTIVITY_" + name + "_AFTER"
		if value := getenv(key); value != "" {
			d, err := time.ParseDuration(value)
			if err != nil {
				return nil, fmt.Errorf("%s: %w", key, err)
			}
			m.thresholds[i] = d
		}
		if m.thresholds[i] <= 0 || (i > 0 && m.thresholds[i] <= m.thresholds[i-1]) {
			return nil, fmt.Errorf("%s: activity durations must be positive and strictly increasing", key)
		}
	}
	return m, nil
}

// Expired is checked on the hub just before removal. A mixed game can look
// dormant to human players while bots are still making moves.
func (g *Game) Expired() bool {
	a := &g.activity
	m := a.monitor
	if m == nil || g.ResumeLobby() != nil {
		return false
	}
	switch g.Status() {
	case shared.GameStatusCompleted:
		return !a.completedAt.IsZero() && m.now().Sub(a.completedAt) >= m.completedRetention
	case shared.GameStatusActive:
		if a.lastGameplayActionAt.IsZero() || m.now().Sub(a.lastGameplayActionAt) < max(m.dormantRetention, m.thresholds[3]) {
			return false
		}
		for _, p := range g.GetAllPlayers() {
			if !p.IsBot() && p.IsConnected() {
				return false
			}
		}
		return g.SpectatorCount() == 0
	default:
		return false
	}
}

// Observe the gap again on the next move, so even a gap that ends between
// samples is counted exactly once at each threshold that it crossed.
func (a *sessionActivity) observe(now time.Time, resumed bool) {
	if a.lastHumanActionAt.IsZero() {
		return
	}
	m := a.monitor
	age := now.Sub(a.lastHumanActionAt)
	for a.counted < len(m.thresholds) && age >= m.thresholds[a.counted] {
		m.counts[a.counted].Reached++
		a.counted++
	}
	if resumed {
		for i := range a.counted {
			m.counts[i].Resumed++
		}
		a.counted = 0
	}
}

// Sample returns interval totals. A resumption can refer to an earlier interval.
func (m *ActivityMonitor) Sample(games []*Game) [4]ActivityCounts {
	now := m.now()
	for _, g := range games {
		if g.Status() != shared.GameStatusActive || g.ResumeLobby() != nil {
			continue
		}
		for _, p := range g.GetAllPlayers() {
			if !p.HasExited() && !p.IsBot() {
				g.activity.observe(now, false)
				break
			}
		}
	}
	counts := m.counts
	for i, d := range m.thresholds {
		counts[i].After = d
	}
	m.counts = [4]ActivityCounts{}
	return counts
}

// RecordMove runs only after a gameplay command succeeds.
func (g *Game) RecordMove(human bool) {
	a := &g.activity
	if a.monitor == nil {
		return
	}
	now := a.monitor.now()
	a.lastGameplayActionAt = now
	if human {
		a.observe(now, true)
		a.lastHumanActionAt = now
	}
}

func (g *Game) Activity() ActivitySnapshot {
	var result ActivitySnapshot
	for _, p := range g.GetAllPlayers() {
		if p.HasExited() {
			continue
		}
		if p.IsBot() {
			result.Bots++
			continue
		}
		result.Humans++
		if p.IsConnected() {
			result.Online++
		}
	}
	a := &g.activity
	if g.Status() != shared.GameStatusActive || g.ResumeLobby() != nil || a.monitor == nil {
		return result
	}
	botsOnly := result.Humans == 0 && result.Bots > 0
	result.LastMove = a.lastHumanActionAt
	if botsOnly {
		result.LastMove = a.lastGameplayActionAt
	}
	t := a.monitor.thresholds
	age := a.monitor.now().Sub(result.LastMove)
	switch {
	case age >= t[3]:
		result.Status = "dormant"
	case age >= t[2]:
		result.Status = "inactive"
	case age >= t[1] && !botsOnly && result.Online == 0:
		result.Status, result.StallReason = "stalled", "offline"
	case age >= t[1] && !botsOnly && g.waitingForOfflinePlayer():
		result.Status, result.StallReason = "stalled", "waiting"
	case age >= t[0]:
		result.Status = "idle"
	case result.Online == 0 && !botsOnly:
		result.Status = "recent"
	default:
		result.Status = "live"
	}
	return result
}

// During simultaneous decisions, players who already answered cannot block
// progress. A pending choice takes precedence over the nominal turn owner.
func (g *Game) waitingForOfflinePlayer() bool {
	phase := g.CurrentPhase()
	pending := false
	for _, p := range g.GetAllPlayers() {
		if p.HasExited() {
			continue
		}
		id := p.ID()
		owes := g.HasAnyPendingSelection(id)
		switch phase {
		case shared.GamePhaseStartingSelection, shared.GamePhaseStartGameSelection:
			owes = owes || g.GetSelectCorporationPhase(id) != nil || g.GetSelectStartingCardsPhase(id) != nil || g.GetSelectPreludeCardsPhase(id) != nil
		case shared.GamePhaseProductionAndCardDraw:
			pp := g.GetProductionPhase(id)
			owes = owes || (pp != nil && !pp.SelectionComplete)
		}
		if owes {
			pending = true
			if !p.IsBot() && !p.IsConnected() {
				return true
			}
		}
	}
	if pending || (phase != shared.GamePhaseAction && phase != shared.GamePhaseFinalPhase) {
		return false
	}
	turn := g.CurrentTurn()
	if turn == nil {
		return false
	}
	p, err := g.GetPlayer(turn.PlayerID())
	return err == nil && !p.HasExited() && !p.HasPassed() && !p.IsBot() && !p.IsConnected()
}
