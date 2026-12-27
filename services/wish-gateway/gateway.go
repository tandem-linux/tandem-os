package main

import (
	"bytes"
	"context"
	_ "embed"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"os"
	"os/exec"
	"regexp"
	"strings"
	"time"
	"unicode/utf8"
)

//go:embed wish-engine.mjs
var engine string

//go:embed instructions.txt
var instructions string

const runLocal = `
let data = ''; for await (const part of process.stdin.setEncoding('utf8')) data += part;
try { process.stdout.write(JSON.stringify(planWish(JSON.parse(data)))); }
catch { process.exitCode=2; }
`

type gateway struct {
	modelURL, model, key, node string
	client                     *http.Client
	workers                    chan struct{}
}

func newGateway() (*gateway, error) {
	g := &gateway{
		modelURL: os.Getenv("TANDEM_MODEL_URL"), model: os.Getenv("TANDEM_MODEL_NAME"), key: os.Getenv("TANDEM_MODEL_API_KEY"),
		workers: make(chan struct{}, 4),
		client: &http.Client{
			Timeout: 45 * time.Second,
			Transport: &http.Transport{MaxConnsPerHost: 4, MaxIdleConns: 2, IdleConnTimeout: 30 * time.Second,
				MaxResponseHeaderBytes: 32768, TLSHandshakeTimeout: 10 * time.Second},
			CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
		},
	}
	if g.modelURL == "" && g.model == "" {
		g.node, _ = exec.LookPath("node")
		return g, nil
	}
	u, err := url.Parse(g.modelURL)
	if err != nil || strings.TrimSpace(g.model) == "" || u.Hostname() == "" || u.User != nil || u.Fragment != "" ||
		!(u.Scheme == "https" || u.Scheme == "http" && (net.ParseIP(u.Hostname()).IsLoopback() || u.Hostname() == "localhost")) {
		return nil, errors.New("set TANDEM_MODEL_URL (HTTPS or local HTTP) and TANDEM_MODEL_NAME together")
	}
	return g, nil
}

var sid = regexp.MustCompile(`^wish-[a-zA-Z0-9_-]{1,70}$`)

func parse(body io.Reader) (string, []byte, error) {
	b, err := io.ReadAll(io.LimitReader(body, 262145))
	var in map[string]any
	if err != nil || len(b) > 262144 || !utf8.Valid(b) || json.Unmarshal(b, &in) != nil {
		return "", nil, errInvalid
	}
	id, _ := in["surfaceId"].(string)
	prompt, _ := in["prompt"].(string)
	if !sid.MatchString(id) || strings.TrimSpace(prompt) == "" || utf8.RuneCountInString(prompt) > 800 {
		return "", nil, errInvalid
	}
	if c, exists := in["components"]; exists {
		if parts, ok := c.([]any); !ok || len(parts) > 160 {
			return "", nil, errInvalid
		}
	}
	// Do not introduce a generic proxy for arbitrary fields.
	for k := range in {
		switch k {
		case "prompt", "surfaceId", "components", "data", "hostTitle":
		default:
			delete(in, k)
		}
	}
	normalized, err := json.Marshal(in)
	return id, normalized, err
}

func jsonError(w http.ResponseWriter, status int, msg string) {
	w.WriteHeader(status)
	json.NewEncoder(w).Encode(map[string]string{"error": msg})
}

func (g *gateway) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	if r.Header.Get("Origin") != "" {
		jsonError(w, 403, "不接受浏览器发起的跨站请求。")
		return
	}
	if r.Method == "GET" && r.URL.Path == "/api/engine" {
		mode := "local"
		if g.modelURL != "" {
			mode = "model"
		}
		fmt.Fprintf(w, "{\"engine\":%q,\"stream\":true}\n", mode)
		return
	}
	if r.Method != "POST" || r.URL.Path != "/api/wishes" {
		jsonError(w, 404, "接口不存在。")
		return
	}
	select {
	case g.workers <- struct{}{}:
		defer func() { <-g.workers }()
	default:
		jsonError(w, 503, "生成任务较多，请稍后重试。")
		return
	}
	id, body, err := parse(r.Body)
	if err != nil {
		jsonError(w, 400, "请求格式无效。")
		return
	}
	stream := &output{writer: w, target: id}
	if g.modelURL != "" {
		err = g.complete(r.Context(), body, stream.emit)
	} else {
		if g.node == "" {
			jsonError(w, 503, "本地服务未安装 Node.js。")
			return
		}
		err = g.local(r.Context(), body, stream.emit)
	}
	if !stream.started {
		if errors.Is(err, errUnsupported) {
			jsonError(w, 422, "本地规则支持清单、计时器、计数器和便签。")
			return
		}
		jsonError(w, 502, "服务未返回有效的界面。")
		return
	}
	if err != nil {
		io.WriteString(w, "{\"error\":\"生成流中断，请再试一次。\"}\n")
		return
	}
	io.WriteString(w, "{\"done\":true}\n")
}

var errUnsupported = errors.New("unsupported wish")

type bounded struct{ buf bytes.Buffer }

func (b *bounded) Write(p []byte) (int, error) {
	if len(p) > maxBytes-b.buf.Len() {
		return 0, errInvalid
	}
	return b.buf.Write(p)
}

func (g *gateway) local(ctx context.Context, body []byte, emit func([]byte) error) error {
	ctx, cancel := context.WithTimeout(ctx, 6*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, g.node, "--max-old-space-size=64", "--input-type=module", "-e", engine+runLocal)
	cmd.Env = []string{"LANG=C.UTF-8"}
	cmd.Stdin = bytes.NewReader(body)
	var buf bounded
	cmd.Stdout = &buf
	// Node receives no API key, inherited NODE_OPTIONS, desktop state or request in argv.
	if err := cmd.Run(); err != nil {
		if cmd.ProcessState != nil && cmd.ProcessState.ExitCode() == 2 {
			return errUnsupported
		}
		return err
	}
	var parts []json.RawMessage
	if err := json.Unmarshal(buf.buf.Bytes(), &parts); err != nil {
		return err
	}
	for i, b := range parts {
		if i > 0 {
			select {
			case <-ctx.Done():
				return ctx.Err()
			case <-time.After(150 * time.Millisecond):
			}
		}
		if err := emit(b); err != nil {
			return err
		}
	}
	return nil
}

func (g *gateway) complete(ctx context.Context, body []byte, emit func([]byte) error) error {
	payload, err := json.Marshal(map[string]any{"model": g.model, "stream": true, "messages": []map[string]string{
		{"role": "system", "content": instructions}, {"role": "user", "content": string(body)},
	}})
	if err != nil {
		return err
	}
	req, err := http.NewRequestWithContext(ctx, "POST", g.modelURL, bytes.NewReader(payload))
	if err != nil {
		return err
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Accept", "text/event-stream")
	if g.key != "" {
		req.Header.Set("Authorization", "Bearer "+g.key)
	}
	resp, err := g.client.Do(req)
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return errInvalid
	}
	return readSSE(resp.Body, emit)
}
