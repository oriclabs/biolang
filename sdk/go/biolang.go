// Package biolang runs the BioLang bioinformatics engine from Go, through
// its C interface (crates/bl-ffi). Values cross as Go values: numbers,
// strings, slices and maps, with types for sequences, sets, tuples, tables
// and matrices.
//
//	lib, err := biolang.Open("path/to/libbiolang.so")
//	s, err := lib.Session()
//	defer s.Close()
//	gc, err := s.GcContent(biolang.DNA("ATGCGC"))            // 0.666...
//	gc, err = s.Call("gc_content", biolang.DNA("ATGCGC"))    // the same, by name
//	s.Eval("fn double(x) { x * 2 }")
//	v, err := s.Call("double", 21)                           // int64(42)
//
// Every builtin is a method of [Session] (builtins_gen.go): required
// parameters first, then the optional ones, or the rest of a builtin that
// takes any number, as a final ...any. The functions of the bundled apis
// package are methods of [Session.Apis] (packages_gen.go), in the same way:
//
//	gene, err := s.Apis().NcbiGene("TP53")
package biolang

import (
	"context"
	"encoding/json"
	"io"
	"os"
	"runtime"
	"strings"
	"sync"
	"sync/atomic"
	"time"
	"unicode/utf8"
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
	s := &Session{lib: l, id: id, Output: os.Stdout}
	// A session dropped without Close is closed when the collector frees it,
	// so its engine thread and variables do not outlive it. Close clears this.
	runtime.SetFinalizer(s, (*Session).release)
	return s, nil
}

// Session is a BioLang session: variables and functions persist from call
// to call. It may be used from several goroutines; calls to one session
// take turns. Close it when done.
type Session struct {
	lib    *Library
	id     uint64
	closed atomic.Bool
	// Held for each call, so calls take turns here rather than in the
	// engine's queue, and EvalContext knows which call its interrupts reach.
	calls sync.Mutex
	// Output receives what the session prints; nil discards it.
	Output io.Writer
	// The bundled packages imported for the package methods
	// (packages_gen.go), each under a private name, __bl_apis.
	imports  sync.Mutex
	imported map[string]bool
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
		if !utf8.ValidString(text) {
			return argumentError("text passed to BioLang is not valid UTF-8")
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
	s.calls.Lock()
	defer s.calls.Unlock()
	return s.result(s.lib.n.eval(s.id, source))
}

// EvalContext is Eval that interrupts the call when ctx is done; it then
// returns an *Error of kind Interrupted. A ctx already done when the call's
// turn comes stops it from starting.
func (s *Session) EvalContext(ctx context.Context, source string) (any, error) {
	if err := s.checked(source); err != nil {
		return nil, err
	}
	type outcome struct {
		value any
		err   error
	}
	done := make(chan outcome, 1)
	var state sync.Mutex
	started, finished := false, false
	mark := func(flag *bool) {
		state.Lock()
		*flag = true
		state.Unlock()
	}
	go func() {
		var o outcome
		func() {
			s.calls.Lock()
			defer s.calls.Unlock()
			// Runs before the unlock: finished while still holding s.calls.
			defer mark(&finished)
			mark(&started)
			if ctx.Err() != nil {
				o.err = &Error{Kind: "Interrupted", Message: "the call was cancelled before it started"}
				return
			}
			o.value, o.err = s.result(s.lib.n.eval(s.id, source))
		}()
		done <- o
	}()
	select {
	case o := <-done:
		return o.value, o.err
	case <-ctx.Done():
	}
	// An interrupt stops only a call that is running, and ctx can be done
	// before this call reaches the engine, so it is sent until the call
	// returns. It is sent only between started and finished, with state
	// held: then this call holds s.calls, so the engine is running it or no
	// call at all. Before it starts (waiting behind another call), nothing is
	// sent; on its turn it sees ctx is done and does not run.
	for {
		state.Lock()
		if started && !finished {
			s.Interrupt()
		}
		state.Unlock()
		select {
		case o := <-done:
			return o.value, o.err
		case <-time.After(10 * time.Millisecond):
		}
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
	s.calls.Lock()
	defer s.calls.Unlock()
	return s.result(s.lib.n.call(s.id, function, encoded))
}

// callPackage calls a function of a bundled package (packages_gen.go) by
// name, after importing the package under a private name, __bl_apis, the
// first time this session needs it; the private name keeps the session's own
// variables apart.
func (s *Session) callPackage(pkg, function string, args ...any) (any, error) {
	s.imports.Lock()
	if !s.imported[pkg] {
		if _, err := s.Eval(`import "` + pkg + `" as __bl_` + pkg); err != nil {
			s.imports.Unlock()
			return nil, err
		}
		if s.imported == nil {
			s.imported = map[string]bool{}
		}
		s.imported[pkg] = true
	}
	s.imports.Unlock()
	return s.Call("__bl_"+pkg+"."+function, args...)
}

// Get returns a session variable.
func (s *Session) Get(name string) (any, error) {
	if err := s.checked(name); err != nil {
		return nil, err
	}
	s.calls.Lock()
	defer s.calls.Unlock()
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
	s.calls.Lock()
	defer s.calls.Unlock()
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

// Release lets the session forget a value it sent out as an Opaque, so its
// memory can go before the session closes. Sending that Opaque back
// afterwards is an error, as is releasing it twice (an *Error of kind
// ArgumentError).
func (s *Session) Release(value Opaque) error {
	if err := s.checked(); err != nil {
		return err
	}
	if !s.lib.n.canRelease() {
		return argumentError("this BioLang library has no bl_handle_release")
	}
	if value.Handle <= 0 || !s.lib.n.release(s.id, uint64(value.Handle)) {
		return argumentError("no value with handle %d in this session", value.Handle)
	}
	return nil
}

// ReleaseAll releases every Opaque in a value: a batch of variants or
// reads from StreamTake, a list, a map or a Table. It returns how many it released, and
// passes over those that were released before. The other values stay usable.
func (s *Session) ReleaseAll(value any) (int, error) {
	if err := s.checked(); err != nil {
		return 0, err
	}
	if !s.lib.n.canRelease() {
		return 0, argumentError("this BioLang library has no bl_handle_release")
	}
	released := 0
	var walk func(any)
	list := func(items []any) {
		for _, item := range items {
			walk(item)
		}
	}
	walk = func(value any) {
		switch v := value.(type) {
		case Opaque:
			if v.Handle > 0 && s.lib.n.release(s.id, uint64(v.Handle)) {
				released++
			}
		case []any:
			list(v)
		case Tuple:
			list(v)
		case Set:
			list(v.Items)
		case map[string]any:
			for _, item := range v {
				walk(item)
			}
		case Table:
			for _, row := range v.Rows {
				list(row)
			}
		}
	}
	walk(value)
	return released, nil
}

// Close ends the session's engine thread. Closing again does nothing. A
// session that is never closed is closed when the garbage collector frees
// it, but that can be much later: close a session when done with it.
func (s *Session) Close() error {
	runtime.SetFinalizer(s, nil)
	s.release()
	return nil
}

// release closes the engine's session once, from Close or the finalizer.
func (s *Session) release() {
	if s.closed.CompareAndSwap(false, true) {
		s.lib.n.close(s.id)
	}
}
