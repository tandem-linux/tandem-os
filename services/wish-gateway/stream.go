package main

import (
	"bufio"
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"regexp"
	"unicode/utf8"
)

const (
	maxBytes = 1 << 20
	maxLine  = 128 << 10
)

var errInvalid = errors.New("invalid A2UI stream")
var componentID = regexp.MustCompile(`^[A-Za-z0-9_-]{1,80}$`)

type output struct {
	writer  http.ResponseWriter
	target  string
	written int
	started bool
}

func validComponent(c any) bool {
	item, _ := c.(map[string]any)
	id, _ := item["id"].(string)
	parts, _ := item["component"].(map[string]any)
	if !componentID.MatchString(id) || len(parts) != 1 {
		return false
	}
	for kind, content := range parts {
		fields, ok := content.(map[string]any)
		if !ok {
			return false
		}
		switch kind {
		case "Text", "TextField", "CheckBox", "Column", "Divider", "TandemTimer", "TandemCounter", "TandemAddTask":
			return true
		case "Button":
			action, _ := fields["action"].(map[string]any)
			return action["name"] == "save_record" || action["name"] == "clear_fields"
		}
	}
	return false
}

// Validate before flushing the first line. A later failure terminates with
// {"error":...} instead of {"done":true}, so the Qt client rolls back.
func (o *output) emit(b []byte) error {
	var frame map[string]map[string]any
	if len(b) > maxLine || !utf8.Valid(b) || json.Unmarshal(b, &frame) != nil || len(frame) != 1 {
		return errInvalid
	}
	for op, fields := range frame {
		if fields["surfaceId"] != o.target {
			return errInvalid
		}
		switch op {
		case "surfaceUpdate":
			parts, ok := fields["components"].([]any)
			if !ok || len(parts) > 160 {
				return errInvalid
			}
			for _, c := range parts {
				if !validComponent(c) {
					return errInvalid
				}
			}
		case "beginRendering":
			if fields["root"] != "root" {
				return errInvalid
			}
		case "dataModelUpdate":
			entries, ok := fields["contents"].([]any)
			if !ok || len(entries) > 160 {
				return errInvalid
			}
		default:
			return errInvalid
		}
	}
	normalized, err := json.Marshal(frame)
	if err != nil || len(normalized) > maxLine || len(normalized)+1+o.written > maxBytes-128 {
		return errInvalid
	}
	if !o.started {
		o.writer.Header().Set("Content-Type", "application/x-ndjson; charset=utf-8")
		o.writer.Header().Set("X-Accel-Buffering", "no")
		o.started = true
	}
	n, err := o.writer.Write(append(normalized, '\n'))
	o.written += n
	if err != nil {
		return err
	}
	return http.NewResponseController(o.writer).Flush()
}

type chunk struct {
	Error   json.RawMessage `json:"error"`
	Choices []struct {
		Finish string `json:"finish_reason"`
		Delta  struct {
			Content   string          `json:"content"`
			ToolCalls json.RawMessage `json:"tool_calls"`
		} `json:"delta"`
	} `json:"choices"`
}

// OpenAI-compatible streams use a JSON object per data line. The generated
// NDJSON line may itself be split across many deltas.
func readSSE(in io.Reader, emit func([]byte) error) error {
	raw := &io.LimitedReader{R: in, N: 8 * maxBytes}
	scan := bufio.NewScanner(raw)
	scan.Buffer(make([]byte, 16<<10), 2*maxBytes)
	var pending []byte
	total := 0
	complete := false
	for scan.Scan() {
		blob, ok := bytes.CutPrefix(scan.Bytes(), []byte("data:"))
		if !ok {
			continue
		}
		blob = bytes.TrimSpace(blob)
		if len(blob) == 0 {
			continue
		}
		if bytes.Equal(blob, []byte("[DONE]")) {
			complete = true
			break
		}
		var v chunk
		if !utf8.Valid(blob) || json.Unmarshal(blob, &v) != nil || len(v.Error) != 0 {
			return errInvalid
		}
		if len(v.Choices) == 0 {
			continue
		}
		first := v.Choices[0]
		if complete || len(first.Delta.ToolCalls) != 0 {
			return errInvalid
		}
		if first.Finish != "" {
			if first.Finish != "stop" {
				return errInvalid
			}
			complete = true
		}
		total += len(first.Delta.Content)
		if total > maxBytes {
			return errInvalid
		}
		pending = append(pending, first.Delta.Content...)
		for {
			i := bytes.IndexByte(pending, '\n')
			if i < 0 {
				break
			}
			line := bytes.TrimSpace(pending[:i])
			if len(line) > 0 {
				if err := emit(line); err != nil {
					return err
				}
			}
			pending = pending[i+1:]
		}
		if len(pending) > maxLine {
			return errInvalid
		}
	}
	if !complete || scan.Err() != nil || raw.N == 0 {
		return errInvalid
	}
	if last := bytes.TrimSpace(pending); len(last) > 0 {
		return emit(last)
	}
	return nil
}
