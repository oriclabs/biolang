# BioLang syntax reference

The grammar in EBNF-like notation, the operator precedence table, and runnable examples of
the forms SKILL.md only mentions. From the BioLang grammar reference
(biolang.dev/docs/language/grammar.html), checked against `bl` 1.9.0.

Notation: `=` defines, `|` separates alternatives, `[ ]` is optional, `{ }` repeats zero
or more times, `" "` is a terminal.

## Statements

```text
statement      = import_stmt | from_import_stmt | let_stmt | const_stmt | assign_stmt
               | fn_decl | struct_decl | enum_decl | trait_decl | impl_block | type_alias
               | for_stmt | while_stmt | return_stmt | break_stmt | continue_stmt
               | assert_stmt | pipeline_stmt | stage_stmt | defer_stmt
               | parallel_for_stmt | unless_stmt | guard_stmt | expression ;

import_stmt       = "import" STRING [ "as" IDENT ] ;
from_import_stmt  = "from" STRING "import" IDENT { "," IDENT } ;
let_stmt          = "let" ( IDENT [ ":" type_expr ] | destructure ) "=" expression ;
destructure       = "[" IDENT { "," IDENT } [ "," "..." IDENT ] "]"
                  | "{" IDENT { "," IDENT } [ "," "..." IDENT ] "}" ;
const_stmt        = "const" IDENT [ ":" type_expr ] "=" expression ;
assign_stmt       = target ( "=" | "+=" | "-=" | "*=" | "/=" | "?=" ) expression ;
fn_decl           = { DOC_COMMENT } "fn" IDENT "(" [ param_list ] ")" [ "->" type_expr ]
                    [ "where" expression ] block ;
param             = IDENT [ ":" type_expr ] [ "=" expression ] | "..." IDENT ;
struct_decl       = "struct" IDENT "{" { IDENT [ ":" type_expr ] [ "=" expression ] [ "," ] } "}" ;
enum_decl         = "enum" IDENT "{" { IDENT [ "(" IDENT { "," IDENT } ")" ] [ "," ] } "}" ;
trait_decl        = "trait" IDENT "{" { "fn" IDENT "(" [ param_list ] ")" [ "->" type_expr ] [ block ] } "}" ;
impl_block        = "impl" IDENT [ "for" IDENT ] "{" { fn_decl } "}" ;
pipeline_stmt     = "pipeline" ( IDENT | STRING ) [ "(" param_list ")" ] block ;
stage_stmt        = "stage" ( IDENT | STRING ) "->" expression ;
defer_stmt        = "defer" expression ;
parallel_for_stmt = "parallel" "for" IDENT "in" expression block ;
for_stmt          = "for" ( IDENT | destructure | "(" IDENT { "," IDENT } ")" ) "in" expression
                    [ "when" expression ] block [ "else" block ] ;
while_stmt        = "while" expression block ;
assert_stmt       = "assert" expression [ "," expression ] ;
unless_stmt       = "unless" expression block ;
guard_stmt        = "guard" expression "else" block ;
```

- Newlines end statements. Semicolons do not separate statements.
- Type annotations are accepted and not checked.
- `return` outside a function, and `break` or `continue` outside a loop, are syntax errors;
  use `exit()` to stop a script.
- `parallel for` currently runs one item at a time.
- A struct field with `= expression` is filled in when a literal leaves it out. A trait
  method with a body is a default for every `impl`.
- Enum variants are used by their bare name (`Plus`, not `Strand.Plus`).

## Expressions

```text
expression     = pipe_expr ;
pipe_expr      = binary_expr { ( "|>" | "|>>" ) pipe_target } ;
pipe_target    = postfix_expr | "into" IDENT | "then" IDENT "->" expression ;
unary_expr     = ( "-" | "!" ) unary_expr | "not" and_operand | postfix_expr ;
postfix_op     = "(" [ arg_list ] ")"                   (* call *)
               | "[" expression "]"                     (* index; a range gives a slice *)
               | "[" [ expr ] ":" [ expr ] [ ":" [ expr ] ] "]"   (* slice *)
               | "." IDENT | "?." IDENT ;               (* field, safe field *)
arg            = [ IDENT ":" ] expression | "..." expression ;   (* named, spread *)
lambda_expr    = "|" [ IDENT { "," IDENT } ] "|" ( expression | block ) ;  (* no defaults *)
if_expr        = "if" expression block { "else" "if" expression block } [ "else" block ]
               | "if" expression "then" expression { "else" "if" expression "then" expression }
                 [ "else" expression ] ;
match_expr     = "match" expression "{" { pattern [ "if" expression ] "=>" ( expression | block ) [ "," ] } "}" ;
try_expr       = "try" block "catch" [ IDENT ] block ;
list_comprehension = "[" expression "for" IDENT "in" expression [ "if" expression ] "]" ;
record_literal = "{" [ ( IDENT | STRING | keyword ) ":" expression | "..." expression ] ... "}" ;
set_literal    = "#{" [ expression { "," expression } ] "}" ;
```

Patterns in `match`: literals (Int, Float, Str, Bool, `nil`), a name (binds the value),
`_`, an enum variant `Circle(r)`, a type pattern `Int(n)` / `Str(_)`, and `p1 | p2`.
Negative numbers, lists, records and ranges are not patterns: use a guard,
`n if n < 0 => ...`. A match with no matching arm gives `nil`.

## Operator precedence

Lowest to highest:

| Level | Operators | Notes |
|---|---|---|
| 1 | `\|>` `\|>>` | pipe, tap pipe |
| 2 | `??` | nil coalescing; also catches a missing field |
| 3 | `\|\|` `or` | |
| 4 | `&&` `and` | |
| 5 | `^` | bitwise XOR |
| 6 | `&` | bitwise AND: looser than `==`, so bracket it |
| 7 | `==` `!=` `in` `not in` | chain |
| 8 | `<` `<=` `>` `>=` | chain: `a < b < c` is `a < b and b < c` |
| 9 | `<<` `>>` | shift |
| 10 | `as` | conversion: `3.7 as Int` is 3 |
| 11 | `..` `..=` | range; do not chain |
| 12 | `+` `-` `++` | `++` joins lists and strings |
| 13 | `*` `/` `%` | `/` always gives a Float |
| 14 | `-` `!` (prefix) | |
| 15 | `**` | right-associative: `-2 ** 2` is -4 |
| 16 | `()` `[]` `.` `?.` | postfix |

`not x` covers everything up to the next `and` or `or`, so `not 1 == 2` is `true`. The right
side of `|>` is a call, so an operator after it applies to the pipe's result:
`xs |> len() + 1` is `(xs |> len()) + 1`.

## Line continuation

A newline is ignored after `|>`, `|>>`, `=>`, `->`, `,`, `:`, `=`, an opening bracket,
any binary operator, `else`, `do` and `when`. A line that starts with `|>`, `|>>`, `.` or a
binary operator such as `+`, `==`, `&&` or `??` continues the previous line. A leading `-`
does not.

## Literals

- Int `1_000_000`; Float `3.14`, `1.0e-10`; Bool `true`/`false`; `nil` (also spelled `null`).
- Strings: `"..."` with escapes `\n \t \r \0 \\ \" \xHH \u{...}`; `"""..."""` is
  dedented; `r"..."` has no escapes; `f"... {expr} {x:.2f} ..."` interpolates, with
  `\{` and `\}` for literal braces.
- `dna"ACGT"` (A C G T N and IUPAC codes R Y W S M K B D H V), `rna"ACGU"`,
  `protein"MKT*"` (20 amino acids plus X B Z J U O and `*`), `qual"IIII"`. Lower case is
  stored as upper case.
- Regex `/ab+c/i` (flags i g m s), read as a regex only where a value is expected.
- Comments `#` to end of line; `##` directly before `fn` is a doc comment.

## Reserved words

`let const fn if else then for while in match return break continue assert try catch
import from as struct enum trait impl pipeline stage defer parallel unless guard with given
otherwise yield async await do end when retry where into and or not true false nil null`.
`type` is not reserved.

## The forms, run

```biolang
let xs = [10, 20, 30, 40, 50]
println(xs[1:3], xs[-1], xs[::2])            # [20, 30] 50 [10, 30, 50]
println(1 < 2 < 3, 30 in xs, 25 not in xs)    # true true true
println(not 1 == 2, 3.7 as Int, -2 ** 2)      # true 3 -4
println(range(1, 4), [1, 2, 3] |> len() + 1)  # [1, 2, 3] 4
println(#{1, 2, 2, 3})                        # #{1, 2, 3}
println("ab" ++ "cd", [1] ++ [2])             # abcd [1, 2]
println(r"C:\new\table", f"brace \{x\}")      # C:\new\table brace {x}

let {gene, chrom} = {gene: "TP53", chrom: "chr17"}
let [first_x, ...rest] = xs
println(gene, chrom, first_x, rest)           # TP53 chr17 10 [20, 30, 40, 50]

let maybe = nil
maybe ?= 5                                    # assigns only when the value is nil
println(maybe)                                # 5

fn sign(n) {
  guard n != 0 else { return "zero" }
  match n {
    m if m < 0 => "negative",
    _ => "positive"
  }
}
println(sign(-3), sign(0), sign(4))           # negative zero positive

fn safe_log(x) where x > 0 { log(x) }
println(try { safe_log(-1) } catch e { e })   # where clause failed: precondition not met

struct Gene { name, chrom = "chr1" }
trait Describe { fn describe(self) -> Str }
impl Describe for Gene { fn describe(self) { f"{self.name} on {self.chrom}" } }
println(Gene { name: "TP53" }.describe())     # TP53 on chr1

enum Strand { Plus, Minus }
println(match Minus { Plus => "+", Minus => "-" })  # -

let both = |x| match x { Int(n) => f"int {n}", Str(s) => f"str {s}", _ => "other" }
println(both(3), both("a"), both(1.5))        # int 3 str a other
```

Loops with `when` and `else`, `unless`, and `defer`:

```biolang
for x in [10, 40, 50] when x > 30 {
  println(x)
}
for x in [] {
  println(x)
} else {
  println("empty")
}
unless false { println("unless ran") }

fn work() {
  defer println("cleanup")
  println("working")
}
work()
```

```text
40
50
empty
unless ran
working
cleanup
```

A pipeline block runs once, binds its last value to its name, and labels steps with
`stage`. With parameters it becomes a function.

```biolang
pipeline summary {
  stage data -> [10, 25, 30, 5]
  stage kept -> data |> filter(|n| n >= 10)
  sum(kept)
}
println(summary)                              # 65

pipeline keep_above(values, threshold) {
  stage kept -> values |> filter(|v| v >= threshold)
  kept
}
println(keep_above([20, 55, 80], 50))         # [55, 80]
```
