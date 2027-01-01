package bugreport

import (
	"bytes"
	"compress/gzip"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"image"
	_ "image/jpeg"
	_ "image/png"
	"io"
	"net/http"
	"strings"

	"openmars/internal/delivery/dto"
)

const (
	MaxScreenshots      = 3
	MaxScreenshotBytes  = 3 << 20
	MaxGameBytes        = 2 << 20
	maxRawGameBytes     = 8 << 20
	maxScreenshotPixels = 9_000_000
)

var ErrTooLarge = errors.New("Report too large. Screenshots are limited to 3 MiB each and game state to 2 MiB compressed or 8 MiB uncompressed.")

// File names are assigned by the service, never taken from player input.
type attachment struct {
	Path     string `json:"path"`
	Contents []byte `json:"contents"`
}

type Submission struct {
	dto.FeedbackRequest
	Screenshots []attachment
	Game        *gameDetails
	snapshot    []byte
}

func (s *Submission) AddScreenshot(data []byte) error {
	invalid := errors.New("Choose a valid PNG or JPEG screenshot")
	cfg, format, err := image.DecodeConfig(bytes.NewReader(data))
	if err != nil || (format != "png" && format != "jpeg") {
		return invalid
	}
	if cfg.Width < 1 || cfg.Height < 1 || cfg.Width > maxScreenshotPixels/cfg.Height {
		return errors.New("Screenshots must be 9 megapixels or smaller")
	}
	if _, _, err := image.Decode(bytes.NewReader(data)); err != nil {
		return invalid
	}
	name := fmt.Sprintf("screenshot-%d.%s", len(s.Screenshots)+1, format)
	s.Screenshots = append(s.Screenshots, attachment{Path: name, Contents: data})
	return nil
}

// Store the player's view, excluding chat and any client-provided gzip metadata.
func (s *Submission) SetGameState(data []byte) error {
	invalid := errors.New("Invalid compressed game state")
	r, err := gzip.NewReader(bytes.NewReader(data))
	if err != nil {
		return invalid
	}
	defer func() { _ = r.Close() }()
	raw, err := io.ReadAll(io.LimitReader(r, maxRawGameBytes+1))
	if err != nil {
		return invalid
	}
	if len(raw) > maxRawGameBytes {
		return ErrTooLarge
	}
	var game gameDetails
	if json.Unmarshal(raw, &game) != nil || strings.TrimSpace(game.ID) == "" || game.IsSpectator {
		return invalid
	}
	if len(game.Status) > 100 || len(game.CurrentPhase) > 100 || len(game.Settings.GameModeID) > 100 {
		return invalid
	}
	var fields map[string]json.RawMessage
	if json.Unmarshal(raw, &fields) != nil {
		return invalid
	}
	for name := range fields {
		if strings.EqualFold(name, "chatMessages") {
			delete(fields, name)
		}
	}
	var buf bytes.Buffer
	writer := gzip.NewWriter(&buf)
	if err := json.NewEncoder(writer).Encode(fields); err != nil {
		return invalid
	}
	if err := writer.Close(); err != nil {
		return invalid
	}
	if buf.Len() > MaxGameBytes {
		return ErrTooLarge
	}
	s.Game = &game
	s.snapshot = buf.Bytes()
	return nil
}

func (s *Submission) files(id string) []attachment {
	files := make([]attachment, 0, len(s.Screenshots)+1)
	for _, file := range s.Screenshots {
		file.Path = id + "/" + file.Path
		files = append(files, file)
	}
	if s.Game != nil {
		files = append(files, attachment{Path: id + "/game-state.json.gz", Contents: s.snapshot})
	}
	return files
}

// Commit all files together. Bind the write to the exact private branch we checked
// and its current head, so concurrent reports cannot overwrite one another.
func (s *Service) upload(ctx context.Context, id string, files []attachment) (string, error) {
	const lookup = `query($owner:String!) { repository(owner:$owner,name:"reports") { nameWithOwner visibility defaultBranchRef { id target { oid } } } }`
	const mutation = `mutation($input: CreateCommitOnBranchInput!) { createCommitOnBranch(input:$input) { commit { oid } } }`
	for attempt := 0; attempt < 3; attempt++ {
		var head struct {
			Repository struct {
				NameWithOwner, Visibility string
				DefaultBranchRef          struct {
					ID     string
					Target struct{ OID string }
				}
			}
		}
		if err := s.graphQL(ctx, lookup, map[string]any{"owner": s.config.GitHubRepoOwner}, &head); err != nil {
			return "", err
		}
		repo := head.Repository
		ref := repo.DefaultBranchRef
		if repo.NameWithOwner != s.config.GitHubRepoOwner+"/reports" || repo.Visibility != "PRIVATE" || ref.ID == "" || ref.Target.OID == "" {
			return "", errors.New("private report storage is unavailable")
		}
		input := map[string]any{
			"branch":          map[string]string{"id": ref.ID},
			"expectedHeadOid": ref.Target.OID,
			"message":         map[string]string{"headline": "Add attachments for report " + id},
			"fileChanges":     map[string]any{"additions": files},
		}
		var result struct {
			CreateCommitOnBranch struct{ Commit struct{ OID string } }
		}
		err := s.graphQL(ctx, mutation, map[string]any{"input": input}, &result)
		if errors.Is(err, errStaleHead) {
			continue
		}
		if err != nil {
			return "", err
		}
		oid := result.CreateCommitOnBranch.Commit.OID
		if oid == "" {
			return "", errors.New("missing attachment commit")
		}
		return "https://github.com/" + repo.NameWithOwner + "/blob/" + oid + "/", nil
	}
	return "", errStaleHead
}

var errStaleHead = errors.New("report branch changed during upload")

func (s *Service) graphQL(ctx context.Context, query string, vars map[string]any, data any) error {
	req, err := s.ghClient.NewRequest(ctx, http.MethodPost, "graphql", map[string]any{"query": query, "variables": vars})
	if err != nil {
		return err
	}
	result := struct {
		Data   any
		Errors []struct{ Type string }
	}{Data: data}
	if _, err := s.ghClient.Do(req, &result); err != nil {
		return err
	}
	if len(result.Errors) > 0 {
		if result.Errors[0].Type == "STALE_DATA" {
			return errStaleHead
		}
		return fmt.Errorf("GitHub attachment request failed (%s)", result.Errors[0].Type)
	}
	return nil
}
