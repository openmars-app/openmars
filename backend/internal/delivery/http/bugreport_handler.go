package http

import (
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"strings"
	"unicode/utf8"

	"openmars/internal/delivery/dto"
	"openmars/internal/service/bugreport"

	"github.com/gorilla/mux"
)

// BugReportHandler handles HTTP requests for bug reports.
type BugReportHandler struct {
	*BaseHandler
	service *bugreport.Service
}

// NewBugReportHandler creates a new bug report handler.
func NewBugReportHandler(service *bugreport.Service) *BugReportHandler {
	return &BugReportHandler{
		BaseHandler: NewBaseHandler(),
		service:     service,
	}
}

// GetStatus handles GET /api/v1/bugs/status.
func (h *BugReportHandler) GetStatus(w http.ResponseWriter, r *http.Request) {
	h.logger.Debug("GET /api/v1/bugs/status")

	resp := dto.FeedbackStatusResponse{
		Available: h.service.IsAvailable(),
	}
	if !resp.Available {
		resp.Reason = "GitHub App not configured"
	}
	h.WriteJSONResponse(w, http.StatusOK, resp)
}

// SubmitBugReport handles POST /api/v1/bugs.
func (h *BugReportHandler) SubmitBugReport(w http.ResponseWriter, r *http.Request) {
	h.logger.Debug("POST /api/v1/bugs")

	if !h.service.IsAvailable() {
		h.WriteErrorResponse(w, http.StatusServiceUnavailable, "Bug reporting is not available")
		return
	}

	if !h.service.TryReserve() {
		h.WriteErrorResponse(w, http.StatusTooManyRequests, "Other reports are uploading. Try again shortly.")
		return
	}
	submission, err := readFeedback(w, r)
	if err != nil {
		h.service.Release()
		code := http.StatusBadRequest
		if errors.Is(err, bugreport.ErrTooLarge) {
			code = http.StatusRequestEntityTooLarge
		}
		h.WriteErrorResponse(w, code, err.Error())
		return
	}
	id := h.service.SubmitBugReport(submission)
	report := h.service.GetReport(id)

	h.WriteJSONResponse(w, http.StatusAccepted, dto.FeedbackResponse{
		Report: toReportDto(report),
	})
}

// Read each part once, without spooling untrusted uploads to disk.
func readFeedback(w http.ResponseWriter, r *http.Request) (bugreport.Submission, error) {
	var sub bugreport.Submission
	const maxFields = 256 << 10
	const maxRequest = bugreport.MaxScreenshots*bugreport.MaxScreenshotBytes + bugreport.MaxGameBytes + maxFields + (64 << 10)
	if r.ContentLength > maxRequest {
		return sub, bugreport.ErrTooLarge
	}
	r.Body = http.MaxBytesReader(w, r.Body, maxRequest)
	form, err := r.MultipartReader()
	if err != nil {
		return sub, errors.New("Expected a multipart report")
	}
	var hasReport bool
	for {
		part, err := form.NextPart()
		if errors.Is(err, io.EOF) {
			break
		}
		if err != nil {
			return sub, multipartError(err)
		}
		name := part.FormName()
		var maxSize int
		switch name {
		case "report":
			if hasReport {
				return sub, errors.New("Duplicate report")
			}
			hasReport = true
			maxSize = maxFields
		case "screenshot":
			if len(sub.Screenshots) >= bugreport.MaxScreenshots {
				return sub, errors.New("Choose up to 3 screenshots")
			}
			maxSize = bugreport.MaxScreenshotBytes
		case "gameState":
			if sub.Game != nil {
				return sub, errors.New("Duplicate game state")
			}
			maxSize = bugreport.MaxGameBytes
		default:
			return sub, errors.New("Unexpected report field")
		}
		data, err := io.ReadAll(io.LimitReader(part, int64(maxSize)+1))
		if err != nil {
			return sub, multipartError(err)
		}
		if len(data) > maxSize {
			return sub, bugreport.ErrTooLarge
		}
		switch name {
		case "report":
			if err := json.Unmarshal(data, &sub.FeedbackRequest); err != nil {
				return sub, errors.New("Invalid report fields")
			}
		case "screenshot":
			if err := sub.AddScreenshot(data); err != nil {
				return sub, err
			}
		case "gameState":
			if err := sub.SetGameState(data); err != nil {
				return sub, err
			}
		}
	}
	sub.Title = strings.TrimSpace(sub.Title)
	sub.Description = strings.TrimSpace(sub.Description)
	sub.Author = strings.TrimSpace(sub.Author)
	if sub.Title == "" || sub.Description == "" {
		return sub, errors.New("Title and description are required")
	}
	if utf8.RuneCountInString(sub.Title) > 200 || utf8.RuneCountInString(sub.Description) > 30000 || utf8.RuneCountInString(sub.Author) > 100 {
		return sub, errors.New("A report field exceeds its character limit")
	}
	return sub, nil
}

func multipartError(err error) error {
	var limit *http.MaxBytesError
	if errors.As(err, &limit) {
		return bugreport.ErrTooLarge
	}
	return errors.New("Invalid attachment data")
}

// GetReport handles GET /api/v1/bugs/{id}.
func (h *BugReportHandler) GetReport(w http.ResponseWriter, r *http.Request) {
	id := mux.Vars(r)["id"]

	report := h.service.GetReport(id)
	if report == nil {
		h.WriteErrorResponse(w, http.StatusNotFound, "Bug report not found")
		return
	}

	h.WriteJSONResponse(w, http.StatusOK, dto.FeedbackResponse{
		Report: toReportDto(report),
	})
}

func toReportDto(r *bugreport.Report) dto.FeedbackDto {
	return dto.FeedbackDto{
		ID:            r.ID,
		Status:        r.Status,
		StatusMessage: r.StatusMessage,
		IssueURL:      r.IssueURL,
	}
}
