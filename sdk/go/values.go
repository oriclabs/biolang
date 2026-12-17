package biolang

// BioLang values in Go, and the wire format they cross the C interface in
// (crates/bl-ffi/src/wire.rs describes it).

import (
	"bytes"
	"encoding/json"
	"fmt"
	"math"
	"reflect"
	"strconv"
	"strings"
	"unicode/utf8"
)

// DNA, RNA and Protein are sequences. BioLang checks the letters when it
// receives one.
type (
	DNA     string
	RNA     string
	Protein string
)

// Set is a BioLang set: distinct values, in order.
type Set struct{ Items []any }

// Tuple is a BioLang tuple.
type Tuple []any

// Table is a BioLang table: column names and rows of values.
type Table struct {
	Columns []string
	Rows    [][]any
	// Meta is the table's variable dictionary, or nil: variable and value
	// labels, user-missing codes and measurement levels, as set_missing,
	// set_var_label and the like set them or SPSS, Stata and SAS files give
	// them. It goes back to BioLang with the table, so a later col_mean
	// still leaves out the missing codes. Its form, as decoded JSON:
	// {"dataset_label": ..., "columns": {"name": {"label": ...,
	// "value_labels": {...}, "missing": [...], "measure": ...}}}. Entries for
	// columns the table no longer has are ignored.
	Meta map[string]any
}

// Column returns one column's values.
func (t Table) Column(name string) ([]any, bool) {
	for j, c := range t.Columns {
		if c == name {
			values := make([]any, len(t.Rows))
			for i, row := range t.Rows {
				values[i] = row[j]
			}
			return values, true
		}
	}
	return nil, false
}

// TableFromRecords makes a Table of records with the columns in the order
// given. A Go map has no order, so a []map[string]any passed to a builtin
// (ToTable, Table) arrives with its columns sorted by name; build the Table
// here, or as Table{Columns, Rows}, to keep the order you want. A record
// without one of the columns has nil there; a key not among the columns is
// an error, so a misspelt column name is not dropped without a word.
func TableFromRecords(columns []string, records []map[string]any) (Table, error) {
	known := make(map[string]bool, len(columns))
	for _, c := range columns {
		if known[c] {
			return Table{}, argumentError("the column %q is named twice", c)
		}
		known[c] = true
	}
	rows := make([][]any, len(records))
	for i, record := range records {
		for key := range record {
			if !known[key] {
				return Table{}, argumentError("record %d has %q, which is not one of the columns %q", i, key, columns)
			}
		}
		row := make([]any, len(columns))
		for j, c := range columns {
			row[j] = record[c]
		}
		rows[i] = row
	}
	return Table{Columns: append([]string(nil), columns...), Rows: rows}, nil
}

// Records returns the rows as maps.
func (t Table) Records() []map[string]any {
	records := make([]map[string]any, len(t.Rows))
	for i, row := range t.Rows {
		record := make(map[string]any, len(t.Columns))
		for j, c := range t.Columns {
			record[c] = row[j]
		}
		records[i] = record
	}
	return records
}

// Matrix is a BioLang matrix of float64s, stored row by row.
type Matrix struct {
	NRow, NCol         int
	Data               []float64
	RowNames, ColNames []string
	// Levels are, for a design from ModelMatrix, the categories of each
	// factor, the reference first; nil for any other matrix. A contrast with
	// "versus" needs them.
	Levels map[string][]string
}

// At returns the value at a row and column.
func (m Matrix) At(row, column int) float64 { return m.Data[row*m.NCol+column] }

// Opaque is a BioLang value with no Go form (a variant, an interval, a
// stream, a function...): its type, how BioLang displays it, and its fields
// when it has them. The session keeps the value under Handle, so passing an
// Opaque back to the same session (in Call or Set) gives BioLang the value
// itself. Handles last until Session.Release or the session closes.
type Opaque struct {
	Handle     int64
	Type, Text string
	Fields     map[string]any
}

// String gives the type and the text, as "<BioLang Range> 1..4".
func (o Opaque) String() string { return "<BioLang " + o.Type + "> " + o.Text }

// Error is an error from BioLang. Kind names it: NameError, TypeError,
// Interrupted, or ArgumentError for a value BioLang cannot take. Output is
// what the call printed before it failed.
type Error struct{ Kind, Message, Output string }

// Error gives the kind and the message. A message from Eval already starts
// with its kind and points into the source, so the kind is not added twice.
func (e *Error) Error() string {
	if strings.HasPrefix(e.Message, e.Kind+":") {
		return e.Message
	}
	return e.Kind + ": " + e.Message
}

const maxDepth = 200

// float is a float64 that JSON writes with a fraction or exponent, so that
// BioLang reads it as a Float: encoding/json writes 6.0 as 6, an Int.
type float float64

func (f float) MarshalJSON() ([]byte, error) {
	text := strconv.FormatFloat(float64(f), 'g', -1, 64)
	if !strings.ContainsAny(text, ".e") {
		text += ".0"
	}
	return []byte(text), nil
}

func nonFinite(f float64) map[string]any {
	switch {
	case math.IsNaN(f):
		return map[string]any{"$float": "NaN"}
	case f > 0:
		return map[string]any{"$float": "Infinity"}
	default:
		return map[string]any{"$float": "-Infinity"}
	}
}

func encodeFloat(f float64) any {
	if math.IsNaN(f) || math.IsInf(f, 0) {
		return nonFinite(f)
	}
	return float(f)
}

// encodeWire turns a Go value into wire JSON text.
func encodeWire(value any) (string, error) {
	tree, err := toWire(value, 0)
	if err != nil {
		return "", err
	}
	text, err := json.Marshal(tree)
	return string(text), err
}

func argumentError(format string, args ...any) error {
	return &Error{Kind: "ArgumentError", Message: fmt.Sprintf(format, args...)}
}

// text refuses a string that is not UTF-8: encoding/json would write each
// bad byte as U+FFFD, so BioLang would get a different string.
func text(s, what string) (string, error) {
	if utf8.ValidString(s) {
		return s, nil
	}
	at := 0
	for at < len(s) {
		r, size := utf8.DecodeRuneInString(s[at:])
		if r == utf8.RuneError && size == 1 {
			break
		}
		at += size
	}
	return "", argumentError("%s is not valid UTF-8 (byte %d of %d)", what, at, len(s))
}

func texts(items []string, what string) error {
	for _, item := range items {
		if _, err := text(item, what); err != nil {
			return err
		}
	}
	return nil
}

func toWire(value any, depth int) (any, error) {
	if depth > maxDepth {
		return nil, argumentError("the value nests more than %d deep; does a slice or map contain itself?", maxDepth)
	}
	next := depth + 1
	list := func(items []any) ([]any, error) {
		out := make([]any, len(items))
		for i, item := range items {
			w, err := toWire(item, next)
			if err != nil {
				return nil, err
			}
			out[i] = w
		}
		return out, nil
	}
	switch v := value.(type) {
	case nil:
		return nil, nil
	case bool:
		return v, nil
	case string:
		return text(v, "a string")
	case float64:
		return encodeFloat(v), nil
	case float32:
		return encodeFloat(float64(v)), nil
	case DNA:
		seq, err := text(string(v), "a DNA sequence")
		return map[string]any{"$dna": seq}, err
	case RNA:
		seq, err := text(string(v), "an RNA sequence")
		return map[string]any{"$rna": seq}, err
	case Protein:
		seq, err := text(string(v), "a protein sequence")
		return map[string]any{"$protein": seq}, err
	case Set:
		items, err := list(v.Items)
		return map[string]any{"$set": items}, err
	case Tuple:
		items, err := list(v)
		return map[string]any{"$tuple": items}, err
	case Table:
		rows := make([]any, len(v.Rows))
		for i, row := range v.Rows {
			if len(row) != len(v.Columns) {
				return nil, argumentError("table row %d has %d values for %d columns", i, len(row), len(v.Columns))
			}
			cells, err := list(row)
			if err != nil {
				return nil, err
			}
			rows[i] = cells
		}
		if err := texts(v.Columns, "a column name"); err != nil {
			return nil, err
		}
		columns := v.Columns
		if columns == nil {
			columns = []string{}
		}
		body := map[string]any{"columns": columns, "rows": rows}
		if v.Meta != nil {
			body["meta"] = v.Meta
		}
		return map[string]any{"$table": body}, nil
	case Matrix:
		if len(v.Data) != v.NRow*v.NCol {
			return nil, argumentError("%d values do not fill %d x %d", len(v.Data), v.NRow, v.NCol)
		}
		data := make([]any, len(v.Data))
		for i, x := range v.Data {
			data[i] = encodeFloat(x)
		}
		if err := texts(v.RowNames, "a row name"); err != nil {
			return nil, err
		}
		if err := texts(v.ColNames, "a column name"); err != nil {
			return nil, err
		}
		body := map[string]any{"nrow": v.NRow, "ncol": v.NCol, "data": data}
		if v.RowNames != nil {
			body["row_names"] = v.RowNames
		}
		if v.ColNames != nil {
			body["col_names"] = v.ColNames
		}
		if v.Levels != nil {
			for factor, categories := range v.Levels {
				if err := texts(append([]string{factor}, categories...), "a category"); err != nil {
					return nil, err
				}
			}
			body["levels"] = v.Levels
		}
		return map[string]any{"$matrix": body}, nil
	case Opaque:
		if v.Handle == 0 {
			return nil, argumentError("a %s came out of BioLang without a Go form and cannot be sent back", v.Type)
		}
		return map[string]any{"$handle": v.Handle}, nil
	}
	// Other numbers, slices and maps, by kind.
	r := reflect.ValueOf(value)
	switch r.Kind() {
	case reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64:
		return r.Int(), nil
	case reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64, reflect.Uintptr:
		if r.Uint() > math.MaxInt64 {
			return nil, argumentError("%d is too large for a BioLang Int (64 bits)", r.Uint())
		}
		return int64(r.Uint()), nil
	case reflect.Float32, reflect.Float64:
		return encodeFloat(r.Float()), nil
	case reflect.Slice, reflect.Array:
		if r.Kind() == reflect.Slice && r.IsNil() {
			return []any{}, nil
		}
		items := make([]any, r.Len())
		for i := range items {
			items[i] = r.Index(i).Interface()
		}
		return list(items)
	case reflect.Map:
		if r.Type().Key().Kind() != reflect.String {
			return nil, argumentError("a record's keys are strings; this map's keys are %s", r.Type().Key())
		}
		fields := make(map[string]any, r.Len())
		tagged := false
		for _, key := range r.MapKeys() {
			w, err := toWire(r.MapIndex(key).Interface(), next)
			if err != nil {
				return nil, err
			}
			name, err := text(key.String(), "a record key")
			if err != nil {
				return nil, err
			}
			tagged = tagged || strings.HasPrefix(name, "$")
			fields[name] = w
		}
		if tagged {
			return map[string]any{"$record": fields}, nil
		}
		return fields, nil
	case reflect.Pointer, reflect.Interface:
		if r.IsNil() {
			return nil, nil
		}
		return toWire(r.Elem().Interface(), next)
	}
	return nil, argumentError("BioLang has no value for a Go %T", value)
}

// decodeWire turns wire JSON text into a Go value.
func decodeWire(text []byte) (any, error) {
	decoder := json.NewDecoder(bytes.NewReader(text))
	decoder.UseNumber()
	var tree any
	if err := decoder.Decode(&tree); err != nil {
		return nil, err
	}
	return fromWire(tree)
}

func number(n json.Number) (any, error) {
	if strings.ContainsAny(string(n), ".eE") {
		return n.Float64()
	}
	return n.Int64()
}

func fromWire(tree any) (any, error) {
	switch v := tree.(type) {
	case json.Number:
		return number(v)
	case []any:
		out := make([]any, len(v))
		for i, item := range v {
			d, err := fromWire(item)
			if err != nil {
				return nil, err
			}
			out[i] = d
		}
		return out, nil
	case map[string]any:
		if handle, isHandle := v["$handle"]; isHandle {
			return opaque(handle, v)
		}
		tag := ""
		for key := range v {
			if strings.HasPrefix(key, "$") {
				tag = key
			}
		}
		if tag == "" {
			return fields(v)
		}
		if len(v) != 1 {
			return nil, fmt.Errorf("a wire tag object has one key; got %d", len(v))
		}
		return tagged(tag, v[tag])
	}
	return tree, nil
}

func opaque(handle any, object map[string]any) (Opaque, error) {
	number, _ := handle.(json.Number)
	id, err := number.Int64()
	if err != nil {
		return Opaque{}, fmt.Errorf("a $handle is a whole number, not %v", handle)
	}
	kind, _ := object["type"].(string)
	shown, _ := object["text"].(string)
	o := Opaque{Handle: id, Type: kind, Text: shown}
	if shownFields, has := object["fields"].(map[string]any); has {
		if o.Fields, err = fields(shownFields); err != nil {
			return Opaque{}, err
		}
	}
	return o, nil
}

func fields(object map[string]any) (map[string]any, error) {
	out := make(map[string]any, len(object))
	for key, field := range object {
		d, err := fromWire(field)
		if err != nil {
			return nil, err
		}
		out[key] = d
	}
	return out, nil
}

func strs(v any) []string {
	items, _ := v.([]any)
	if items == nil {
		return nil
	}
	out := make([]string, len(items))
	for i, item := range items {
		out[i], _ = item.(string)
	}
	return out
}

func tagged(tag string, body any) (any, error) {
	text, _ := body.(string)
	switch tag {
	case "$float":
		switch text {
		case "NaN":
			return math.NaN(), nil
		case "Infinity":
			return math.Inf(1), nil
		case "-Infinity":
			return math.Inf(-1), nil
		}
		return nil, fmt.Errorf("unknown $float %v", body)
	case "$dna":
		return DNA(text), nil
	case "$rna":
		return RNA(text), nil
	case "$protein":
		return Protein(text), nil
	case "$set", "$tuple":
		items, err := fromWire(body)
		if err != nil {
			return nil, err
		}
		list, _ := items.([]any)
		if tag == "$set" {
			return Set{Items: list}, nil
		}
		return Tuple(list), nil
	case "$map", "$record":
		object, _ := body.(map[string]any)
		return fields(object)
	case "$table":
		object, _ := body.(map[string]any)
		rows, _ := object["rows"].([]any)
		table := Table{Columns: strs(object["columns"]), Rows: make([][]any, len(rows))}
		// The dictionary stays as the JSON gave it, to go back as it came.
		table.Meta, _ = object["meta"].(map[string]any)
		for i, row := range rows {
			cells, err := fromWire(row)
			if err != nil {
				return nil, err
			}
			table.Rows[i], _ = cells.([]any)
		}
		return table, nil
	case "$matrix":
		object, _ := body.(map[string]any)
		size := func(key string) int {
			n, _ := object[key].(json.Number).Int64()
			return int(n)
		}
		data, _ := object["data"].([]any)
		matrix := Matrix{NRow: size("nrow"), NCol: size("ncol"), Data: make([]float64, len(data)),
			RowNames: strs(object["row_names"]), ColNames: strs(object["col_names"])}
		if levels, ok := object["levels"].(map[string]any); ok {
			matrix.Levels = make(map[string][]string, len(levels))
			for factor, categories := range levels {
				matrix.Levels[factor] = strs(categories)
			}
		}
		for i, x := range data {
			d, err := fromWire(x)
			if err != nil {
				return nil, err
			}
			switch n := d.(type) {
			case float64:
				matrix.Data[i] = n
			case int64:
				matrix.Data[i] = float64(n)
			}
		}
		return matrix, nil
	case "$opaque":
		object, _ := body.(map[string]any)
		kind, _ := object["type"].(string)
		shown, _ := object["text"].(string)
		return Opaque{Type: kind, Text: shown}, nil
	}
	return nil, fmt.Errorf("unknown wire tag %s", tag)
}
