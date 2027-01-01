package bugreport

import (
	"context"
	"fmt"
	"html"
	"log/slog"
	"net/http"
	"os"
	"strconv"
	"strings"
	"sync"
	"time"

	"openmars/internal/delivery/dto"

	"github.com/bradleyfalzon/ghinstallation/v2"
	"github.com/google/go-github/v92/github"
	"github.com/google/uuid"
)

// Config holds configuration for the bug report service.
type Config struct {
	GitHubAppID          int64
	GitHubInstallationID int64
	GitHubPrivateKeyPath string
	GitHubRepoOwner      string
	GitHubRepoName       string
}

// Report represents an in-progress or completed bug report.
type Report struct {
	ID            string `json:"id"`
	Status        string `json:"status"`
	StatusMessage string `json:"statusMessage"`
	IssueURL      string `json:"issueUrl,omitempty"`
}

// Capabilities tracks which external services are available.
type Capabilities struct {
	GitHubApp bool
}

// Service handles bug report submission via GitHub Issues.
type Service struct {
	logger       *slog.Logger
	config       Config
	meta         dto.MetaResponse
	ghClient     *github.Client
	capabilities Capabilities

	uploads chan struct{}
	mu      sync.Mutex
	reports map[string]*Report
}

// NewService creates and initializes a bug report service.
func NewService(logger *slog.Logger, meta dto.MetaResponse) *Service {
	s := &Service{
		logger:  logger,
		meta:    meta,
		reports: make(map[string]*Report),
		uploads: make(chan struct{}, 2),
	}
	s.initialize()
	return s
}

func (s *Service) initialize() {
	cfg := loadConfig()
	s.config = cfg
	s.capabilities.GitHubApp = s.initGitHub(cfg)
	s.logger.Debug("Bug report service initialized",
		slog.Bool("github_app", s.capabilities.GitHubApp))
}

func (s *Service) initGitHub(cfg Config) bool {
	if cfg.GitHubInstallationID == 0 {
		s.logger.Debug("Bug report: GitHub App disabled (GITHUB_INSTALLATION_ID not set)")
		return false
	}

	if _, err := os.Stat(cfg.GitHubPrivateKeyPath); os.IsNotExist(err) {
		s.logger.Debug("Bug report: GitHub App disabled (private key not found: " + cfg.GitHubPrivateKeyPath + ")")
		return false
	}

	itr, err := ghinstallation.NewKeyFromFile(
		http.DefaultTransport,
		cfg.GitHubAppID,
		cfg.GitHubInstallationID,
		cfg.GitHubPrivateKeyPath,
	)
	if err != nil {
		s.logger.Error("Bug report: GitHub App disabled (failed to create transport)", slog.Any("error", err))
		return false
	}

	s.ghClient, err = github.NewClient(github.WithTransport(itr))
	if err != nil {
		s.logger.Error("Bug report: GitHub App disabled (failed to create client)", slog.Any("error", err))
		return false
	}
	return true
}

// IsAvailable returns whether the bug report service can create issues.
func (s *Service) IsAvailable() bool {
	return s.capabilities.GitHubApp
}

// Capabilities returns which external services are available.
func (s *Service) Capabilities() Capabilities {
	s.mu.Lock()
	defer s.mu.Unlock()
	return s.capabilities
}

// GetReport returns a report by ID, or nil if not found.
func (s *Service) GetReport(id string) *Report {
	s.mu.Lock()
	defer s.mu.Unlock()
	r := s.reports[id]
	if r == nil {
		return nil
	}
	copy := *r
	return &copy
}

func (s *Service) updateReport(id, status, message string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if r := s.reports[id]; r != nil {
		r.Status = status
		r.StatusMessage = message
	}
}

func (s *Service) completeReport(id, issueURL string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if r := s.reports[id]; r != nil {
		r.Status = "completed"
		r.StatusMessage = "Issue created"
		r.IssueURL = issueURL
	}
}

func (s *Service) failReport(id, message string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if r := s.reports[id]; r != nil {
		r.Status = "failed"
		r.StatusMessage = message
	}
}

// Reserve before reading multipart data to bound the number of images in memory.
func (s *Service) TryReserve() bool {
	select {
	case s.uploads <- struct{}{}:
		return true
	default:
		return false
	}
}

func (s *Service) Release() { <-s.uploads }

// SubmitBugReport takes ownership of the reservation until the upload finishes.
func (s *Service) SubmitBugReport(sub Submission) string {
	id := uuid.NewString()
	s.mu.Lock()
	s.reports[id] = &Report{ID: id, Status: "processing", StatusMessage: "Submitting feedback..."}
	s.mu.Unlock()
	go s.processBugReport(id, sub)
	return id
}

func (s *Service) processBugReport(id string, sub Submission) {
	defer s.Release()
	defer time.AfterFunc(15*time.Minute, func() {
		s.mu.Lock()
		delete(s.reports, id)
		s.mu.Unlock()
	})
	files := sub.files(id)
	var base string
	if len(files) > 0 {
		s.updateReport(id, "processing", "Saving private attachments...")
		ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
		var err error
		base, err = s.upload(ctx, id, files)
		cancel()
		if err != nil {
			s.failReport(id, "Could not save private attachments. Your report was not posted. Please try again.")
			s.logger.Error("Failed to upload issue attachments", slog.String("report_id", id), slog.Any("error", err))
			return
		}
	}
	s.updateReport(id, "processing", "Creating GitHub issue...")
	body := buildIssueBody(s.meta, sub, files, base)
	labels := buildLabels(sub.Tags)
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	issue, _, err := s.ghClient.Issues.Create(ctx, s.config.GitHubRepoOwner, s.config.GitHubRepoName, github.CreateIssueRequest{
		Title: sub.Title, Body: github.Ptr(body), Labels: labels,
	})
	if err != nil {
		s.failReport(id, "Failed to create GitHub issue")
		s.logger.Error("Failed to create GitHub issue", slog.String("report_id", id), slog.Any("error", err))
		return
	}
	s.completeReport(id, issue.GetHTMLURL())
	s.logger.Info("Feedback submitted", slog.String("report_id", id), slog.String("issue_url", issue.GetHTMLURL()), slog.Int("attachments", len(files)))
}

func buildLabels(tags []string) []string {
	labels := []string{"player-report"}
	for _, tag := range tags {
		switch tag {
		case "bug":
			labels = append(labels, "bug")
		case "feature-request":
			labels = append(labels, "enhancement")
		}
	}
	return labels
}

func loadConfig() Config {
	cfg := Config{
		GitHubPrivateKeyPath: "./private-key.pem",
		GitHubRepoOwner:      "openmars-app",
		GitHubRepoName:       "openmars",
	}

	if v := os.Getenv("GITHUB_APP_ID"); v != "" {
		if n, err := strconv.ParseInt(v, 10, 64); err == nil {
			cfg.GitHubAppID = n
		}
	}
	if v := os.Getenv("GITHUB_INSTALLATION_ID"); v != "" {
		if n, err := strconv.ParseInt(v, 10, 64); err == nil {
			cfg.GitHubInstallationID = n
		}
	}
	if v := os.Getenv("GITHUB_PRIVATE_KEY_PATH"); v != "" {
		cfg.GitHubPrivateKeyPath = v
	}
	if v := os.Getenv("GITHUB_REPO_OWNER"); v != "" {
		cfg.GitHubRepoOwner = v
	}
	if v := os.Getenv("GITHUB_REPO_NAME"); v != "" {
		cfg.GitHubRepoName = v
	}

	return cfg
}

// Use only a summary for the public issue. The game ID and player data stay private.
type gameDetails struct {
	ID               string `json:"id"`
	IsSpectator      bool   `json:"isSpectator"`
	Status           string `json:"status"`
	CurrentPhase     string `json:"currentPhase"`
	Generation       int    `json:"generation"`
	GlobalParameters struct {
		Temperature int `json:"temperature"`
		Oxygen      int `json:"oxygen"`
		Oceans      int `json:"oceans"`
		MaxOceans   int `json:"maxOceans"`
		Venus       int `json:"venus"`
	} `json:"globalParameters"`
	Settings struct {
		GameModeID string `json:"gameModeId"`
	} `json:"settings"`
}

func tableCell(text string) string {
	text = strings.Join(strings.Fields(text), " ")
	return strings.NewReplacer("|", "&#124;", "[", "&#91;", "]", "&#93;", "\\", "&#92;", "`", "&#96;").Replace(html.EscapeString(text))
}

func buildIssueBody(meta dto.MetaResponse, sub Submission, files []attachment, base string) string {
	var b strings.Builder
	b.WriteString("| Open Mars version | Server |")
	if sub.Author != "" {
		b.WriteString(" Reported by |")
	}
	b.WriteString("\n| --- | --- |")
	if sub.Author != "" {
		b.WriteString(" --- |")
	}
	fmt.Fprintf(&b, "\n| %s | %s |", tableCell(meta.Version), tableCell(meta.Name))
	if sub.Author != "" {
		fmt.Fprintf(&b, " %s |", tableCell(sub.Author))
	}
	b.WriteString("\n\n### User description\n\n")
	b.WriteString(sub.Description)
	b.WriteString("\n")
	if len(files) > 0 {
		b.WriteString("\n### Private attachments\n\n")
		for i, file := range files {
			label := "Game state (JSON, gzip)"
			if i < len(sub.Screenshots) {
				label = "Screenshot " + strconv.Itoa(i+1)
			}
			fmt.Fprintf(&b, "- [%s](%s%s)\n", label, base, file.Path)
		}
	}
	if g := sub.Game; g != nil {
		b.WriteString("\n<details>\n<summary>Game details</summary>\n\n")
		b.WriteString("| Generation | Phase | Status | Mode |\n| --- | --- | --- | --- |\n")
		fmt.Fprintf(&b, "| %d | %s | %s | %s |\n", g.Generation, tableCell(strings.ReplaceAll(g.CurrentPhase, "_", " ")), tableCell(g.Status), tableCell(g.Settings.GameModeID))
		p := g.GlobalParameters
		b.WriteString("\n| Temperature | Oxygen | Oceans | Venus |\n| --- | --- | --- | --- |\n")
		fmt.Fprintf(&b, "| %d°C | %d%% | %d/%d | %d%% |\n\n</details>\n", p.Temperature, p.Oxygen, p.Oceans, p.MaxOceans, p.Venus)
	}
	return b.String()
}
