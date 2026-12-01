//! Parser and resolver for the grammar DSL.
//!
//! [`parse_source`] is the only public entry point. It lexes, parses into a raw
//! name-based model, resolves names to dense indices, computes precedence and
//! validates the result. Errors are accumulated where recovery is safe.

use crate::actions::{ActionExpr, parse_action};
use crate::diagnostic::{Diagnostic, Diagnostics};
use crate::grammar::{
    Assoc, Grammar, Nonterminal, Precedence, Production, Symbol, Terminal, TerminalPattern,
    validate_grammar,
};
use crate::lexer::{DslToken, DslTokenKind, lex};
use crate::regex::Regex;
use crate::span::Span;
use std::collections::HashMap;

const MAX_RULES: usize = 512;
const MAX_PRODUCTIONS: usize = 4096;
const MAX_TERMINALS: usize = 512;
const MAX_DIAGNOSTICS: usize = 100;

/// A symbol as written in the DSL, before name resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RawSymbol {
    Name(String, Span),
    Literal(String, Span),
}

impl RawSymbol {
    pub fn span(&self) -> Span {
        match self {
            RawSymbol::Name(_, span) | RawSymbol::Literal(_, span) => *span,
        }
    }
}

/// One alternative of a raw rule.
#[derive(Clone, Debug)]
pub struct RawAlternative {
    pub rhs: Vec<RawSymbol>,
    pub prec: Option<(RawSymbol, Span)>,
    pub action: ActionExpr,
    pub span: Span,
}

/// A raw rule, with alternatives possibly merged from repeated definitions.
#[derive(Clone, Debug)]
pub struct RawRule {
    pub lhs: String,
    pub lhs_span: Span,
    pub alternatives: Vec<RawAlternative>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct RawTerminal {
    pub name: String,
    pub name_span: Span,
    pub pattern: TerminalPattern,
    pub ignored: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct RawPrecedence {
    pub assoc: Assoc,
    pub symbols: Vec<RawSymbol>,
    pub span: Span,
}

/// The un-resolved grammar directly represented by the DSL.
#[derive(Clone, Debug, Default)]
pub struct RawGrammar {
    pub name: String,
    pub start: Option<(String, Span)>,
    pub terminals: Vec<RawTerminal>,
    pub precedence: Vec<RawPrecedence>,
    pub rules: Vec<RawRule>,
}

/// Parses and resolves a grammar source.
pub fn parse_source(source: &str) -> (Option<Grammar>, Vec<Diagnostic>) {
    let lexed = lex(source);
    let mut diagnostics = Diagnostics::new();
    diagnostics.extend(lexed.diagnostics);
    let mut parser = SyntaxParser {
        tokens: &lexed.tokens,
        pos: 0,
        diagnostics,
        raw: RawGrammar {
            name: "Grammar".to_string(),
            ..RawGrammar::default()
        },
        errors_emitted: 0,
    };
    parser.run();
    let RawGrammar {
        name,
        start,
        terminals,
        precedence,
        rules,
    } = parser.raw;
    let mut diagnostics = parser.diagnostics;
    if diagnostics.has_errors() && diagnostics.len() >= MAX_DIAGNOSTICS {
        diagnostics.push(Diagnostic::error(
            "G299",
            "too many grammar errors; remaining input was not checked",
        ));
    }
    let grammar = resolve(
        name,
        start,
        terminals,
        precedence,
        rules,
        &mut diagnostics,
    );
    (grammar, diagnostics.into_vec())
}

struct SyntaxParser<'a> {
    tokens: &'a [DslToken],
    pos: usize,
    diagnostics: Diagnostics,
    raw: RawGrammar,
    errors_emitted: usize,
}

impl<'a> SyntaxParser<'a> {
    fn peek(&self) -> &DslTokenKind {
        self.tokens
            .get(self.pos)
            .map(|t| &t.kind)
            .unwrap_or(&DslTokenKind::Eof)
    }

    fn peek_at(&self, offset: usize) -> &DslTokenKind {
        self.tokens
            .get(self.pos + offset)
            .map(|t| &t.kind)
            .unwrap_or(&DslTokenKind::Eof)
    }

    fn span(&self) -> Span {
        self.tokens
            .get(self.pos)
            .map(|t| t.span)
            .unwrap_or_default()
    }

    fn span_at(&self, offset: usize) -> Span {
        self.tokens
            .get(self.pos + offset)
            .map(|t| t.span)
            .unwrap_or_default()
    }

    fn bump(&mut self) -> DslTokenKind {
        let kind = self.peek().clone();
        if self.pos < self.tokens.len() {
            self.pos += 1;
        }
        kind
    }

    fn eat(&mut self, kind: &DslTokenKind) -> bool {
        if self.peek() == kind {
            self.bump();
            true
        } else {
            false
        }
    }

    fn error(&mut self, code: &'static str, message: impl Into<String>, span: Span) {
        if self.errors_emitted >= MAX_DIAGNOSTICS {
            return;
        }
        self.errors_emitted += 1;
        self.diagnostics
            .push(Diagnostic::error(code, message).with_span(span));
    }

    fn at_rule_start(&self) -> bool {
        matches!(self.peek(), DslTokenKind::Ident(_))
            && matches!(self.peek_at(1), DslTokenKind::Colon)
    }

    fn run(&mut self) {
        if matches!(self.peek(), DslTokenKind::Ident(name) if name == "grammar")
            && !matches!(self.peek_at(1), DslTokenKind::Colon)
        {
            self.bump();
            match self.bump() {
                DslTokenKind::Ident(name) => {
                    if name.is_empty() {
                        self.error("G310", "grammar name cannot be empty", self.span());
                    }
                    self.raw.name = name;
                }
                other => self.error(
                    "G311",
                    format!("expected a grammar name, found {}", other.describe()),
                    self.span(),
                ),
            }
            self.eat(&DslTokenKind::Semi);
        }

        loop {
            if matches!(self.peek(), DslTokenKind::Eof) {
                break;
            }
            if self.errors_emitted >= MAX_DIAGNOSTICS {
                break;
            }
            match self.peek().clone() {
                DslTokenKind::Directive(name) => {
                    self.bump();
                    self.directive(&name);
                }
                DslTokenKind::Ident(_) if matches!(self.peek_at(1), DslTokenKind::Colon) => {
                    self.rule();
                }
                DslTokenKind::Semi => {
                    self.bump();
                }
                other => {
                    self.error(
                        "G312",
                        format!(
                            "expected a directive or rule, found {}",
                            other.describe()
                        ),
                        self.span(),
                    );
                    self.bump();
                }
            }
        }
    }

    fn directive(&mut self, name: &str) {
        match name {
            "start" => self.directive_start(),
            "token" => self.directive_terminal(false),
            "ignore" => self.directive_terminal(true),
            "left" | "right" | "nonassoc" => self.directive_precedence(name),
            other => {
                let span = self.tokens.get(self.pos.saturating_sub(1)).map(|t| t.span).unwrap_or_default();
                self.error(
                    "G313",
                    format!("unknown directive `%{other}`; expected start, token, ignore, left, right or nonassoc"),
                    span,
                );
                self.skip_directive();
            }
        }
    }

    fn skip_directive(&mut self) {
        while !matches!(
            self.peek(),
            DslTokenKind::Semi
                | DslTokenKind::Eof
                | DslTokenKind::Directive(_)
                | DslTokenKind::Ident(_)
        ) {
            self.bump();
        }
        if self.at_rule_start() || matches!(self.peek(), DslTokenKind::Directive(_)) {
            return;
        }
        self.eat(&DslTokenKind::Semi);
    }

    fn directive_start(&mut self) {
        let span = self.span();
        let name = match self.bump() {
            DslTokenKind::Ident(name) => name,
            other => {
                self.error(
                    "G314",
                    format!("expected a nonterminal after `%start`, found {}", other.describe()),
                    span,
                );
                self.eat(&DslTokenKind::Semi);
                return;
            }
        };
        if self.raw.start.is_some() {
            self.error("G315", "duplicate `%start` directive", span);
        } else {
            self.raw.start = Some((name, span));
        }
        self.eat(&DslTokenKind::Semi);
    }

    fn directive_terminal(&mut self, ignored: bool) {
        let start = self.span();
        let name = match self.bump() {
            DslTokenKind::Ident(name) => name,
            other => {
                self.error(
                    "G316",
                    format!(
                        "expected a terminal name after `%{}`, found {}",
                        if ignored { "ignore" } else { "token" },
                        other.describe()
                    ),
                    start,
                );
                self.skip_directive();
                return;
            }
        };
        let name_span = self.tokens.get(self.pos - 1).map(|t| t.span).unwrap_or(start);
        let pattern = match self.peek().clone() {
            DslTokenKind::String(text) => {
                self.bump();
                TerminalPattern::Literal(text)
            }
            DslTokenKind::Regex(src) => {
                self.bump();
                match Regex::compile(&src) {
                    Ok(regex) => TerminalPattern::Regex(regex),
                    Err(err) => {
                        self.error(
                            "G317",
                            format!("invalid terminal pattern for `{name}`: {err}"),
                            self.span_at(0).saturating_sub_span(name_span),
                        );
                        // Keep going without a pattern; resolve will skip this
                        // terminal so indices stay coherent.
                        self.eat(&DslTokenKind::Semi);
                        return;
                    }
                }
            }
            other => {
                self.error(
                    "G318",
                    format!(
                        "expected a string or /pattern/ for terminal `{name}`, found {}",
                        other.describe()
                    ),
                    self.span(),
                );
                self.skip_directive();
                return;
            }
        };
        if self.raw.terminals.len() >= MAX_TERMINALS {
            self.error(
                "G319",
                format!("grammar declares more than {MAX_TERMINALS} terminals"),
                start,
            );
            self.skip_directive();
            return;
        }
        let end = self.tokens.get(self.pos.saturating_sub(1)).map(|t| t.span).unwrap_or(start);
        self.raw.terminals.push(RawTerminal {
            name,
            name_span,
            pattern,
            ignored,
            span: start.merge(end),
        });
        self.eat(&DslTokenKind::Semi);
    }

    fn directive_precedence(&mut self, keyword: &str) {
        let assoc = match keyword {
            "left" => Assoc::Left,
            "right" => Assoc::Right,
            _ => Assoc::NonAssoc,
        };
        let start = self.tokens.get(self.pos - 1).map(|t| t.span).unwrap_or_default();
        let mut symbols = Vec::new();
        loop {
            match self.peek() {
                DslTokenKind::Ident(_) if !matches!(self.peek_at(1), DslTokenKind::Colon) => {
                    if let DslTokenKind::Ident(name) = self.bump() {
                        symbols.push(RawSymbol::Name(
                            name,
                            self.tokens[self.pos - 1].span,
                        ));
                    }
                }
                DslTokenKind::String(_) => {
                    if let DslTokenKind::String(text) = self.bump() {
                        symbols.push(RawSymbol::Literal(
                            text,
                            self.tokens[self.pos - 1].span,
                        ));
                    }
                }
                _ => break,
            }
        }
        let end = self.tokens.get(self.pos.saturating_sub(1)).map(|t| t.span).unwrap_or(start);
        self.eat(&DslTokenKind::Semi);
        if symbols.is_empty() {
            self.error(
                "G320",
                format!("`%{keyword}` requires at least one terminal"),
                start,
            );
            return;
        }
        self.raw.precedence.push(RawPrecedence {
            assoc,
            symbols,
            span: start.merge(end),
        });
    }

    fn rule(&mut self) {
        let start = self.span();
        let lhs = match self.bump() {
            DslTokenKind::Ident(name) => name,
            _ => return,
        };
        let lhs_span = self.tokens.get(self.pos - 1).map(|t| t.span).unwrap_or(start);
        if !self.eat(&DslTokenKind::Colon) {
            self.error(
                "G321",
                format!("expected `:` after rule name `{lhs}`"),
                self.span(),
            );
            while !matches!(self.peek(), DslTokenKind::Semi | DslTokenKind::Eof) {
                self.bump();
            }
            self.eat(&DslTokenKind::Semi);
            return;
        }
        let mut alternatives = Vec::new();
        loop {
            if self.raw.rules.len() >= MAX_RULES
                && !self.raw.rules.iter().any(|r| r.lhs == lhs)
            {
                self.error(
                    "G322",
                    format!("grammar declares more than {MAX_RULES} rules"),
                    start,
                );
                while !matches!(self.peek(), DslTokenKind::Semi | DslTokenKind::Eof) {
                    self.bump();
                }
                self.eat(&DslTokenKind::Semi);
                return;
            }
            if self.raw.rules.iter().map(|r| r.alternatives.len()).sum::<usize>()
                >= MAX_PRODUCTIONS
            {
                self.error(
                    "G323",
                    format!("grammar declares more than {MAX_PRODUCTIONS} productions"),
                    start,
                );
                while !matches!(self.peek(), DslTokenKind::Semi | DslTokenKind::Eof) {
                    self.bump();
                }
                self.eat(&DslTokenKind::Semi);
                return;
            }
            let alt = self.alternative();
            alternatives.push(alt);
            if self.eat(&DslTokenKind::Pipe) {
                continue;
            }
            if !self.eat(&DslTokenKind::Semi) {
                if self.at_rule_start() || matches!(self.peek(), DslTokenKind::Eof) {
                    self.error(
                        "G324",
                        format!("missing `;` after rule `{lhs}`"),
                        self.span(),
                    );
                } else {
                    self.error(
                        "G325",
                        format!(
                            "expected `|`, `;` or `%` in rule `{lhs}`, found {}",
                            self.peek().describe()
                        ),
                        self.span(),
                    );
                    while !matches!(self.peek(), DslTokenKind::Semi | DslTokenKind::Eof) {
                        self.bump();
                    }
                    self.eat(&DslTokenKind::Semi);
                }
            }
            break;
        }
        let end = self.tokens.get(self.pos.saturating_sub(1)).map(|t| t.span).unwrap_or(start);
        if let Some(existing) = self.raw.rules.iter_mut().find(|r| r.lhs == lhs) {
            existing.alternatives.extend(alternatives);
            existing.span = existing.span.merge(Span::new(start.start, end.end));
        } else {
            self.raw.rules.push(RawRule {
                lhs,
                lhs_span,
                alternatives,
                span: start.merge(end),
            });
        }
    }

    fn alternative(&mut self) -> RawAlternative {
        let start = self.span();
        let mut rhs = Vec::new();
        let mut prec = None;
        let mut action = ActionExpr::Default;
        let mut action_seen = false;
        loop {
            match self.peek().clone() {
                DslTokenKind::Pipe | DslTokenKind::Semi | DslTokenKind::Eof => break,
                DslTokenKind::Ident(name) => {
                    let span = self.span();
                    self.bump();
                    rhs.push(RawSymbol::Name(name, span));
                }
                DslTokenKind::String(text) => {
                    let span = self.span();
                    self.bump();
                    rhs.push(RawSymbol::Literal(text, span));
                }
                DslTokenKind::Arrow => {
                    let arrow_span = self.span();
                    self.bump();
                    if action_seen {
                        self.error("G326", "production has more than one action", arrow_span);
                        self.skip_action();
                        continue;
                    }
                    action_seen = true;
                    let (parsed, consumed) = parse_action(
                        self.tokens,
                        self.pos,
                        &mut self.diagnostics,
                    );
                    action = parsed;
                    if consumed == 0 {
                        self.error("G327", "expected an action after `=>`", arrow_span);
                    }
                    self.pos = (self.pos + consumed).min(self.tokens.len().saturating_sub(1));
                }
                DslTokenKind::Directive(name) if name == "prec" => {
                    let span = self.span();
                    self.bump();
                    match self.bump() {
                        DslTokenKind::Ident(name) => {
                            prec = Some((
                                RawSymbol::Name(name, self.tokens[self.pos - 1].span),
                                span,
                            ));
                        }
                        DslTokenKind::String(text) => {
                            prec = Some((
                                RawSymbol::Literal(text, self.tokens[self.pos - 1].span),
                                span,
                            ));
                        }
                        other => {
                            self.error(
                                "G328",
                                format!(
                                    "expected a terminal after `%prec`, found {}",
                                    other.describe()
                                ),
                                self.span(),
                            );
                        }
                    }
                }
                DslTokenKind::Directive(name) => {
                    self.error(
                        "G329",
                        format!("unexpected directive `%{name}` inside a production"),
                        self.span(),
                    );
                    self.bump();
                }
                other => {
                    self.error(
                        "G330",
                        format!("unexpected {} in a production", other.describe()),
                        self.span(),
                    );
                    self.bump();
                }
            }
        }
        let end = self.tokens.get(self.pos.saturating_sub(1)).map(|t| t.span).unwrap_or(start);
        RawAlternative {
            rhs,
            prec,
            action,
            span: start.merge(end),
        }
    }

    fn skip_action(&mut self) {
        let mut depth = 0usize;
        while !matches!(self.peek(), DslTokenKind::Eof) {
            match self.peek() {
                DslTokenKind::LParen => {
                    depth += 1;
                    self.bump();
                }
                DslTokenKind::RParen => {
                    self.bump();
                    depth = depth.saturating_sub(1);
                }
                DslTokenKind::Comma if depth > 0 => {
                    self.bump();
                }
                DslTokenKind::Pipe | DslTokenKind::Semi | DslTokenKind::Directive(_)
                    if depth == 0 =>
                {
                    return;
                }
                _ => {
                    self.bump();
                }
            }
        }
    }
}

trait SpanExt {
    fn saturating_sub_span(self, other: Span) -> Span;
}

impl SpanExt for Span {
    fn saturating_sub_span(self, other: Span) -> Span {
        Span::new(self.start.max(other.end), self.end.max(other.end))
    }
}

struct Resolver {
    name: String,
    terminals: Vec<Terminal>,
    declared_name_to_index: HashMap<String, usize>,
    literal_to_index: HashMap<String, usize>,
    nonterminals: Vec<Nonterminal>,
    nonterminal_by_name: HashMap<String, usize>,
    diagnostics: Diagnostics,
}

fn resolve(
    name: String,
    start: Option<(String, Span)>,
    terminals: Vec<RawTerminal>,
    precedence: Vec<RawPrecedence>,
    rules: Vec<RawRule>,
    diagnostics: &mut Diagnostics,
) -> Option<Grammar> {
    let mut resolver = Resolver {
        name,
        terminals: Vec::new(),
        declared_name_to_index: HashMap::new(),
        literal_to_index: HashMap::new(),
        nonterminals: Vec::new(),
        nonterminal_by_name: HashMap::new(),
        diagnostics: Diagnostics::new(),
    };

    for raw in terminals {
        if resolver.declared_name_to_index.contains_key(&raw.name) {
            resolver.diagnostics.push(
                Diagnostic::error(
                    "G331",
                    format!("terminal `{}` is declared more than once", raw.name),
                )
                .with_span(raw.name_span),
            );
            continue;
        }
        let index = resolver.terminals.len();
        if let Some(literal) = raw.pattern.literal() {
            if let Some(previous) = resolver.literal_to_index.get(literal) {
                resolver.diagnostics.push(
                    Diagnostic::error(
                        "G332",
                        format!(
                            "terminal `{}` duplicates the literal of `{}`; declaration order wins",
                            raw.name,
                            resolver.terminals[*previous].name
                        ),
                    )
                    .with_span(raw.name_span),
                );
            } else {
                resolver.literal_to_index.insert(literal.to_string(), index);
            }
        }
        resolver.declared_name_to_index.insert(raw.name.clone(), index);
        resolver.terminals.push(Terminal {
            index,
            name: raw.name,
            pattern: raw.pattern,
            precedence: None,
            ignored: raw.ignored,
            declared: true,
            span: raw.span,
        });
    }

    for nt in &rules {
        if resolver.declared_name_to_index.contains_key(&nt.lhs) {
            resolver.diagnostics.push(
                Diagnostic::error(
                    "G304",
                    format!(
                        "`{}` is both a terminal and a nonterminal; rename one",
                        nt.lhs
                    ),
                )
                .with_span(nt.lhs_span),
            );
            continue;
        }
        if resolver.nonterminal_by_name.contains_key(&nt.lhs) {
            continue;
        }
        let index = resolver.nonterminals.len();
        resolver.nonterminal_by_name.insert(nt.lhs.clone(), index);
        resolver.nonterminals.push(Nonterminal {
            index,
            name: nt.lhs.clone(),
            span: nt.lhs_span,
        });
    }

    // Precedence directives are processed before production RHS resolution so
    // quoted literals get their levels on first materialization.
    let mut level: u16 = 0;
    for raw in precedence {
        level = level.saturating_add(1);
        let prec = Precedence {
            level,
            assoc: raw.assoc,
        };
        for sym in &raw.symbols {
            match resolver.resolve_terminal_ref(sym) {
                Some(t) => {
                    if resolver.terminals[t].precedence.is_some() {
                        resolver.diagnostics.push(
                            Diagnostic::error(
                                "G333",
                                format!(
                                    "terminal `{}` is assigned precedence more than once",
                                    resolver.terminals[t].name
                                ),
                            )
                            .with_span(sym.span()),
                        );
                    } else {
                        resolver.terminals[t].precedence = Some(prec);
                    }
                }
                None => {
                    resolver.diagnostics.push(
                        Diagnostic::error(
                            "G334",
                            format!(
                                "precedence refers to unknown terminal `{}`",
                                raw_symbol_text(sym)
                            ),
                        )
                        .with_span(sym.span()),
                    );
                }
            }
        }
    }

    let mut productions = Vec::new();
    for raw_rule in &rules {
        let Some(&lhs) = resolver.nonterminal_by_name.get(&raw_rule.lhs) else {
            continue;
        };
        for alt in &raw_rule.alternatives {
            let mut rhs = Vec::new();
            for sym in &alt.rhs {
                match resolver.resolve_rule_symbol(sym) {
                    Some(resolved) => rhs.push(resolved),
                    None => {
                        resolver.diagnostics.push(
                            Diagnostic::error(
                                "G300",
                                format!(
                                    "undefined symbol `{}` in rule `{}`",
                                    raw_symbol_text(sym),
                                    raw_rule.lhs
                                ),
                            )
                            .with_span(sym.span())
                            .with_hint("declare it with %token or add a rule for it"),
                        );
                        // Preserve arity for action validation with a harmless
                        // terminalless placeholder would change indices. Instead
                        // skip the production; the error already fails parse.
                        rhs.clear();
                        break;
                    }
                }
            }
            if rhs.is_empty() && !alt.rhs.is_empty() {
                continue;
            }
            let production_prec = if let Some((raw_prec, prec_span)) = &alt.prec {
                match resolver.resolve_terminal_ref(raw_prec) {
                    Some(t) => match resolver.terminals[t].precedence {
                        Some(p) => Some(p),
                        None => {
                            resolver.diagnostics.push(
                                Diagnostic::error(
                                    "G335",
                                    format!(
                                        "`%prec {}` refers to a terminal without a precedence level",
                                        resolver.terminals[t].name
                                    ),
                                )
                                .with_span(*prec_span),
                            );
                            None
                        }
                    },
                    None => {
                        resolver.diagnostics.push(
                            Diagnostic::error(
                                "G336",
                                format!(
                                    "`%prec` refers to unknown terminal `{}`",
                                    raw_symbol_text(raw_prec)
                                ),
                            )
                            .with_span(*prec_span),
                        );
                        None
                    }
                }
            } else {
                rhs.iter().rev().find_map(|sym| match sym {
                    Symbol::Terminal(t) => resolver.terminals[*t].precedence,
                    Symbol::Nonterminal(_) => None,
                })
            };
            productions.push(Production {
                id: productions.len(),
                lhs,
                rhs,
                precedence: production_prec,
                action: alt.action.clone(),
                span: alt.span,
            });
        }
    }

    if rules.is_empty() {
        resolver
            .diagnostics
            .push(Diagnostic::error("G301", "grammar contains no rules"));
        diagnostics.extend(resolver.diagnostics.into_vec());
        return None;
    }
    if resolver.nonterminals.is_empty() {
        resolver.diagnostics.push(Diagnostic::error(
            "G302",
            "grammar contains no nonterminal rules",
        ));
        diagnostics.extend(resolver.diagnostics.into_vec());
        return None;
    }

    let start = if let Some((name, span)) = start {
        match resolver.nonterminal_by_name.get(&name) {
            Some(&index) => index,
            None => {
                resolver.diagnostics.push(
                    Diagnostic::error(
                        "G337",
                        format!("`%start` names unknown nonterminal `{name}`"),
                    )
                    .with_span(span),
                );
                0
            }
        }
    } else {
        0
    };

    let grammar = Grammar::from_parts(
        resolver.name,
        start,
        resolver.terminals,
        resolver.nonterminals,
        productions,
        level,
    );
    let mut all = resolver.diagnostics;
    validate_grammar(&grammar, &mut all);
    diagnostics.extend(all.into_vec());
    Some(grammar)
}

impl Resolver {
    fn resolve_terminal_ref(&mut self, sym: &RawSymbol) -> Option<usize> {
        match sym {
            RawSymbol::Name(name, _) => self.declared_name_to_index.get(name).copied(),
            RawSymbol::Literal(text, span) => Some(self.materialize_literal(text, *span)),
        }
    }

    fn resolve_rule_symbol(&mut self, sym: &RawSymbol) -> Option<Symbol> {
        match sym {
            RawSymbol::Name(name, span) => {
                if let Some(&t) = self.declared_name_to_index.get(name) {
                    return Some(Symbol::Terminal(t));
                }
                if let Some(&n) = self.nonterminal_by_name.get(name) {
                    return Some(Symbol::Nonterminal(n));
                }
                let _ = span;
                None
            }
            RawSymbol::Literal(text, span) => {
                Some(Symbol::Terminal(self.materialize_literal(text, *span)))
            }
        }
    }

    fn materialize_literal(&mut self, text: &str, span: Span) -> usize {
        if let Some(&index) = self.literal_to_index.get(text) {
            return index;
        }
        let index = self.terminals.len();
        let name = if text.is_empty() {
            "<empty>".to_string()
        } else {
            text.to_string()
        };
        self.terminals.push(Terminal {
            index,
            name,
            pattern: TerminalPattern::Literal(text.to_string()),
            precedence: None,
            ignored: false,
            declared: false,
            span,
        });
        self.literal_to_index.insert(text.to_string(), index);
        index
    }
}

fn raw_symbol_text(sym: &RawSymbol) -> String {
    match sym {
        RawSymbol::Name(name, _) => name.clone(),
        RawSymbol::Literal(text, _) => format!("\"{text}\""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grammar::Symbol;

    fn parse_ok(src: &str) -> Grammar {
        match Grammar::parse(src) {
            Ok(g) => g,
            Err(d) => panic!("unexpected errors: {d:#?}"),
        }
    }

    fn errors(src: &str) -> Vec<Diagnostic> {
        Grammar::parse(src).unwrap_err()
    }

    #[test]
    fn minimal_grammar_and_default_start() {
        let g = parse_ok("s : \"a\" ;");
        assert_eq!(g.name, "Grammar");
        assert_eq!(g.start, 0);
        assert_eq!(g.production_count(), 1);
    }

    #[test]
    fn named_grammar_and_start() {
        let g = parse_ok("grammar G; %start b a : \"a\" ; b : a ;");
        assert_eq!(g.name, "G");
        assert_eq!(g.nonterminal_name(g.start), "b");
        assert_eq!(g.productions_for(1)[0], 1);
    }

    #[test]
    fn repeated_rule_definitions_append() {
        let g = parse_ok("s : \"a\" ; s : \"b\" ;");
        assert_eq!(g.production_count(), 2);
        assert_eq!(g.productions_for(0).len(), 2);
    }

    #[test]
    fn actions_attach_to_alternatives() {
        let g = parse_ok("s : \"a\" => node(\"A\", $1) | \"b\" => $1 ;");
        assert!(matches!(&g.productions[0].action, ActionExpr::Call { name, .. } if name == "node"));
        assert!(matches!(&g.productions[1].action, ActionExpr::Child { index: 1, .. }));
    }

    #[test]
    fn precedence_levels_follow_declaration_order() {
        let g = parse_ok("%left \"+\"\n%right \"^\"\ns : s \"+\" s | s \"^\" s | \"n\" ;");
        let plus = g.terminal_by_literal("+").unwrap();
        let pow = g.terminal_by_literal("^").unwrap();
        assert_eq!(g.terminals[plus].precedence.unwrap().level, 1);
        assert_eq!(g.terminals[pow].precedence.unwrap().assoc, Assoc::Right);
        assert_eq!(g.terminals[pow].precedence.unwrap().level, 2);
        // Rightmost terminal wins.
        assert_eq!(g.productions[0].precedence.unwrap().level, 1);
    }

    #[test]
    fn precedence_accepts_named_terminals() {
        let g = parse_ok("%token PLUS \"+\"\n%left PLUS\ns : s PLUS s | \"n\" ;");
        assert_eq!(g.productions[0].precedence.unwrap().level, 1);
    }

    #[test]
    fn syntax_errors_are_collected() {
        let d = errors("s : \"a\"");
        assert!(d.iter().any(|x| x.code == "G324"));
        let d = errors("s : foo ;");
        assert!(d.iter().any(|x| x.code == "G300"));
        let d = errors("%unknown x\ns : \"a\" ;");
        assert!(d.iter().any(|x| x.code == "G313"));
        let d = errors("%start nope\ns : \"a\" ;");
        assert!(d.iter().any(|x| x.code == "G337"));
        let d = errors("");
        assert!(d.iter().any(|x| x.code == "G301"));
    }

    #[test]
    fn bad_patterns_and_duplicate_names_are_errors() {
        let d = errors("%token A /[/;\ns : A ;");
        assert!(d.iter().any(|x| x.code == "G317"));
        let d = errors("%token A \"a\"\n%token A \"b\"\ns : A ;");
        assert!(d.iter().any(|x| x.code == "G331"));
        let d = errors("%token A \"a\"\n%token B \"a\"\ns : A ;");
        assert!(d.iter().any(|x| x.code == "G332"));
    }

    #[test]
    fn malformed_constructs_do_not_panic() {
        let inputs = [
            "%",
            "%token",
            "%token A",
            "%start",
            "%left",
            "s",
            "s :",
            "s : |",
            "s : \"a\" =>",
            "s : \"a\" => node(",
            "s : \"a\" %prec",
            "s : \"a\" %prec NOPE ;",
            "s : \"a\" => node(\"x\", $99) ;",
            "grammar",
            "grammar G",
            "s : \"a\" ; ; ;",
            "%token A /a/ %token B /b/ s : A B ;",
        ];
        for src in inputs {
            let (grammar, diagnostics) = parse_source(src);
            assert!(grammar.is_some() || diagnostics.iter().any(|d| d.is_error()), "{src}");
        }
    }

    #[test]
    fn ignored_terminals_cannot_be_consumed() {
        let d = errors("%token WS / +/\n%ignore WS2 / +/\ns : WS2 ;");
        assert!(d.iter().any(|x| x.code == "G207"));
    }

    #[test]
    fn pattern_terminal_is_used_before_identifier() {
        let g = parse_ok("%token ID /[a-z]+/\ns : ID ;");
        assert_eq!(g.productions[0].rhs, vec![Symbol::Terminal(0)]);
    }

    #[test]
    fn diagnostic_budget_stops_runaway_input() {
        let src = "x : ".to_string() + &"? ".repeat(500);
        let d = errors(&src);
        assert!(d.iter().any(|x| x.is_error()));
    }
}
