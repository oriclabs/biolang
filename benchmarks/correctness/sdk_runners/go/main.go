// Runs a BioLang script through the Go SDK and prints what it printed:
//
//	go run ./benchmarks/correctness/sdk_runners/go script.bl
//
// BIOLANG_LIBRARY names the C library.
package main

import (
	"fmt"
	"os"

	biolang "github.com/oriclabs/biolang/sdk/go"
)

func main() {
	if len(os.Args) != 2 {
		fmt.Fprintln(os.Stderr, "usage: run_bl <script.bl>")
		os.Exit(2)
	}
	source, err := os.ReadFile(os.Args[1])
	if err != nil {
		fail(err)
	}
	library := os.Getenv("BIOLANG_LIBRARY")
	if library == "" {
		fail(fmt.Errorf("set BIOLANG_LIBRARY to the BioLang C library"))
	}
	lib, err := biolang.Open(library)
	if err != nil {
		fail(err)
	}
	session, err := lib.Session()
	if err != nil {
		fail(err)
	}
	defer session.Close()
	if _, err := session.Eval(string(source)); err != nil {
		fail(err)
	}
}

func fail(err error) {
	fmt.Fprintln(os.Stderr, err)
	os.Exit(1)
}
