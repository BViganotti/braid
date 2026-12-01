# Grammar DSL reference

Braid grammars are small text files. Every construct is validated; errors carry
stable codes and byte spans that the Studio renders next to the editor.

```braid
grammar Name;              // optional

%start expr                // optional; defaults to the first rule
%token NAME /pattern/      // terminal matched by a regex
%token LITERAL "text"      // terminal matched by exact text
%ignore WS /[ \t\n]+/      // skipped terminal
%left PLUS MINUS           // precedence, lowest level first
%right CARET
%nonassoc EQ

expr : expr PLUS term => node("add", $1, $3)
     | term
     ;
```

## Lexical rules

- Identifiers: `[A-Za-z_][A-Za-z0-9_]*`.
- Strings: double quoted with `\n \r \t \0 \\ \" \/` escapes.
- Patterns: slash delimited, for example `/[0-9]+/` or `/"[^"]*"/`. A slash
  inside a pattern is escaped as `\/`.
- Comments: `// line`, `# line`, and `/* block */` (blocks nest up to 16).
- Whitespace between tokens is insignificant.
- Directives are case-sensitive and begin with `%`.

## Terminals

A terminal is declared exactly once with `%token` or `%ignore`. A string
literal used in a production without a declared terminal creates an implicit
literal terminal. Declared literal terminals are reused when the same text is
written in a production.

Matching is:

1. at each input position, ignored terminals are skipped repeatedly using the
   longest match;
2. the significant terminal with the longest match wins;
3. equal-length matches are broken by terminal declaration order (declared
   terminals first, then implicit literals in first-use order).

Patterns are prefix-matched. A terminal pattern that can match the empty string
is rejected (`G203`) because it would make scanning non-terminating.

The regular-expression engine supports literals, `.`, classes `[a-z]`,
`[^...]`, escapes (`\d \w \s \D \W \S \n \r \t \xHH`), grouping, alternation and
`* + ? {m} {m,} {m,n}` with a maximum repeat of 255. It is simulated as an NFA;
there is no exponential backtracking.

## Nonterminals and productions

```braid
name : symbols => action | other symbols | ;
```

- An empty alternative is allowed and denotes ε.
- Repeating a left-hand side appends alternatives.
- A production may end with `%prec TOKEN` to set its precedence explicitly.
- Without `%prec`, a production inherits the precedence of its rightmost
  terminal that has a level.

Nonterminals and declared terminals share a namespace. A name cannot be both
(`G304`).

## Actions

Actions are data, not executable code. Supported expressions:

| Form | Meaning |
|---|---|
| omitted | node named after the production's left-hand side |
| `$n` | the 1-based n-th RHS child |
| `"text"` | a synthetic string (does not contribute source text) |
| `node("kind", args...)` | a node with children |
| `empty("kind")` | a node with no children |
| `list(args...)` | a list, flattening nested lists |
| `text($n)` | the token text of a terminal child |
| `pass($n)` | the child unchanged |

`node` and `empty` require a literal string kind. `text` requires a terminal
child. Unknown builders, out-of-range children and excessive nesting are
rejected during grammar validation, never at parse time.

## Precedence

Each `%left`, `%right` or `%nonassoc` line increments the precedence level.
Higher levels bind tighter. The associativity belongs to the terminal and is
used by LALR shift/reduce resolution:

- higher terminal or production level wins;
- on equal levels, left reduces, right shifts, non-associative is a conflict;
- if either side has no level, the conflict is reported, not guessed.

Earley parsing never silently discards derivations. Precedence only affects the
LALR table and the deterministic AST choice; ambiguity witnesses still describe
the full forest.

## Validation

Resolution checks at least:

- duplicate terminals (`G331`), duplicate literal patterns (`G332`),
  duplicate precedence (`G333`);
- unknown directive / `%start` / `%prec` targets (`G313`, `G337`, `G336`);
- undefined RHS symbols (`G300`);
- ignored terminals used in productions (`G207`);
- empty-matching terminals (`G203`);
- unreachable (`G205`) and non-productive (`G204`, `G206`) nonterminals;
- nonterminal-only nullable cycles (`G209`);
- action arity, kinds and child references (`G100`–`G116`).

Warnings do not prevent use; errors do. `Grammar::parse_with_diagnostics`
returns the partial model plus all messages for the Studio.
