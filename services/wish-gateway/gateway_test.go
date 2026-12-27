package main

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

const input = `{"surfaceId":"wish-test","prompt":"做一个喝水计数器"}`
const heading = `{"surfaceUpdate":{"surfaceId":"wish-test","components":[{"id":"root","component":{"Column":{"children":{"explicitList":[]}}}}]}}`
const begin = `{"beginRendering":{"surfaceId":"wish-test","root":"root"}}`
const done = "data: [DONE]\n\n"

func mustGateway(t *testing.T) *gateway {
	t.Helper()
	for _, key := range []string{"TANDEM_MODEL_URL", "TANDEM_MODEL_API_KEY", "TANDEM_MODEL_NAME"} {
		t.Setenv(key, "")
	}
	g, err := newGateway()
	if err != nil {
		t.Fatal(err)
	}
	return g
}

func post(g *gateway, body string) *httptest.ResponseRecorder {
	out := httptest.NewRecorder()
	g.ServeHTTP(out, httptest.NewRequest("POST", "/api/wishes", strings.NewReader(body)))
	return out
}
func TestLimits(t *testing.T) {
	g := mustGateway(t)
	for _, body := range []string{`null`, `{"surfaceId":"other","prompt":"hello"}`, `{"surfaceId":"wish-test","prompt":" "}`, `{"surfaceId":"wish-test","prompt":"x","components":null}`, input + strings.Repeat(" ", 262144)} {
		if got := post(g, body); got.Code != 400 {
			t.Errorf("expected 400, got %d", got.Code)
		}
	}
	for len(g.workers) < cap(g.workers) {
		g.workers <- struct{}{}
	}
	if post(g, input).Code != 503 {
		t.Fatal("overloaded gateway accepted request")
	}
	var b bounded
	if _, err := io.Copy(&b, strings.NewReader(strings.Repeat("x", maxBytes+1))); err == nil {
		t.Fatal("node output limit ignored")
	}
}
func TestLocal(t *testing.T) {
	g := mustGateway(t)
	if g.node == "" {
		t.Skip("node unavailable")
	}
	t.Setenv("NODE_OPTIONS", "--invalid-option-from-host")
	got := post(g, input)
	body := got.Body.String()
	if got.Code != 200 || !got.Flushed || !strings.Contains(body, "TandemCounter") || !strings.HasSuffix(body, "{\"done\":true}\n") {
		t.Fatal(got.Code, body)
	}
	if post(g, `{"surfaceId":"wish-test","prompt":"?"}`).Code != 422 {
		t.Fatal("unsupported prompt should fail")
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if g.local(ctx, []byte(input), func([]byte) error { return nil }) == nil {
		t.Fatal("generated after cancellation")
	}
}

func event(delta string) string {
	s, _ := json.Marshal(delta)
	return fmt.Sprintf("data: {\"choices\":[{\"delta\":{\"content\":%s}}]}\n\n", s)
}

type roundTrip func(*http.Request) (*http.Response, error)

func (r roundTrip) RoundTrip(req *http.Request) (*http.Response, error) { return r(req) }

func TestSSE(t *testing.T) {
	g := mustGateway(t)
	g.modelURL = "https://example.invalid/completions"
	g.key = "test-key"
	prefix := event(heading[:13]) + event(heading[13:]+"\n")
	cases := []struct {
		name, sse string
		status    int
		success   bool
	}{
		{"split across deltas", prefix + event(begin) + done, 200, true},
		{"stop without newline", prefix + event(begin) + "data: {\"choices\":[{\"finish_reason\":\"stop\"}]}\n", 200, true},
		{"length finish", prefix + "data: {\"choices\":[{\"finish_reason\":\"length\"}]}\n", 200, false},
		{"cut", prefix, 200, false},
		{"other window", event(strings.ReplaceAll(heading, "wish-test", "wish-other")) + done, 502, false},
		{"bad operation", event(`{"deleteSurface":{"surfaceId":"wish-test"}}`) + done, 502, false},
		{"bad action", event(`{"surfaceUpdate":{"surfaceId":"wish-test","components":[{"id":"x","component":{"Button":{"action":{"name":"invalid"}}}}]}}`) + done, 502, false},
		{"unknown component", event(strings.ReplaceAll(heading, "Column", "Unsupported")) + done, 502, false},
		{"late invalid", prefix + event("not json") + done, 200, false},
		{"oversized frame", event(strings.Repeat("x", maxLine+1)) + done, 502, false},
		{"empty", done, 502, false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			g.client.Transport = roundTrip(func(req *http.Request) (*http.Response, error) {
				if req.Header.Get("Authorization") != "Bearer test-key" {
					t.Fatal("missing credentials")
				}
				return &http.Response{StatusCode: 200, Body: io.NopCloser(strings.NewReader(tc.sse))}, nil
			})
			got := post(g, input)
			b := got.Body.String()
			if got.Code != tc.status || strings.Contains(b, `"done":true`) != tc.success || strings.Contains(b, `"error"`) == tc.success || strings.Contains(b, "test-key") {
				t.Fatal(got.Code, b)
			}
		})
	}
}

func TestEndpoint(t *testing.T) {
	g := mustGateway(t)
	g.modelURL = "https://example.invalid/completions"
	calls := 0
	g.client.Transport = roundTrip(func(req *http.Request) (*http.Response, error) {
		calls++
		return &http.Response{StatusCode: 307, Header: http.Header{"Location": []string{"https://redirect.invalid/"}}, Body: io.NopCloser(strings.NewReader("do not echo"))}, nil
	})
	got := post(g, input)
	if got.Code != 502 || calls != 1 || strings.Contains(got.Body.String(), "do not echo") {
		t.Fatal("redirect policy failed")
	}
	t.Setenv("TANDEM_MODEL_NAME", "test")
	for _, endpoint := range []string{"http://example.invalid", "https://name:pw@example.invalid", "https://example.invalid/#fragment", "file:///tmp/example"} {
		t.Setenv("TANDEM_MODEL_URL", endpoint)
		if _, err := newGateway(); err == nil {
			t.Error("bad endpoint accepted")
		}
	}
	t.Setenv("LISTEN_FDS", "")
	if _, err := listen(""); err == nil {
		t.Fatal("listener must be explicit")
	}
	if _, err := listen("0.0.0.0:1234"); err == nil {
		t.Fatal("public network address accepted")
	}
}
