// Package biolang runs the BioLang bioinformatics engine from Go, through
// its C interface (crates/bl-ffi). Values cross as Go values: numbers,
// strings, slices and maps, with types for sequences, sets, tuples, tables
// and matrices.
//
//	lib, err := biolang.Open("path/to/libbiolang.so")
//	s, err := lib.Session()
//	defer s.Close()
//	gc, err := s.Call("gc_content", biolang.DNA("ATGCGC"))   // 0.666...
//	s.Eval("fn double(x) { x * 2 }")
//	v, err := s.Call("double", 21)                           // int64(42)
package biolang

import (
	"context"
	"encoding/json"
	"io"
	"os"
	"strings"
	"sync/atomic"
)

// InterfaceVersion is the C interface version this package speaks.
const InterfaceVersion = 1

// Library is the loaded BioLang library. Load it once; it stays loaded.
type Library struct{ n *native }

// Open loads the library: biolang.dll, libbiolang.so or libbiolang.dylib.
func Open(path string) (*Library, error) {
	n, err := load(path)
	if err != nil {
		return nil, err
	}
	if v := n.interfaceVersion(); v != InterfaceVersion {
		return nil, &Error{Kind: "VersionError", Message: "the library speaks interface " +
			itoa(v) + "; this package speaks " + itoa(InterfaceVersion)}
	}
	return &Library{n: n}, nil
}

func itoa(n int) string { b, _ := json.Marshal(n); return string(b) }

// Version is the engine's version.
func (l *Library) Version() string { return l.n.version() }

// Session opens a session. What it prints is written to Output (by default
// os.Stdout) when each call returns.
func (l *Library) Session() (*Session, error) {
	id := l.n.open()
	if id == 0 {
		return nil, &Error{Kind: "EngineError", Message: "the BioLang engine could not open a session"}
	}
	return &Session{lib: l, id: id, Output: os.Stdout}, nil
}

// Session is a BioLang session: variables and functions persist from call
// to call. It may be used from several goroutines; calls to one session
// take turns. Close it when done.
type Session struct {
	lib    *Library
	id     uint64
	closed atomic.Bool
	// Output receives what the session prints; nil discards it.
	Output io.Writer
}

func (s *Session) checked(texts ...string) error {
	if s.closed.Load() {
		return &Error{Kind: "SessionError", Message: "the session is closed"}
	}
	for _, text := range texts {
		// A C string ends at the first NUL; refuse rather than cut.
		if strings.ContainsRune(text, 0) {
			return argumentError("text passed to BioLang contains a NUL character")
		}
	}
	return nil
}

func (s *Session) result(text string, err error) (any, error) {
	if err != nil {
		return nil, err
	}
	var result struct {
		OK     bool            `json:"ok"`
		Value  json.RawMessage `json:"value"`
		Output string          `json:"output"`
		Error  struct {
			Kind    string `json:"kind"`
			Message string `json:"message"`
		} `json:"error"`
	}
	if err := json.Unmarshal([]byte(text), &result); err != nil {
		return nil, err
	}
	if result.Output != "" && s.Output != nil {
		io.WriteString(s.Output, result.Output)
	}
	if !result.OK {
		return nil, &Error{Kind: result.Error.Kind, Message: result.Error.Message, Output: result.Output}
	}
	return decodeWire(result.Value)
}

// Eval runs BioLang source and returns the value of its last expression.
func (s *Session) Eval(source string) (any, error) {
	if err := s.checked(source); err != nil {
		return nil, err
	}
	return s.result(s.lib.n.eval(s.id, source))
}

// EvalContext is Eval that interrupts the call when ctx is done; it then
// returns an *Error of kind Interrupted.
func (s *Session) EvalContext(ctx context.Context, source string) (any, error) {
	type outcome struct {
		value any
		err   error
	}
	done := make(chan outcome, 1)
	go func() {
		v, err := s.Eval(source)
		done <- outcome{v, err}
	}()
	select {
	case o := <-done:
		return o.value, o.err
	case <-ctx.Done():
		s.Interrupt()
		o := <-done
		return o.value, o.err
	}
}

// Call calls a builtin, or a function this session defined, with Go values.
func (s *Session) Call(function string, args ...any) (any, error) {
	if args == nil {
		args = []any{}
	}
	encoded, err := encodeWire(args)
	if err != nil {
		return nil, err
	}
	if err := s.checked(function, encoded); err != nil {
		return nil, err
	}
	return s.result(s.lib.n.call(s.id, function, encoded))
}

// Get returns a session variable.
func (s *Session) Get(name string) (any, error) {
	if err := s.checked(name); err != nil {
		return nil, err
	}
	return s.result(s.lib.n.get(s.id, name))
}

// Set defines a session variable from a Go value.
func (s *Session) Set(name string, value any) error {
	encoded, err := encodeWire(value)
	if err != nil {
		return err
	}
	if err := s.checked(name, encoded); err != nil {
		return err
	}
	_, err = s.result(s.lib.n.set(s.id, name, encoded))
	return err
}

// Interrupt asks the running call to stop, from another goroutine; it
// returns an *Error of kind Interrupted, and the session stays usable.
func (s *Session) Interrupt() {
	if !s.closed.Load() {
		s.lib.n.interrupt(s.id)
	}
}

// Close ends the session's engine thread. Closing again does nothing.
func (s *Session) Close() error {
	if s.closed.CompareAndSwap(false, true) {
		s.lib.n.close(s.id)
	}
	return nil
}
