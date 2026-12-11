package biolang

// The typed builtin methods (builtins_gen.go) check their value through
// these: a value of another type is an *Error of kind ReturnTypeError,
// naming the builtin, the type it promised and the type it gave. The one
// conversion is an Int where a Float was promised (the sum of Ints, say): it
// is widened to a float64, exactly up to 2^53.

import "fmt"

// returned checks the value a Call gave, as one Go type.
func returned[T any](builtin, want string) func(any, error) (T, error) {
	return func(value any, err error) (T, error) {
		var zero T
		if err != nil {
			return zero, err
		}
		if typed, ok := value.(T); ok {
			return typed, nil
		}
		return zero, wrongType(builtin, want, value)
	}
}

func wrongType(builtin, want string, value any) error {
	return &Error{Kind: "ReturnTypeError", Message: fmt.Sprintf("%s returned %s, not %s", builtin, typeName(value), want)}
}

// typeName is the BioLang type of a Go value from the wire, for the message.
func typeName(value any) string {
	switch v := value.(type) {
	case nil:
		return "Nil"
	case bool:
		return "Bool"
	case int64:
		return "Int"
	case float64:
		return "Float"
	case string:
		return "Str"
	case DNA:
		return "DNA"
	case RNA:
		return "RNA"
	case Protein:
		return "Protein"
	case Set:
		return "Set"
	case Tuple:
		return "Tuple"
	case []any:
		return "List"
	case Table:
		return "Table"
	case Matrix:
		return "Matrix"
	case map[string]any:
		return "Record"
	case Opaque:
		return v.Type
	}
	return fmt.Sprintf("%T", value)
}

func asFloat(builtin string) func(any, error) (float64, error) {
	return func(value any, err error) (float64, error) {
		if n, ok := value.(int64); ok && err == nil {
			return float64(n), nil
		}
		return returned[float64](builtin, "Float")(value, err)
	}
}

func asInt(builtin string) func(any, error) (int64, error) {
	return returned[int64](builtin, "Int")
}

func asBool(builtin string) func(any, error) (bool, error) {
	return returned[bool](builtin, "Bool")
}

func asStr(builtin string) func(any, error) (string, error) {
	return returned[string](builtin, "Str")
}

func asDNA(builtin string) func(any, error) (DNA, error) {
	return returned[DNA](builtin, "DNA")
}

func asRNA(builtin string) func(any, error) (RNA, error) {
	return returned[RNA](builtin, "RNA")
}

func asProtein(builtin string) func(any, error) (Protein, error) {
	return returned[Protein](builtin, "Protein")
}

func asList(builtin string) func(any, error) ([]any, error) {
	return returned[[]any](builtin, "List")
}

func asTable(builtin string) func(any, error) (Table, error) {
	return returned[Table](builtin, "Table")
}

func asRecord(builtin string) func(any, error) (map[string]any, error) {
	return returned[map[string]any](builtin, "Record")
}
