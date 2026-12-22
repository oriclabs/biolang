package biolang

// The shared cases every BioLang SDK runs (sdk/conformance/cases.json),
// through Go values, and the parts of the package they do not reach.
//
// BIOLANG_LIBRARY names the library to load; by default the debug build in
// this checkout's target directory.

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"math"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"sort"
	"strings"
	"testing"
	"time"
)

func libraryPath() string {
	if given := os.Getenv("BIOLANG_LIBRARY"); given != "" {
		return given
	}
	name := "libbiolang.so"
	switch runtime.GOOS {
	case "windows":
		name = "biolang.dll"
	case "darwin":
		name = "libbiolang.dylib"
	}
	path, _ := filepath.Abs(filepath.Join("..", "..", "target", "debug", name))
	return path
}

func openLibrary(t *testing.T) *Library {
	t.Helper()
	lib, err := Open(libraryPath())
	if err != nil {
		t.Fatal(err)
	}
	return lib
}

func openSession(t *testing.T) (*Session, *bytes.Buffer) {
	t.Helper()
	s, err := openLibrary(t).Session()
	if err != nil {
		t.Fatal(err)
	}
	printed := &bytes.Buffer{}
	s.Output = printed
	t.Cleanup(func() { s.Close() })
	return s, printed
}

// decoded parses JSON keeping numbers as json.Number, so Int and Float
// stay apart when compared.
func decoded(text []byte) any {
	d := json.NewDecoder(bytes.NewReader(text))
	d.UseNumber()
	var v any
	if err := d.Decode(&v); err != nil {
		panic(err)
	}
	return v
}

func isFloat(n json.Number) bool { return strings.ContainsAny(string(n), ".eE") }

func same(got, expected any) bool {
	switch e := expected.(type) {
	case json.Number:
		g, ok := got.(json.Number)
		if !ok || isFloat(g) != isFloat(e) {
			return false
		}
		a, _ := g.Float64()
		b, _ := e.Float64()
		return a == b
	case []any:
		g, ok := got.([]any)
		if !ok || len(g) != len(e) {
			return false
		}
		for i := range e {
			if !same(g[i], e[i]) {
				return false
			}
		}
		return true
	case map[string]any:
		g, ok := got.(map[string]any)
		if !ok || len(g) != len(e) {
			return false
		}
		if items, isSet := e["$set"].([]any); isSet && len(e) == 1 {
			gotItems, ok := g["$set"].([]any)
			return ok && same(sorted(gotItems), sorted(items))
		}
		for key, value := range e {
			if !same(g[key], value) {
				return false
			}
		}
		return true
	}
	return reflect.DeepEqual(got, expected)
}

func sorted(items []any) []any {
	out := append([]any(nil), items...)
	key := func(v any) string { b, _ := json.Marshal(v); return string(b) }
	sort.Slice(out, func(i, j int) bool { return key(out[i]) < key(out[j]) })
	return out
}

func TestPackageAliases(t *testing.T) {
	text, err := os.ReadFile(filepath.Join("..", "conformance", "cases.json"))
	if err != nil {
		t.Fatal(err)
	}
	var document struct {
		PackageAliases struct {
			Names map[string]string `json:"names"`
		} `json:"package_aliases"`
	}
	if err := json.Unmarshal(text, &document); err != nil {
		t.Fatal(err)
	}
	for name, alias := range document.PackageAliases.Names {
		if got := packageAlias(name); got != alias {
			t.Errorf("alias of %q is %s, not %s", name, got, alias)
		}
	}
}

func TestConformance(t *testing.T) {
	text, err := os.ReadFile(filepath.Join("..", "conformance", "cases.json"))
	if err != nil {
		t.Fatal(err)
	}
	var document struct {
		InterfaceVersion int `json:"interface_version"`
		Cases            []struct {
			Name  string            `json:"name"`
			Steps []json.RawMessage `json:"steps"`
		} `json:"cases"`
	}
	if err := json.Unmarshal(text, &document); err != nil {
		t.Fatal(err)
	}
	if document.InterfaceVersion != InterfaceVersion {
		t.Fatalf("cases are for interface %d", document.InterfaceVersion)
	}
	lib := openLibrary(t)
	steps := 0
	for _, c := range document.Cases {
		s, err := lib.Session()
		if err != nil {
			t.Fatal(err)
		}
		printed := &bytes.Buffer{}
		s.Output = printed
		for index, raw := range c.Steps {
			step := decoded(raw).(map[string]any)
			if step["wire_only"] == true {
				continue
			}
			steps++
			printed.Reset()
			wire := func(key string) any {
				b, _ := json.Marshal(step[key])
				v, err := decodeWire(b)
				if err != nil {
					t.Fatalf("%s, step %d: %v", c.Name, index, err)
				}
				return v
			}
			var value any
			var callErr error
			switch {
			case step["eval"] != nil:
				value, callErr = s.Eval(step["eval"].(string))
			case step["call"] != nil:
				args, _ := wire("args").([]any)
				value, callErr = s.Call(step["call"].(string), args...)
			case step["set"] != nil:
				callErr = s.Set(step["set"].(string), wire("value"))
			case step["release"] != nil:
				handle, _ := wire("release").(int64)
				callErr = s.Release(Opaque{Handle: handle})
			default:
				value, callErr = s.Get(step["get"].(string))
			}
			expect := step["expect"].(map[string]any)
			var wrong []string
			var bioErr *Error
			if callErr != nil && !errors.As(callErr, &bioErr) {
				t.Fatalf("%s, step %d: %v", c.Name, index, callErr)
			}
			if (callErr == nil) != expect["ok"].(bool) {
				wrong = append(wrong, "ok")
			}
			if want, has := expect["value"]; has {
				encoded, err := encodeWire(value)
				if err != nil || !same(decoded([]byte(encoded)), want) {
					wrong = append(wrong, "value")
				}
			}
			if want, has := expect["output"]; has && printed.String() != want.(string) {
				wrong = append(wrong, "output")
			}
			if want, has := expect["error_kind"]; has && (bioErr == nil || bioErr.Kind != want.(string)) {
				wrong = append(wrong, "error_kind")
			}
			if want, has := expect["error_contains"]; has && (bioErr == nil || !strings.Contains(bioErr.Message, want.(string))) {
				wrong = append(wrong, "error_contains")
			}
			if len(wrong) > 0 {
				shown, _ := encodeWire(value)
				t.Errorf("%s, step %d: %v wrong (value=%s, output=%q, error=%v)", c.Name, index, wrong, shown, printed.String(), callErr)
			}
			// A builtin's call step again, through its generated method
			// (methods_gen_test.go).
			if name, isCall := step["call"].(string); isCall {
				args, _ := wire("args").([]any)
				method, has := methodCases[name]
				if has && len(args) >= method.minimum && (method.maximum < 0 || len(args) <= method.maximum) {
					steps++
					got, err := method.call(s, args)
					var methodErr *Error
					errors.As(err, &methodErr)
					var viaMethod []string
					if (err == nil) != expect["ok"].(bool) {
						viaMethod = append(viaMethod, "ok")
					}
					if want, has := expect["value"]; has {
						encoded, err := encodeWire(got)
						if err != nil || !same(decoded([]byte(encoded)), want) {
							viaMethod = append(viaMethod, "value")
						}
					}
					if want, has := expect["error_kind"]; has && (methodErr == nil || methodErr.Kind != want.(string)) {
						viaMethod = append(viaMethod, "error_kind")
					}
					if want, has := expect["error_contains"]; has && (methodErr == nil || !strings.Contains(methodErr.Message, want.(string))) {
						viaMethod = append(viaMethod, "error_contains")
					}
					if len(viaMethod) > 0 {
						t.Errorf("%s, step %d, through the method: %v wrong (value=%#v, error=%v)", c.Name, index, viaMethod, got, err)
					}
				}
			}
		}
		s.Close()
	}
	if steps < 20 {
		t.Fatalf("only %d steps ran", steps)
	}
	t.Logf("%d steps", steps)
}

func roundTrip(t *testing.T, s *Session, value any) any {
	t.Helper()
	if err := s.Set("x", value); err != nil {
		t.Fatalf("set %#v: %v", value, err)
	}
	got, err := s.Get("x")
	if err != nil {
		t.Fatal(err)
	}
	return got
}

func kindOf(err error) string {
	var e *Error
	if errors.As(err, &e) {
		return e.Kind
	}
	return ""
}

func TestValues(t *testing.T) {
	s, _ := openSession(t)
	cases := []struct{ in, out any }{
		{nil, nil}, {true, true}, {7, int64(7)}, {int32(-7), int64(-7)}, {uint8(200), int64(200)},
		{int64(1) << 62, int64(1) << 62}, {1.5, 1.5}, {6.0, 6.0}, {float32(0.5), 0.5}, {"TP53", "TP53"},
		{[]any{1, "a", nil}, []any{int64(1), "a", nil}}, {[]string{"a", "b"}, []any{"a", "b"}},
		{map[string]any{"gene": "TP53", "hits": []int{1, 2}}, map[string]any{"gene": "TP53", "hits": []any{int64(1), int64(2)}}},
		{DNA("ACGT"), DNA("ACGT")}, {RNA("ACGU"), RNA("ACGU")}, {Protein("MEEP"), Protein("MEEP")},
		{Tuple{1, "a"}, Tuple{int64(1), "a"}},
		{Table{Columns: []string{"gene", "n"}, Rows: [][]any{{"TP53", 1}, {"MYC", nil}}},
			Table{Columns: []string{"gene", "n"}, Rows: [][]any{{"TP53", int64(1)}, {"MYC", nil}}}},
		{Matrix{NRow: 2, NCol: 2, Data: []float64{1, 2, 3, 4}, RowNames: []string{"r1", "r2"}},
			Matrix{NRow: 2, NCol: 2, Data: []float64{1, 2, 3, 4}, RowNames: []string{"r1", "r2"}}},
		{map[string]any{"$ref": 1}, map[string]any{"$ref": int64(1)}},
	}
	for _, c := range cases {
		if got := roundTrip(t, s, c.in); !reflect.DeepEqual(got, c.out) {
			t.Errorf("%#v came back as %#v", c.in, got)
		}
	}
	if got, _ := roundTrip(t, s, math.NaN()).(float64); !math.IsNaN(got) {
		t.Error("NaN did not come back")
	}
	set, ok := roundTrip(t, s, Set{Items: []any{"s1", "s2"}}).(Set)
	if !ok || len(set.Items) != 2 {
		t.Errorf("set came back as %#v", set)
	}
}

func TestOpaqueAndRefusals(t *testing.T) {
	s, _ := openSession(t)
	r, err := s.Eval("1..4")
	if o, ok := r.(Opaque); err != nil || !ok || o.Type != "Range" {
		t.Fatalf("range came back as %#v, %v", r, err)
	}
	// Passed back to its session, it is the value itself.
	if err := s.Set("y", r); err != nil {
		t.Fatalf("sending the range back: %v", err)
	}
	if shown, err := s.Eval("str(y)"); err != nil || shown != r.(Opaque).Text {
		t.Errorf("the range came back as %v, %v", shown, err)
	}
	cases := []any{Opaque{Type: "Range"}, DNA("ACGZ"), map[int]string{1: "a"}, struct{}{}, uint64(math.MaxUint64), make(chan int)}
	for _, value := range cases {
		if err := s.Set("y", value); kindOf(err) != "ArgumentError" {
			t.Errorf("%#v: %v", value, err)
		}
	}
	loop := []any{nil}
	loop[0] = loop
	if err := s.Set("y", loop); kindOf(err) != "ArgumentError" {
		t.Errorf("a slice holding itself: %v", err)
	}
	if _, err := s.Eval("1\x002"); kindOf(err) != "ArgumentError" {
		t.Errorf("a NUL in source: %v", err)
	}
	// encoding/json would send each bad byte as U+FFFD: a different string.
	bad := "ab\xffc"
	for _, value := range []any{bad, []any{"ok", bad}, map[string]any{bad: 1}, DNA(bad),
		Table{Columns: []string{bad}}, Matrix{NRow: 1, NCol: 1, Data: []float64{1}, RowNames: []string{bad}}} {
		if err := s.Set("y", value); kindOf(err) != "ArgumentError" || !strings.Contains(err.Error(), "UTF-8") {
			t.Errorf("invalid UTF-8 in %#v: %v", value, err)
		}
	}
	if _, err := s.Eval("\"" + bad + "\""); kindOf(err) != "ArgumentError" {
		t.Errorf("invalid UTF-8 in source: %v", err)
	}
	if _, err := s.Call("len", "héllo 🧬"); err != nil {
		t.Errorf("valid UTF-8 refused: %v", err)
	}
	if _, err := s.Eval("undefined_thing"); kindOf(err) != "NameError" {
		t.Errorf("undefined name: %v", err)
	}
}

func TestOutput(t *testing.T) {
	s, printed := openSession(t)
	if _, err := s.Eval(`println("hello")`); err != nil || printed.String() != "hello\n" {
		t.Fatalf("%q, %v", printed.String(), err)
	}
	printed.Reset()
	_, err := s.Eval("println(\"before\")\nnope()")
	var e *Error
	if !errors.As(err, &e) || e.Kind != "NameError" || e.Output != "before\n" || printed.String() != "before\n" {
		t.Fatalf("%q, %#v", printed.String(), err)
	}
}

// An error from Eval has a message that already names its kind; Error()
// must not name it twice.
// The generated methods (builtins_gen.go) give what Call gives.
func TestBuiltinMethods(t *testing.T) {
	s, printed := openSession(t)
	counts := Table{Columns: []string{"gene", "count"}, Rows: [][]any{{"TP53", 120}, {"MYC", 45}}}
	ambiguous := map[string]any{"ambiguous": "count"}
	call := func(name string, args ...any) any {
		v, err := s.Call(name, args...)
		if err != nil {
			t.Fatalf("Call(%q): %v", name, err)
		}
		return v
	}
	check := func(what string, got any, err error, want any) {
		t.Helper()
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("%s: %#v, %v; Call gives %#v", what, got, err, want)
		}
	}
	// The typed methods give a float64, an int64 or a Table; Call gives any.
	untyped := func(value any, err error) (any, error) { return value, err }
	got, err := untyped(s.GcContent(DNA("ATGCGC")))
	check("GcContent", got, err, call("gc_content", DNA("ATGCGC")))
	got, err = untyped(s.GcContent(DNA("GCNN")))
	check("GcContent, no options", got, err, 1.0)
	got, err = untyped(s.GcContent(DNA("GCNN"), ambiguous))
	check("GcContent, options", got, err, 0.5)
	got, err = untyped(s.Mean([]int{1, 2, 3, 4}))
	check("Mean", got, err, call("mean", []int{1, 2, 3, 4}))
	got, err = untyped(s.Nrow(counts))
	check("Nrow", got, err, int64(2))
	got, err = untyped(s.Select(counts, "gene"))
	check("Select, variadic", got, err, call("select", counts, "gene"))
	got, err = untyped(s.Max(3, 7, 5))
	check("Max, variadic", got, err, call("max", 3, 7, 5))
	got, err = untyped(s.Head([]int{1, 2, 3, 4, 5, 6}))
	check("Head, optional left out", got, err, call("head", []int{1, 2, 3, 4, 5, 6}))
	got, err = untyped(s.Head([]int{1, 2, 3}, 2))
	check("Head, optional given", got, err, []any{int64(1), int64(2)})
	got, err = untyped(s.SetBuiltin([]string{"a", "b", "a"}))
	check("SetBuiltin, renamed", got, err, call("set", []string{"a", "b", "a"}))

	printed.Reset()
	if _, err := s.Println("hello", 1); err != nil || printed.String() != "hello 1\n" {
		t.Errorf("Println printed %q, %v", printed.String(), err)
	}
	_, err = s.Mean("not a list")
	_, callErr := s.Call("mean", "not a list")
	if kindOf(err) == "" || kindOf(err) != kindOf(callErr) || err.Error() != callErr.Error() {
		t.Errorf("Mean of a string: %v; Call gives %v", err, callErr)
	}
}

// A method whose builtin has one return type returns it as that Go type.
func TestTypedReturns(t *testing.T) {
	s, _ := openSession(t)
	must := func(what string, err error) {
		t.Helper()
		if err != nil {
			t.Fatalf("%s: %v", what, err)
		}
	}
	var gc float64
	gc, err := s.GcContent(DNA("GGCA"))
	must("GcContent", err)
	var n int64
	n, err = s.Len(DNA("ACGT"))
	must("Len", err)
	var upper string
	upper, err = s.Upper("tp53")
	must("Upper", err)
	var rna RNA
	rna, err = s.Transcribe(DNA("ATGGCC"))
	must("Transcribe", err)
	var protein Protein
	protein, err = s.Translate(rna)
	must("Translate", err)
	var table Table
	table, err = s.ToTable([]map[string]any{{"gene": "TP53", "count": 3}, {"gene": "MYC", "count": 5}})
	must("ToTable", err)
	// sum is Int|Float in the metadata, so it returns the value as it came.
	var sum any
	sum, err = s.Sum([]int{1, 2, 3})
	must("Sum", err)
	if gc != 0.75 || n != 4 || upper != "TP53" || rna != "AUGGCC" || protein != "MA" || sum != int64(6) {
		t.Errorf("got %v %v %q %q %q %v", gc, n, upper, rna, protein, sum)
	}
	if genes, _ := table.Column("gene"); len(table.Rows) != 2 || !reflect.DeepEqual(genes, []any{"TP53", "MYC"}) {
		t.Errorf("ToTable gave %#v", table)
	}
	// The max of an empty column is nil, which is not the Float col_max promises.
	empty := Table{Columns: []string{"a"}, Rows: [][]any{}}
	got, err := s.ColMax(empty, "a")
	if kindOf(err) != "ReturnTypeError" || err.Error() != "ReturnTypeError: col_max returned Nil, not Float" || got != 0 {
		t.Errorf("ColMax of an empty column: %v, %v", got, err)
	}
	// An error from the call itself comes through as it is.
	if _, err := s.Len(42); kindOf(err) != "TypeError" {
		t.Errorf("Len(42): %v", err)
	}
}

func TestErrorTextNamesTheKindOnce(t *testing.T) {
	s, _ := openSession(t)
	for _, run := range []func() error{
		func() error { _, err := s.Eval("gc_content(42)"); return err },
		func() error { _, err := s.Call("gc_content", 42); return err },
	} {
		text := run().Error()
		if strings.Count(text, "TypeError") != 1 || !strings.HasPrefix(text, "TypeError: ") {
			t.Fatalf("%q", text)
		}
	}
}

func TestClosedSession(t *testing.T) {
	s, err := openLibrary(t).Session()
	if err != nil {
		t.Fatal(err)
	}
	s.Close()
	s.Close()
	if _, err := s.Eval("1"); kindOf(err) != "SessionError" {
		t.Fatal(err)
	}
}

// A session dropped without Close is closed when the collector frees it;
// Close stops that, and closing by both routes closes the engine session once.
func TestUnclosedSessionsAreClosedByTheCollector(t *testing.T) {
	lib := openLibrary(t)
	ids := make([]uint64, 20)
	for i := range ids {
		s, err := lib.Session()
		if err != nil {
			t.Fatal(err)
		}
		if _, err := s.Eval(`let x = str_repeat("A", 100000)`); err != nil {
			t.Fatal(err)
		}
		ids[i] = s.id
	}
	kept, err := lib.Session()
	if err != nil {
		t.Fatal(err)
	}
	closed := 0
	for try := 0; try < 50 && closed < len(ids); try++ {
		runtime.GC()
		time.Sleep(20 * time.Millisecond)
		closed = 0
		for _, id := range ids {
			// Interrupting a session the engine no longer has fails.
			if !lib.n.interrupt(id) {
				closed++
			}
		}
	}
	if closed != len(ids) {
		t.Fatalf("%d of %d dropped sessions were closed", closed, len(ids))
	}
	if v, err := kept.Eval("1 + 1"); err != nil || v != int64(2) {
		t.Fatalf("a session still in use: %v, %v", v, err)
	}
	id := kept.id
	kept.Close()
	kept.Close()
	kept = nil
	runtime.GC()
	runtime.GC()
	if lib.n.interrupt(id) {
		t.Fatal("a closed session is still open")
	}
}

func TestDeepRecursionIsAnError(t *testing.T) {
	s, _ := openSession(t)
	if _, err := s.Eval("fn depth(n) { if n == 0 { 0 } else { 1 + depth(n - 1) } }"); err != nil {
		t.Fatal(err)
	}
	if v, err := s.Eval("depth(590)"); err != nil || v != int64(590) {
		t.Fatalf("%v, %v", v, err)
	}
	if _, err := s.Eval("depth(100000)"); kindOf(err) != "RecursionLimit" {
		t.Fatal(err)
	}
}

func TestContextInterrupts(t *testing.T) {
	s, _ := openSession(t)
	ctx, cancel := context.WithTimeout(context.Background(), 300*time.Millisecond)
	defer cancel()
	if _, err := s.EvalContext(ctx, "let n = 0\nwhile true { n = n + 1 }"); kindOf(err) != "Interrupted" {
		t.Fatal(err)
	}
	if v, err := s.Eval("1 + 1"); err != nil || v != int64(2) {
		t.Fatalf("%v, %v", v, err)
	}
}

// evalWithin is EvalContext that fails the test rather than hang.
func evalWithin(t *testing.T, s *Session, ctx context.Context, source string) error {
	t.Helper()
	done := make(chan error, 1)
	go func() {
		_, err := s.EvalContext(ctx, source)
		done <- err
	}()
	select {
	case err := <-done:
		return err
	case <-time.After(10 * time.Second):
		t.Fatal("EvalContext did not return in 10 seconds")
		return nil
	}
}

func TestContextDoneBeforeTheCallStarts(t *testing.T) {
	s, _ := openSession(t)
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if err := evalWithin(t, s, ctx, "let n = 0\nwhile true { n = n + 1 }"); kindOf(err) != "Interrupted" {
		t.Fatal(err)
	}
}

func TestContextDoneAsTheCallStarts(t *testing.T) {
	s, _ := openSession(t)
	for i := 0; i < 200; i++ {
		ctx, cancel := context.WithCancel(context.Background())
		go cancel()
		if err := evalWithin(t, s, ctx, "let n = 0\nwhile true { n = n + 1 }"); kindOf(err) != "Interrupted" {
			t.Fatalf("round %d: %v", i, err)
		}
	}
}

func TestCancellingAWaitingCallLeavesTheRunningOneAlone(t *testing.T) {
	s, _ := openSession(t)
	// A runs for a while; B waits its turn behind A and is cancelled there.
	first := make(chan error, 1)
	go func() {
		_, err := s.Eval("let n = 0\nwhile n < 3000000 { n = n + 1 }\nn")
		first <- err
	}()
	time.Sleep(100 * time.Millisecond)
	ctx, cancel := context.WithCancel(context.Background())
	second := make(chan error, 1)
	go func() {
		_, err := s.EvalContext(ctx, "1")
		second <- err
	}()
	time.Sleep(50 * time.Millisecond)
	cancel()
	if err := <-first; err != nil {
		t.Fatalf("the running call was stopped: %v", err)
	}
	if err := <-second; kindOf(err) != "Interrupted" {
		t.Fatalf("the cancelled call: %v", err)
	}
}

func TestGoroutinesTakeTurns(t *testing.T) {
	s, _ := openSession(t)
	if err := s.Set("n", 0); err != nil {
		t.Fatal(err)
	}
	done := make(chan error)
	for i := 0; i < 8; i++ {
		go func() {
			var err error
			for j := 0; j < 25 && err == nil; j++ {
				_, err = s.Eval("n = n + 1")
			}
			done <- err
		}()
	}
	for i := 0; i < 8; i++ {
		if err := <-done; err != nil {
			t.Fatal(err)
		}
	}
	if v, _ := s.Get("n"); v != int64(200) {
		t.Fatalf("n is %v", v)
	}
}

func TestVersionAndBadLibrary(t *testing.T) {
	if v := openLibrary(t).Version(); !strings.Contains(v, ".") {
		t.Fatalf("version %q", v)
	}
	if _, err := Open(filepath.Join(t.TempDir(), "missing-library")); err == nil {
		t.Fatal("a missing library loaded")
	}
}

// ReleaseAll frees what a batch holds, and the session goes on.
func TestReleaseAll(t *testing.T) {
	s, _ := openSession(t)
	batch, err := s.Eval(`[variant("chr1", 100, "A", "G"), {v: variant("chr2", 5, "C", "T"), n: 7}]`)
	if err != nil {
		t.Fatal(err)
	}
	for _, want := range []int{2, 0} {
		if n, err := s.ReleaseAll(batch); err != nil || n != want {
			t.Fatalf("released %d, want %d (%v)", n, want, err)
		}
	}
	var bioErr *Error
	if _, err := s.Call("is_snp", batch.([]any)[0]); !errors.As(err, &bioErr) || bioErr.Kind != "ArgumentError" {
		t.Fatalf("a released variant gave %v", err)
	}
	if n, err := s.ReleaseAll([]any{int64(1), "a", nil}); err != nil || n != 0 {
		t.Fatalf("released %d (%v)", n, err)
	}
}

func TestPackages(t *testing.T) {
	s, _ := openSession(t)
	name, err := s.RegisterPackage(map[string]any{
		"schema": 1, "name": "go_calc", "version": "0.1.0", "capabilities": []string{},
		"modules": map[string]string{
			"go_calc":       "import \"go_calc/src/h\" as h\nfn twice(x) { h.dbl(x) }\nfn peek(p) { read_text(p) }\n",
			"go_calc/src/h": "fn dbl(x) { x * 2 }\n",
		},
	})
	if err != nil || name != "go_calc" {
		t.Fatalf("RegisterPackage: %q, %v", name, err)
	}
	calc, err := s.Use("go_calc")
	if err != nil {
		t.Fatal(err)
	}
	if v, err := calc.Call("twice", 21); err != nil || v != int64(42) {
		t.Fatalf("twice(21) = %v, %v", v, err)
	}
	if names, err := calc.Functions(); err != nil || strings.Join(names, ",") != "twice,peek" && strings.Join(names, ",") != "peek,twice" {
		t.Fatalf("Functions() = %v, %v", names, err)
	}
	var denied *Error
	if _, err := calc.Call("peek", "biolang.go"); !errors.As(err, &denied) || denied.Kind != "PermissionDenied" {
		t.Fatalf("peek: %v", err)
	}
	if _, err := s.RegisterPackage(`{"schema":1,"name":"go_calc","version":"0.2.0","modules":{"go_calc":"fn twice(x) { x * 3 }"}}`); err != nil {
		t.Fatal(err)
	}
	if v, err := calc.Call("twice", 2); err != nil || v != int64(6) {
		t.Fatalf("after registering again, twice(2) = %v, %v", v, err)
	}
	var refused *Error
	if _, err := s.RegisterPackage(`{"schema":1,"name":"go_new","version":"1","biolang":">=99","modules":{"go_new":"1"}}`); !errors.As(err, &refused) || refused.Kind != "PackageError" {
		t.Fatalf("a bundle for a newer BioLang: %v", err)
	}
	if _, err := s.Use(`apis" as x`); err == nil {
		t.Fatal("a bad package name was accepted")
	}
}

// A Go map has no order, so TableFromRecords takes the columns' order. It
// needs no library.
func TestTableFromRecords(t *testing.T) {
	table, err := TableFromRecords([]string{"gene", "count"}, []map[string]any{
		{"gene": "TP53", "count": 3},
		{"gene": "MYC"},
	})
	if err != nil {
		t.Fatal(err)
	}
	want := Table{Columns: []string{"gene", "count"}, Rows: [][]any{{"TP53", 3}, {"MYC", nil}}}
	if !reflect.DeepEqual(table, want) {
		t.Errorf("got %#v", table)
	}
	if _, err := TableFromRecords([]string{"gene"}, []map[string]any{{"gene": "TP53", "cuont": 3}}); kindOf(err) != "ArgumentError" {
		t.Errorf("an unknown key gave %v", err)
	}
	if _, err := TableFromRecords([]string{"gene", "gene"}, nil); kindOf(err) != "ArgumentError" {
		t.Errorf("a repeated column gave %v", err)
	}
}
