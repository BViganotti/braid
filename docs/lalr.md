# LALR(1) construction and conflict policy

## Pipeline

1. **Nullable, FIRST, FOLLOW.** Fixed points over grammar productions.
2. **Canonical LR(1).** Start from `S' -> . S` with lookahead `$`. Closure
   computes `FIRST(β a)` for each item `A -> α . B β`. Successors become new
   states, keyed by the complete sorted item set.
3. **LALR merge.** Canonical states sharing the same LR(0) kernel
   (`(production, dot)` pairs) are merged. Lookahead sets and item lists are
   unioned. Transitions must agree after renumbering; a disagreement is an
   internal error, not a guess.
4. **ACTION/GOTO.** Shifts come from terminal transitions, gotos from
   nonterminal transitions, reduces from completed items and their lookaheads,
   accept from the augmented item with `$`.
5. **Conflict resolution.** Each cell keeps all candidates. Precedence may set
   a resolved action; unresolved cells remain errors.

The merge is the standard canonical-LR(1)-then-merge construction. It is not
SLR and does not use FOLLOW sets to assign reduce lookaheads. The classic
grammar

```text
S -> L = R | R
L -> * R | id
R -> L
```

is therefore clean even though SLR(1) conflicts on it; the suite tests this.

## Conflict resolution

For a shift/reduce pair on terminal `t` and production `p`:

| Terminal precedence | Production precedence | Result |
|---|---|---|
| higher | lower | shift |
| lower | higher | reduce |
| equal, left | — | reduce |
| equal, right | — | shift |
| equal, nonassoc | — | cell is an error |
| missing on either side | — | unresolved |

Reduce/reduce is always unresolved. A shift with multiple reduces resolves only
when precedence makes the shift beat **every** reduce; otherwise the cell stays
unresolved. No rule order is used.

Every conflict is reported, including resolved ones:

```text
state 5 on PLUS: shift/reduce conflict [reduce e -> e PLUS e / shift state 3]
  equal precedence 1 with left associativity reduces
```

The parser reads only `Cell::resolved`. If a cell is reached with no winner, it
returns `LalrError::Conflict` with the conflict explanation and expected
terminals. It never chooses the first candidate.

## Bounds

- canonical states: 5,000
- items per closure: 20,000
- table cells: 500,000
- parser steps: 1,000,000
- consecutive reductions: 50,000

Exceeding a build bound is a `TableError`. Exceeding a parse bound is
`LalrError::Limit`. The Studio exports at most 300 states/conflicts and labels
truncation; that is an export limit, not a table-construction shortcut.

## Determinism

- Item sets are `BTreeSet`s; closures and kernels are sorted.
- Transitions are sorted by symbol (terminals before nonterminals by enum
  order, then index).
- Merged states are numbered by first canonical occurrence.
- Candidate actions are `BTreeSet`s; conflicts are appended in state/terminal
  order.
- Cell and conflict arrays are rebuilt identically, which the conformance suite
  checks for all 100 grammars.
