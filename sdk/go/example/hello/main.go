// A Go program using BioLang.
//
//	go run ./example/hello <path to biolang.dll / libbiolang.so / libbiolang.dylib>
package main

import (
	"context"
	"errors"
	"fmt"
	"log"
	"os"
	"time"

	biolang "github.com/oriclabs/biolang/sdk/go"
)

func main() {
	if len(os.Args) < 2 {
		log.Fatal("usage: hello <path to the BioLang library>")
	}
	lib, err := biolang.Open(os.Args[1])
	if err != nil {
		log.Fatal(err)
	}
	s, err := lib.Session()
	if err != nil {
		log.Fatal(err)
	}
	defer s.Close()
	fmt.Println("BioLang", lib.Version())

	s.Eval(`println(f"GC content: {gc_content(dna\"ATGCGTACGTTAGC\")}")`)
	// Every builtin is a method; Call reaches the same builtins by name.
	rc, _ := s.ReverseComplement(biolang.DNA("ATGCCA"))
	fmt.Println("reverse complement:", rc)
	mean, _ := s.Call("mean", []float64{2.5, 3.5, 6.0})
	fmt.Println("mean:", mean)

	s.Set("counts", biolang.Table{
		Columns: []string{"gene", "count"},
		Rows:    [][]any{{"TP53", 120}, {"MYC", 45}, {"EGFR", 300}},
	})
	top, err := s.Eval("counts |> filter(|r| r.count > 100) |> sort_by(|r| -r.count)")
	if err != nil {
		log.Fatal(err)
	}
	for _, row := range top.(biolang.Table).Records() {
		fmt.Printf("  %v: %v\n", row["gene"], row["count"])
	}

	var bioErr *biolang.Error
	if _, err := s.Eval("gc_content(42)"); errors.As(err, &bioErr) {
		fmt.Println("caught", bioErr.Kind)
	}

	// A long run stopped by its context.
	ctx, cancel := context.WithTimeout(context.Background(), 300*time.Millisecond)
	defer cancel()
	_, err = s.EvalContext(ctx, "let n = 0\nwhile true { n = n + 1 }")
	if errors.As(err, &bioErr) {
		next, _ := s.Eval("1 + 1")
		fmt.Printf("stopped: %s; next result: %v\n", bioErr.Kind, next)
	}
}
