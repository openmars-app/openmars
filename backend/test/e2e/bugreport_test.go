package e2e_test

import (
	"bytes"
	"compress/gzip"
	"crypto/rand"
	"crypto/rsa"
	"crypto/x509"
	"encoding/json"
	"encoding/pem"
	"fmt"
	"image"
	"image/png"
	"io"
	"mime/multipart"
	"net/http"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"openmars/test/e2e/harness"
	"openmars/test/testutil"
)

// Capture the actual GitHub request, including the installation login, without network access.
type issueTransport struct {
	issues  chan testIssue
	uploads chan []testFile
	public  atomic.Bool
	stale   atomic.Bool
}

type testIssue struct {
	Title, Body string
	Labels      []string
}

type testFile struct {
	Path     string
	Contents []byte
}

func (tr *issueTransport) RoundTrip(req *http.Request) (*http.Response, error) {
	if req.Body != nil {
		defer func() { _ = req.Body.Close() }()
	}
	var reply string
	switch req.URL.Path {
	case "/app/installations/1/access_tokens":
		reply = `{"token":"test","expires_at":"2099-01-01T00:00:00Z"}`
	case "/graphql":
		var op struct {
			Query     string
			Variables struct {
				Input struct {
					ExpectedHeadOid string
					Branch          struct{ ID string }
					FileChanges     struct{ Additions []testFile }
				}
			}
		}
		if err := json.NewDecoder(req.Body).Decode(&op); err != nil {
			return nil, err
		}
		if strings.Contains(op.Query, "createCommitOnBranch") {
			in := op.Variables.Input
			if in.ExpectedHeadOid != "head" || in.Branch.ID != "branch" {
				return nil, fmt.Errorf("wrong target branch")
			}
			if tr.stale.Swap(false) {
				reply = `{"errors":[{"type":"STALE_DATA"}]}`
				break
			}
			tr.uploads <- in.FileChanges.Additions
			reply = `{"data":{"createCommitOnBranch":{"commit":{"oid":"saved"}}}}`
		} else {
			visibility := "PRIVATE"
			if tr.public.Load() {
				visibility = "PUBLIC"
			}
			reply = fmt.Sprintf(`{"data":{"repository":{"nameWithOwner":"openmars-app/reports","visibility":"%s","defaultBranchRef":{"id":"branch","target":{"oid":"head"}}}}}`, visibility)
		}
	case "/repos/openmars-app/openmars/issues":
		var issue testIssue
		if err := json.NewDecoder(req.Body).Decode(&issue); err != nil {
			return nil, err
		}
		tr.issues <- issue
		reply = `{"html_url":"https://example.org/issues/1"}`
	default:
		return nil, fmt.Errorf("unexpected GitHub request %s", req.URL.Path)
	}
	return &http.Response{StatusCode: http.StatusCreated, Header: http.Header{}, Body: io.NopCloser(strings.NewReader(reply)), Request: req}, nil
}

func TestHTTP_IssueReports(t *testing.T) {
	key, err := rsa.GenerateKey(rand.Reader, 2048)
	testutil.AssertNoError(t, err, "generate test key")
	file := filepath.Join(t.TempDir(), "test.pem")
	block := &pem.Block{Type: "RSA PRIVATE KEY", Bytes: x509.MarshalPKCS1PrivateKey(key)}
	testutil.AssertNoError(t, os.WriteFile(file, pem.EncodeToMemory(block), 0600), "write test key")
	t.Setenv("GITHUB_PRIVATE_KEY_PATH", file)
	t.Setenv("GITHUB_APP_ID", "1")
	t.Setenv("GITHUB_INSTALLATION_ID", "1")
	t.Setenv("GITHUB_REPO_OWNER", "openmars-app")
	t.Setenv("GITHUB_REPO_NAME", "openmars")
	issues := make(chan testIssue, 1)
	transport := http.DefaultTransport
	tr := &issueTransport{issues: issues, uploads: make(chan []testFile, 2)}
	http.DefaultTransport = tr
	t.Cleanup(func() { http.DefaultTransport = transport })
	srv := harness.Start(t)
	http.DefaultTransport = transport

	send := func(fields string, state []byte, shots ...[]byte) (int, string) {
		t.Helper()
		var body bytes.Buffer
		form := multipart.NewWriter(&body)
		testutil.AssertNoError(t, form.WriteField("report", fields), "report")
		file := func(name string, data []byte) {
			f, err := form.CreateFormFile(name, "user-provided-name")
			testutil.AssertNoError(t, err, "create file")
			_, err = f.Write(data)
			testutil.AssertNoError(t, err, "encode file")
		}
		if state != nil {
			file("gameState", state)
		}
		for _, shot := range shots {
			file("screenshot", shot)
		}
		testutil.AssertNoError(t, form.Close(), "finish form")
		resp, err := http.Post(srv.URL+"/api/v1/bugs", form.FormDataContentType(), &body)
		testutil.AssertNoError(t, err, "submit")
		defer func() { _ = resp.Body.Close() }()
		var reply struct{ Report struct{ ID string } }
		testutil.AssertNoError(t, json.NewDecoder(resp.Body).Decode(&reply), "parse response")
		return resp.StatusCode, reply.Report.ID
	}
	awaitStatus := func(id, want string) {
		t.Helper()
		deadline := time.Now().Add(harness.Timeout())
		for time.Now().Before(deadline) {
			var result struct{ Report struct{ Status string } }
			code := srv.Request(t, http.MethodGet, "/api/v1/bugs/"+id, nil, &result)
			testutil.AssertEqual(t, http.StatusOK, code, "get report")
			if result.Report.Status != "processing" {
				testutil.AssertEqual(t, want, result.Report.Status, "final report status")
				return
			}
		}
		t.Fatal("report never completed")
	}
	nextIssue := func(id string, labels ...string) string {
		t.Helper()
		// The transport captures the request while the upload slot is still in use.
		awaitStatus(id, "completed")
		select {
		case issue := <-issues:
			testutil.AssertEqual(t, "Test", issue.Title, "keep the player's title unchanged")
			testutil.AssertTrue(t, slices.Equal(issue.Labels, labels), fmt.Sprintf("expected labels %v, got %v", labels, issue.Labels))
			return issue.Body
		default:
			t.Fatal("no issue request")
			return ""
		}
	}
	compress := func(raw string) []byte {
		var buf bytes.Buffer
		w := gzip.NewWriter(&buf)
		_, err := io.WriteString(w, raw)
		testutil.AssertNoError(t, err, "write state")
		testutil.AssertNoError(t, w.Close(), "compress state")
		return buf.Bytes()
	}
	var pic bytes.Buffer
	testutil.AssertNoError(t, png.Encode(&pic, image.NewRGBA(image.Rect(0, 0, 10, 10))), "screenshot")
	shot := pic.Bytes()
	const report = `{"title":"Test","description":"The menu flickers.","author":"  ","version":"spoofed"}`
	for _, req := range []string{`{"title":"   ","description":"Broken"}`, `{"title":"Broken","description":"   "}`} {
		code, _ := send(req, nil)
		testutil.AssertEqual(t, http.StatusBadRequest, code, "required fields")
	}
	code, id := send(report, nil)
	testutil.AssertEqual(t, http.StatusAccepted, code, "text only")
	body := nextIssue(id, "player-report")
	testutil.AssertEqual(t, "| Open Mars version | Server |\n| --- | --- |\n| test | test |\n\n### User description\n\nThe menu flickers.\n", body, "anonymous menu report")
	testutil.AssertEqual(t, 0, len(tr.uploads), "no files")
	code, id = send(`{"title":"Test","description":"Show a preview.","tags":["feature-request"]}`, nil)
	testutil.AssertEqual(t, http.StatusAccepted, code, "feature request")
	nextIssue(id, "player-report", "enhancement")

	for _, bad := range [][]byte{[]byte("bad"), compress("[]"), compress(`{"id":"test","isSpectator":true}`)} {
		code, _ = send(report, bad)
		testutil.AssertEqual(t, http.StatusBadRequest, code, "reject invalid game")
	}
	for _, bad := range [][][]byte{{shot, shot, shot, shot}, {[]byte("not an image")}, {shot[:34]}} {
		code, _ = send(report, nil, bad...)
		testutil.AssertEqual(t, http.StatusBadRequest, code, "reject invalid screenshots")
	}
	code, _ = send(report, nil, make([]byte, 3<<20+1))
	testutil.AssertEqual(t, http.StatusRequestEntityTooLarge, code, "oversized screenshot")
	code, _ = send(report, compress(strings.Repeat("x", 8<<20+1)))
	testutil.AssertEqual(t, http.StatusRequestEntityTooLarge, code, "oversized inflated state")

	tr.stale.Store(true) // The other server commits a report first.
	state := compress(`{"id":"game-1","generation":4,"currentPhase":"action","currentPlayer":{"name":"Alex","cards":[{"name":"Private card"}]},"chatMessages":[{"message":"Private chat"}]}`)
	code, id = send(`{"title":"Test","description":"The board froze.","author":" Alex ","tags":["bug"]}`, state, shot)
	testutil.AssertEqual(t, http.StatusAccepted, code, "submit with files")
	body = nextIssue(id, "player-report", "bug")
	testutil.AssertTrue(t, strings.HasPrefix(body, "| Open Mars version | Server | Reported by |"), "version first")
	testutil.AssertTrue(t, strings.Contains(body, "\n\n### User description\n\nThe board froze.\n\n### Private attachments"), "description before links")
	for _, want := range []string{"Reported by", "Alex", "Game details", "Generation", "action", "### Private attachments", "https://github.com/openmars-app/reports/blob/saved/" + id + "/screenshot-1.png", "game-state.json.gz"} {
		testutil.AssertTrue(t, strings.Contains(body, want), "expected "+want+" in "+body)
	}
	for _, hidden := range []string{"Private chat", "Private card", "user-provided-name", " · ", "game-1"} {
		testutil.AssertFalse(t, strings.Contains(body, hidden), "exclude "+hidden)
	}
	files := <-tr.uploads
	testutil.AssertEqual(t, 2, len(files), "files committed together")
	testutil.AssertTrue(t, bytes.Equal(files[0].Contents, shot), "screenshot bytes")
	reader, err := gzip.NewReader(bytes.NewReader(files[1].Contents))
	testutil.AssertNoError(t, err, "open gzip")
	raw, err := io.ReadAll(reader)
	testutil.AssertNoError(t, err, "read gzip")
	testutil.AssertNoError(t, reader.Close(), "close gzip")
	testutil.AssertTrue(t, strings.Contains(string(raw), "Private card") && !strings.Contains(string(raw), "Private chat"), "private player view without chat")

	tr.public.Store(true)
	code, id = send(report, nil, shot)
	testutil.AssertEqual(t, http.StatusAccepted, code, "process attachment")
	awaitStatus(id, "failed")
	testutil.AssertEqual(t, 0, len(tr.uploads), "no uploads to public repo")
	testutil.AssertEqual(t, 0, len(issues), "no partial issue")
}
