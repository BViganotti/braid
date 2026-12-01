# Example walkthroughs

The five embedded examples are loaded from `examples/` at compile time. Each
one demonstrates a different part of the workbench.

## JSON — unambiguous grammar, full AST

`examples/json.braid`, `examples/inputs/json.txt`

What to notice:

- literal terminals (`"true"`, `"{"`, `":"`) and regex terminals (strings,
  numbers) in one grammar;
- mutually recursive values, objects, arrays and list actions;
- both Earley and LALR accept the input;
- the LALR table is clean;
- the AST tab reports a token round-trip because every action retains its
  punctuation tokens (`text($1)`, `text($2)`, …);
- the raw AST JSON is deterministic and can be copied out of the panel.

Try changing `"tags"` to an empty array or nesting another object. Both parsers
should continue to agree.

## Calculator — real ambiguity, resolved conflicts

`examples/calc.braid`, `examples/inputs/calc.txt`

What to notice:

- the expression grammar `expr : expr OP expr | …` is genuinely ambiguous to
  Earley, even though `%left`/`%right` lines resolve the LALR table;
- the Conflicts tab lists every shift/reduce cell **and** the precedence
  resolution; resolved conflicts are not hidden;
- the Ambiguity tab shows two concrete trees for the same token stream;
- the LALR tree respects precedence, while the Earley tab is explicitly "first
  derivation";
- unary minus uses `%prec CARET`.

This is the clearest example of Braid's policy: precedence is an LALR decision,
not a lie about the parser forest.

## Mini language — statements, blocks and comments

`examples/mini.braid`, `examples/inputs/mini.txt`

What to notice:

- keywords declared before the identifier pattern, so `if` does not become an
  identifier;
- line comments as an ignored regex terminal;
- strings with escaped quotes;
- `if`/`else` with braced bodies, so the dangling-else ambiguity is avoided;
- sequenced programs built by left recursion.

The expression grammar still has ambiguous productions with precedence, so the
LALR tab is clean but Earley can find multiple expression trees. That contrast
is intentional.

## Lists — nullable recursion and flattening

`examples/lists.braid`, `examples/inputs/lists.txt`

What to notice:

- an empty list base (`entries : => list()`) and a left-recursive extension;
- `list($1, $2)` flattens nested list values rather than nesting one list per
  element;
- both parsers accept empty and non-empty documents;
- AST reconstruction omits commas because the actions do not retain them. The
  AST tab reports the round-trip status honestly; the Grammar tab shows the
  exact actions.

Try adding `text($2)` for the comma if you want a full token reconstruction.

## Dangling else — ambiguous and LALR-conflicted

`examples/ambiguous.braid`, `examples/inputs/ambiguous.txt`

What to notice:

- the classic grammar is ambiguous for the nested `if` input;
- the Ambiguity tab shows two full start-symbol witnesses with the same token
  sequence;
- the LALR table has an unresolved shift/reduce conflict on `else`;
- the LALR parser **refuses** the conflicted cell instead of silently choosing
  the nearest `if`;
- the conflict card includes both candidate actions and the explanation that no
  precedence level exists.

This is the negative-control example: Braid must not pretend it can parse the
grammar deterministically.

## Adding your own example

1. Put a grammar in `examples/name.braid` and a sample in
   `examples/inputs/name.txt`.
2. Add an `embed!(...)` entry in
   `crates/braid-studio/src/examples.rs`.
3. Run `cargo test -p braid-studio examples` and the conformance example suite.

The `embed!` macro uses `include_str!`, so the files become part of the binary;
there is no runtime file lookup.
