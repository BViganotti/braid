//! Resolved grammar model: terminals, nonterminals, productions, precedence.
//!
//! The DSL is first parsed into [`crate::syntax::RawGrammar`], then resolved
//! here. Resolution assigns dense indices, materializes implicit literal
//! terminals, computes production precedence and runs validation. Parser
//! crates never touch names or raw syntax.

use crate::actions::{ActionExpr, validate_action};
use crate::diagnostic::{Diagnostic, Diagnostics};
use crate::regex::Regex;
use crate::span::Span;
use std::collections::{BTreeSet, HashMap};

/// Associativity of a precedence declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Assoc {
    Left,
    Right,
    NonAssoc,
}

impl Assoc {
    pub const fn as_str(self) -> &'static str {
        match self {
            Assoc::Left => "left",
            Assoc::Right => "right",
            Assoc::NonAssoc => "nonassoc",
        }
    }
}

/// A precedence level and its associativity. Higher levels bind tighter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Precedence {
    pub level: u16,
    pub assoc: Assoc,
}

/// A terminal's matching rule.
#[derive(Clone, Debug)]
pub enum TerminalPattern {
    /// Exact literal text.
    Literal(String),
    /// Compiled regular expression, matched as a prefix.
    Regex(Regex),
}

impl TerminalPattern {
    pub fn literal(&self) -> Option<&str> {
        match self {
            TerminalPattern::Literal(s) => Some(s),
            TerminalPattern::Regex(_) => None,
        }
    }

    pub fn display(&self) -> String {
        match self {
            TerminalPattern::Literal(s) => format!("\"{}\"", escape_literal(s)),
            TerminalPattern::Regex(r) => format!("/{}/", r.source()),
        }
    }

    pub fn is_nullable(&self) -> bool {
        match self {
            TerminalPattern::Literal(s) => s.is_empty(),
            TerminalPattern::Regex(r) => r.is_nullable(),
        }
    }

    /// Matches at a character offset, returning the end character offset.
    pub fn match_len(&self, chars: &[char], start: usize) -> Option<usize> {
        match self {
            TerminalPattern::Literal(lit) => {
                let mut j = start;
                for expected in lit.chars() {
                    match chars.get(j) {
                        Some(&actual) if actual == expected => j += 1,
                        _ => return None,
                    }
                }
                Some(j)
            }
            TerminalPattern::Regex(r) => r.match_end(chars, start),
        }
    }
}

fn escape_literal(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}

/// A declared or implicitly materialized terminal.
#[derive(Clone, Debug)]
pub struct Terminal {
    pub index: usize,
    pub name: String,
    pub pattern: TerminalPattern,
    pub precedence: Option<Precedence>,
    pub ignored: bool,
    pub declared: bool,
    pub span: Span,
}

impl Terminal {
    pub fn display(&self) -> String {
        self.pattern.display()
    }

    pub fn is_literal(&self, text: &str) -> bool {
        matches!(&self.pattern, TerminalPattern::Literal(s) if s == text)
    }
}

/// A nonterminal. Its productions live in [`Grammar::rules`].
#[derive(Clone, Debug)]
pub struct Nonterminal {
    pub index: usize,
    pub name: String,
    pub span: Span,
}

/// One right-hand-side symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Symbol {
    Terminal(usize),
    Nonterminal(usize),
}

impl Symbol {
    pub fn terminal_index(self) -> Option<usize> {
        match self {
            Symbol::Terminal(t) => Some(t),
            Symbol::Nonterminal(_) => None,
        }
    }

    pub fn nonterminal_index(self) -> Option<usize> {
        match self {
            Symbol::Nonterminal(n) => Some(n),
            Symbol::Terminal(_) => None,
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Symbol::Terminal(_))
    }
}

/// A resolved production.
#[derive(Clone, Debug)]
pub struct Production {
    pub id: usize,
    pub lhs: usize,
    pub rhs: Vec<Symbol>,
    /// Effective precedence: `%prec`, else rightmost terminal with precedence.
    pub precedence: Option<Precedence>,
    pub action: ActionExpr,
    pub span: Span,
}

impl Production {
    pub fn rhs_len(&self) -> usize {
        self.rhs.len()
    }

    pub fn display(&self, grammar: &Grammar) -> String {
        let mut out = String::new();
        out.push_str(grammar.nonterminal_name(self.lhs));
        out.push_str(" ->");
        for sym in &self.rhs {
            out.push(' ');
            match sym {
                Symbol::Terminal(t) => out.push_str(grammar.terminal_name(*t)),
                Symbol::Nonterminal(n) => out.push_str(grammar.nonterminal_name(*n)),
            }
        }
        if self.rhs.is_empty() {
            out.push_str(" ε");
        }
        if let Some(p) = self.precedence {
            out.push_str(&format!("  [{} {}]", p.assoc.as_str(), p.level));
        }
        if self.action != ActionExpr::Default {
            out.push_str(&format!(" => {}", self.action.to_source()));
        }
        out
    }
}

/// The resolved grammar consumed by every parser and by the Studio.
#[derive(Clone, Debug)]
pub struct Grammar {
    pub name: String,
    pub start: usize,
    pub terminals: Vec<Terminal>,
    pub nonterminals: Vec<Nonterminal>,
    pub productions: Vec<Production>,
    /// Production ids grouped by left-hand nonterminal, in declaration order.
    pub rules: Vec<Vec<usize>>,
    /// Highest declared precedence level (0 when none).
    pub max_precedence: u16,
    terminal_by_name: HashMap<String, usize>,
    terminal_by_literal: HashMap<String, usize>,
    nonterminal_by_name: HashMap<String, usize>,
}

impl Grammar {
    pub(crate) fn from_parts(
        name: String,
        start: usize,
        terminals: Vec<Terminal>,
        nonterminals: Vec<Nonterminal>,
        productions: Vec<Production>,
        max_precedence: u16,
    ) -> Self {
        let mut terminal_by_name = HashMap::new();
        let mut terminal_by_literal = HashMap::new();
        for t in &terminals {
            if t.declared {
                terminal_by_name.insert(t.name.clone(), t.index);
            }
            if let Some(lit) = t.pattern.literal() {
                terminal_by_literal.entry(lit.to_string()).or_insert(t.index);
            }
        }
        let mut nonterminal_by_name = HashMap::new();
        for n in &nonterminals {
            nonterminal_by_name.insert(n.name.clone(), n.index);
        }
        let mut rules = vec![Vec::new(); nonterminals.len()];
        for p in &productions {
            if let Some(list) = rules.get_mut(p.lhs) {
                list.push(p.id);
            }
        }
        Self {
            name,
            start,
            terminals,
            nonterminals,
            productions,
            rules,
            max_precedence,
            terminal_by_name,
            terminal_by_literal,
            nonterminal_by_name,
        }
    }

    /// Parses and validates a grammar source.
    pub fn parse(source: &str) -> Result<Grammar, Vec<Diagnostic>> {
        let (grammar, diagnostics) = Self::parse_with_diagnostics(source);
        match grammar {
            Some(g) if !diagnostics.iter().any(Diagnostic::is_error) => Ok(g),
            _ => Err(diagnostics),
        }
    }

    /// Parses a grammar, returning a usable model even when errors were found.
    ///
    /// The Studio uses this to display partial structure; tests should use
    /// [`Grammar::parse`].
    pub fn parse_with_diagnostics(source: &str) -> (Option<Grammar>, Vec<Diagnostic>) {
        crate::syntax::parse_source(source)
    }

    pub fn terminal_count(&self) -> usize {
        self.terminals.len()
    }

    pub fn nonterminal_count(&self) -> usize {
        self.nonterminals.len()
    }

    pub fn production_count(&self) -> usize {
        self.productions.len()
    }

    pub fn terminal(&self, index: usize) -> Option<&Terminal> {
        self.terminals.get(index)
    }

    pub fn nonterminal(&self, index: usize) -> Option<&Nonterminal> {
        self.nonterminals.get(index)
    }

    pub fn production(&self, id: usize) -> Option<&Production> {
        self.productions.get(id)
    }

    pub fn terminal_name(&self, index: usize) -> &str {
        self.terminals
            .get(index)
            .map(|t| t.name.as_str())
            .unwrap_or("?")
    }

    pub fn nonterminal_name(&self, index: usize) -> &str {
        self.nonterminals
            .get(index)
            .map(|n| n.name.as_str())
            .unwrap_or("?")
    }

    pub fn terminal_index(&self, name: &str) -> Option<usize> {
        self.terminal_by_name.get(name).copied()
    }

    pub fn terminal_by_literal(&self, literal: &str) -> Option<usize> {
        self.terminal_by_literal.get(literal).copied()
    }

    pub fn nonterminal_index(&self, name: &str) -> Option<usize> {
        self.nonterminal_by_name.get(name).copied()
    }

    pub fn productions_for(&self, nt: usize) -> &[usize] {
        self.rules.get(nt).map(Vec::as_slice).unwrap_or(&[])
    }

    /// All non-ignored terminals, in declaration order.
    pub fn significant_terminals(&self) -> impl Iterator<Item = &Terminal> {
        self.terminals.iter().filter(|t| !t.ignored)
    }

    /// A compact signature used by tests and the Studio header.
    pub fn summary(&self) -> String {
        format!(
            "{}: {} nonterminals, {} terminals, {} productions, {} precedence levels",
            self.name,
            self.nonterminals.len(),
            self.terminals.len(),
            self.productions.len(),
            self.max_precedence
        )
    }

    /// Computes nonterminals reachable from the start symbol.
    pub fn reachable_nonterminals(&self) -> Vec<bool> {
        let mut seen = vec![false; self.nonterminals.len()];
        let mut stack = vec![self.start];
        while let Some(nt) = stack.pop() {
            if nt >= seen.len() || seen[nt] {
                continue;
            }
            seen[nt] = true;
            for &pid in self.productions_for(nt) {
                if let Some(p) = self.production(pid) {
                    for sym in &p.rhs {
                        if let Symbol::Nonterminal(n) = sym {
                            if !seen[*n] {
                                stack.push(*n);
                            }
                        }
                    }
                }
            }
        }
        seen
    }

    /// Computes which nonterminals can derive a terminal-only string.
    pub fn productive_nonterminals(&self) -> Vec<bool> {
        let mut productive = vec![false; self.nonterminals.len()];
        loop {
            let mut changed = false;
            for p in &self.productions {
                if productive.get(p.lhs).copied().unwrap_or(false) {
                    continue;
                }
                let ok = p.rhs.iter().all(|sym| match sym {
                    Symbol::Terminal(_) => true,
                    Symbol::Nonterminal(n) => productive.get(*n).copied().unwrap_or(false),
                });
                if ok && p.lhs < productive.len() {
                    productive[p.lhs] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        productive
    }

    /// Computes nullable nonterminals (can derive the empty string).
    pub fn nullable_nonterminals(&self) -> Vec<bool> {
        let mut nullable = vec![false; self.nonterminals.len()];
        loop {
            let mut changed = false;
            for p in &self.productions {
                if nullable.get(p.lhs).copied().unwrap_or(false) {
                    continue;
                }
                let ok = p.rhs.iter().all(|sym| match sym {
                    Symbol::Terminal(_) => false,
                    Symbol::Nonterminal(n) => nullable.get(*n).copied().unwrap_or(false),
                });
                if ok && p.lhs < nullable.len() {
                    nullable[p.lhs] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        nullable
    }

    /// Returns the set of terminals that can appear first in a sentential form
    /// derived from `nt`. Nullable nonterminals are reflected by
    /// [`Grammar::nullable_nonterminals`]. Computation is a fixed point, so
    /// cyclic grammars terminate.
    pub fn first_of(&self, nt: usize, nullable: &[bool]) -> BTreeSet<usize> {
        let all = self.first_sets(nullable);
        all.get(nt).cloned().unwrap_or_default()
    }

    /// Computes FIRST sets for every nonterminal.
    pub fn first_sets(&self, nullable: &[bool]) -> Vec<BTreeSet<usize>> {
        let mut first = vec![BTreeSet::new(); self.nonterminals.len()];
        loop {
            let mut changed = false;
            for p in &self.productions {
                if p.lhs >= first.len() {
                    continue;
                }
                let mut contribution = BTreeSet::new();
                for sym in &p.rhs {
                    match sym {
                        Symbol::Terminal(t) => {
                            contribution.insert(*t);
                            break;
                        }
                        Symbol::Nonterminal(n) => {
                            if let Some(set) = first.get(*n) {
                                contribution.extend(set.iter().copied());
                            }
                            if !nullable.get(*n).copied().unwrap_or(false) {
                                break;
                            }
                        }
                    }
                }
                for t in contribution {
                    if first[p.lhs].insert(t) {
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        first
    }
}

/// Validation of a resolved grammar. Called by the syntax layer.
pub(crate) fn validate_grammar(grammar: &Grammar, diagnostics: &mut Diagnostics) {
    if grammar.nonterminals.is_empty() {
        diagnostics.push(Diagnostic::error("G200", "grammar has no rules"));
        return;
    }
    if grammar.start >= grammar.nonterminals.len() {
        diagnostics.push(Diagnostic::error("G201", "start symbol is not a nonterminal"));
        return;
    }
    if grammar.productions.is_empty() {
        diagnostics.push(Diagnostic::error("G202", "grammar has no productions"));
    }

    for t in &grammar.terminals {
        if t.pattern.is_nullable() {
            diagnostics.push(
                Diagnostic::error(
                    "G203",
                    format!(
                        "terminal `{}` can match the empty string, which would loop the scanner",
                        t.name
                    ),
                )
                .with_span(t.span),
            );
        }
    }

    let nullable = grammar.nullable_nonterminals();
    let productive = grammar.productive_nonterminals();
    if !productive.get(grammar.start).copied().unwrap_or(false) {
        diagnostics.push(
            Diagnostic::error(
                "G204",
                format!(
                    "start symbol `{}` cannot derive any finite token string",
                    grammar.nonterminal_name(grammar.start)
                ),
            )
            .with_span(grammar.nonterminals[grammar.start].span),
        );
    }
    let reachable = grammar.reachable_nonterminals();
    for (i, nt) in grammar.nonterminals.iter().enumerate() {
        if !reachable.get(i).copied().unwrap_or(false) {
            diagnostics.push(
                Diagnostic::warning(
                    "G205",
                    format!("nonterminal `{}` is unreachable from the start symbol", nt.name),
                )
                .with_span(nt.span),
            );
        }
        if !productive.get(i).copied().unwrap_or(false) {
            diagnostics.push(
                Diagnostic::warning(
                    "G206",
                    format!("nonterminal `{}` cannot derive a finite token string", nt.name),
                )
                .with_span(nt.span),
            );
        }
    }

    for p in &grammar.productions {
        let mut is_terminal = Vec::with_capacity(p.rhs.len());
        for sym in &p.rhs {
            match sym {
                Symbol::Terminal(t) => {
                    is_terminal.push(true);
                    if grammar.terminal(*t).map(|x| x.ignored).unwrap_or(false) {
                        diagnostics.push(
                            Diagnostic::error(
                                "G207",
                                format!(
                                    "production `{}` uses ignored terminal `{}`",
                                    p.display(grammar),
                                    grammar.terminal_name(*t)
                                ),
                            )
                            .with_span(p.span),
                        );
                    }
                }
                Symbol::Nonterminal(_) => is_terminal.push(false),
            }
        }
        validate_action(&p.action, p.rhs.len(), &is_terminal, diagnostics);
    }

    // Validate that every production is reachable through the production graph;
    // the nonterminal warning above covers most cases, but a production on a
    // reachable nonterminal can still use an unreachable nonterminal.
    for p in &grammar.productions {
        for sym in &p.rhs {
            if let Symbol::Nonterminal(n) = sym {
                if !reachable.get(*n).copied().unwrap_or(false) {
                    diagnostics.push(
                        Diagnostic::warning(
                            "G208",
                            format!(
                                "production `{}` references unreachable nonterminal `{}`",
                                p.display(grammar),
                                grammar.nonterminal_name(*n)
                            ),
                        )
                        .with_span(p.span),
                    );
                }
            }
        }
    }

    // Nullable-cycle warning: a nullable nonterminal that can derive only
    // nullable forms is legal for Earley but often a grammar bug.
    for (i, _) in grammar.nonterminals.iter().enumerate() {
        if !nullable.get(i).copied().unwrap_or(false) {
            continue;
        }
        let mut all_nullable = true;
        for &pid in grammar.productions_for(i) {
            let Some(p) = grammar.production(pid) else {
                continue;
            };
            if !p.rhs.iter().all(|sym| match sym {
                Symbol::Terminal(_) => false,
                Symbol::Nonterminal(n) => nullable.get(*n).copied().unwrap_or(false),
            }) {
                all_nullable = false;
                break;
            }
        }
        if all_nullable && !grammar.productions_for(i).is_empty() {
            diagnostics.push(
                Diagnostic::warning(
                    "G209",
                    format!(
                        "nonterminal `{}` can only derive the empty string",
                        grammar.nonterminal_name(i)
                    ),
                )
                .with_span(grammar.nonterminals[i].span),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calc() -> Grammar {
        let src = r#"
            grammar Calc;
            %token NUMBER /[0-9]+/
            %token PLUS "+"
            %token STAR "*"
            %token LPAREN "("
            %token RPAREN ")"
            %ignore WS /[ \t\n]+/
            %left PLUS
            %left STAR
            expr : expr PLUS term => node("add", $1, $3)
                 | term
                 ;
            term : term STAR atom => node("mul", $1, $3)
                 | atom
                 ;
            atom : NUMBER => node("num", $1)
                 | LPAREN expr RPAREN
                 ;
        "#;
        Grammar::parse(src).expect("calc grammar")
    }

    #[test]
    fn grammar_resolves_symbols_and_precedence() {
        let g = calc();
        assert_eq!(g.name, "Calc");
        assert_eq!(g.start, g.nonterminal_index("expr").unwrap());
        assert_eq!(g.nonterminal_count(), 3);
        assert_eq!(g.terminal_count(), 6);
        assert_eq!(g.production_count(), 6);
        assert_eq!(g.productions_for(g.start).len(), 2);
        assert_eq!(g.max_precedence, 2);
        let plus = g.productions_for(g.start)[0];
        let prec = g.production(plus).unwrap().precedence.unwrap();
        assert_eq!(prec.level, 1);
        assert_eq!(prec.assoc, Assoc::Left);
        assert!(g.summary().contains("Calc"));
    }

    #[test]
    fn implicit_literals_are_materialized() {
        let g = Grammar::parse(r#"s : "a" "b" ;"#).unwrap();
        assert_eq!(g.terminal_count(), 2);
        assert_eq!(g.terminal_by_literal("a"), Some(0));
        assert_eq!(g.terminal_by_literal("b"), Some(1));
        assert_eq!(g.terminal_name(0), "a");
        assert!(!g.terminals[0].declared);
    }

    #[test]
    fn literal_rhs_reuses_declared_terminal() {
        let g = Grammar::parse("%token A \"a\"\ns : A \"a\" ;").unwrap();
        assert_eq!(g.terminal_count(), 1);
        assert_eq!(g.productions[0].rhs[0], Symbol::Terminal(0));
        assert_eq!(g.productions[0].rhs[1], Symbol::Terminal(0));
    }

    #[test]
    fn nullable_and_productive_analysis() {
        let g = Grammar::parse("s : maybe \"x\" ;\nmaybe : | maybe ;\n").unwrap();
        let nullable = g.nullable_nonterminals();
        assert!(nullable[g.nonterminal_index("maybe").unwrap()]);
        assert!(!nullable[g.nonterminal_index("s").unwrap()]);
        let productive = g.productive_nonterminals();
        assert!(productive[g.start]);
        assert!(g.reachable_nonterminals()[g.start]);
    }

    #[test]
    fn validation_reports_unreachable_and_undefined() {
        let (grammar, diagnostics) =
            Grammar::parse_with_diagnostics("s : t ;\nt : \"x\" ;\nu : \"y\" ;");
        assert!(grammar.is_some());
        assert!(diagnostics.iter().any(|d| d.code == "G205"));
        let errors = Grammar::parse("s : missing ;").unwrap_err();
        assert!(errors.iter().any(|d| d.code == "G300"));
        let errors = Grammar::parse("%token WS / */\ns : WS ;").unwrap_err();
        assert!(errors.iter().any(|d| d.code == "G203" || d.code == "G207"));
    }

    #[test]
    fn nonproductive_start_is_an_error() {
        let errors = Grammar::parse("s : s ;").unwrap_err();
        assert!(errors.iter().any(|d| d.code == "G204"));
    }

    #[test]
    fn precedence_override_is_resolved() {
        let g = Grammar::parse(
            "%token MINUS \"-\"\n%left MINUS\ns : s s %prec MINUS | \"a\" ;",
        )
        .unwrap();
        let p = &g.productions[0];
        assert_eq!(p.precedence.unwrap().level, 1);
    }

    #[test]
    fn first_sets_terminate_on_cycles() {
        let g = Grammar::parse("s : a \"x\" ;\na : s | \"y\" ;").unwrap();
        let nullable = g.nullable_nonterminals();
        let first = g.first_of(g.start, &nullable);
        assert!(first.contains(&g.terminal_by_literal("y").unwrap()));
        assert!(!first.contains(&g.terminal_by_literal("x").unwrap()));
    }
}
