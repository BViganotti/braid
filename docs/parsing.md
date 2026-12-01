# Parsing semantics

## Earley

Braid implements a chart recognizer over terminals. Each chart state records a
production, a dot and an origin. States also carry the concrete RHS children
discovered so far. A completed state is turned into a derivation and offered to
every state in its origin chart set that expects the completed nonterminal.

Two details matter for soundness:

- **Nullable completion.** A nullable nonterminal can complete in the same
  chart set where an item starts expecting it. When an item expecting `A` is
  predicted at position `i`, Braid immediately consumes any already-known
  zero-width derivation of `A` at `i`. The normal completer handles non-empty
  spans.
- **Deduplication.** States are deduplicated by production, dot, origin and
  child identities. This terminates on left-recursive and cyclic grammars while
  preserving distinct derivations.

The parser stops with an explicit limit error if a chart set or the whole chart
exceeds its budget. It never returns a partial parse as if it were complete.

### Forest and ambiguity

Every distinct completed derivation for `(nonterminal, start, end)` is stored.
A node with two or more distinct alternatives is ambiguous. Braid reports:

- the first ambiguous node in deterministic order;
- two complete parse trees that differ at that node;
- the number of ambiguous nodes found before the reporting limit.

Witness generation materializes one tree with alternative A and one with
alternative B, resolving all other choices the same way. The two witnesses are
therefore guaranteed to be distinct concrete parses of the same token stream.

## LALR(1)

1. Compute nullable nonterminals, FIRST sets and FOLLOW sets by fixed point.
2. Build LR(0) item sets with sorted kernels and transitions.
3. Build canonical LR(1) item sets with a bounded BFS.
4. Merge canonical states that share a kernel (this is the LALR construction).
5. Build ACTION/GOTO cells, resolving shift/reduce by precedence when both
   sides have levels; reduce/reduce conflicts are never resolved automatically.
6. Parse deterministically with an explicit state/value stack.

The LALR table exposes every conflict:

```text
state 7 on ELSE
  shift 9
  reduce stmt -> IF expr THEN stmt
  precedence: shift has none, production has none
  resolution: conflict (parser refuses this cell)
```

The parser treats an unresolved conflict cell as an error with expected tokens;
it does not pick an arbitrary action. This is why a grammar can be Earley-valid
and LALR-conflicted without Braid pretending the LALR parser works.

## Agreement

For a grammar whose LALR table has no unresolved conflict, Braid requires that
Earley and LALR agree on acceptance for every fixture. Agreement is tested both
ways: accepted by one implies accepted by the other. Token streams are shared,
so disagreement can only come from the algorithms, not from lexing.

Precedence-resolved shift/reduce conflicts are not "unresolved": they have a
declared winner and the table contains one action. They still appear in the
conflict view with their resolution, because the developer should see them.

## AST selection

Earley's forest can contain many parses. The AST builder consumes a concrete
tree. `EarleyResult::tree` exposes the first complete derivation in chart order.
The Studio labels this "first derivation" rather than "the parse" when the
grammar is ambiguous, and shows witnesses separately.

For unambiguous grammars the first derivation is the only derivation. For
ambiguous grammars, LALR precedence may choose a different tree; the Studio
shows both the LALR tree and the Earley witness so the difference is visible.
