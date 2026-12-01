//! A small, bounded regular-expression engine for terminal patterns.
//!
//! Braid compiles terminal patterns into an epsilon-NFA and simulates it with
//! a set of states. The simulation is linear in input length per start
//! position and cannot backtrack exponentially. Supported syntax:
//!
//! - literals and `.` (any character)
//! - character classes `[a-z]`, `[^"]`, escapes
//! - grouping, alternation
//! - `*`, `+`, `?`, `{m}`, `{m,}`, `{m,n}`
//!
//! Escapes: `\n \r \t \f \v \\ \. \* \+ \? \| \( \) \[ \] \{ \} \- \^ \d \w
//! \s \D \W \S \xHH`. A regex is always matched as a prefix at a given input
//! offset; the caller chooses the start and Braid keeps the longest match.

use std::fmt;

const MAX_NFA_STATES: usize = 20_000;
const MAX_REPEAT: usize = 255;

#[derive(Clone, Debug, PartialEq, Eq)]
struct CharRange {
    lo: char,
    hi: char,
}

impl CharRange {
    fn contains(&self, ch: char) -> bool {
        self.lo <= ch && ch <= self.hi
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CharClass {
    ranges: Vec<CharRange>,
    negated: bool,
}

impl CharClass {
    fn any() -> Self {
        Self {
            ranges: vec![CharRange {
                lo: '\0',
                hi: char::MAX,
            }],
            negated: false,
        }
    }

    fn single(ch: char) -> Self {
        Self {
            ranges: vec![CharRange { lo: ch, hi: ch }],
            negated: false,
        }
    }

    fn newline() -> Self {
        Self::single('\n')
    }

    fn digit() -> Self {
        Self {
            ranges: vec![CharRange { lo: '0', hi: '9' }],
            negated: false,
        }
    }

    fn word() -> Self {
        Self {
            ranges: vec![
                CharRange { lo: 'a', hi: 'z' },
                CharRange { lo: 'A', hi: 'Z' },
                CharRange { lo: '0', hi: '9' },
                CharRange { lo: '_', hi: '_' },
            ],
            negated: false,
        }
    }

    fn space() -> Self {
        Self {
            ranges: vec![
                CharRange { lo: '\t', hi: '\r' },
                CharRange { lo: ' ', hi: ' ' },
            ],
            negated: false,
        }
    }

    fn matches(&self, ch: char) -> bool {
        let inside = self.ranges.iter().any(|r| r.contains(ch));
        inside != self.negated
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Re {
    Empty,
    One(CharClass),
    Seq(Vec<Re>),
    Alt(Vec<Re>),
    Star(Box<Re>),
    Plus(Box<Re>),
    Opt(Box<Re>),
}

impl Re {
    fn size(&self) -> usize {
        match self {
            Re::Empty | Re::One(_) => 1,
            Re::Seq(items) | Re::Alt(items) => {
                1 + items.iter().map(Re::size).sum::<usize>()
            }
            Re::Star(inner) | Re::Plus(inner) | Re::Opt(inner) => 1 + inner.size(),
        }
    }
}

/// A compiled terminal pattern.
#[derive(Clone, Debug)]
pub struct Regex {
    source: String,
    start: usize,
    states: Vec<NfaState>,
    /// Whether the pattern can match the empty string.
    nullable: bool,
}

#[derive(Clone, Debug, Default)]
struct NfaState {
    eps: Vec<usize>,
    edges: Vec<(CharClass, usize)>,
    accept: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegexError {
    pub message: String,
    /// Character offset in the pattern source.
    pub offset: usize,
}

impl fmt::Display for RegexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (at character {})", self.message, self.offset)
    }
}

struct ReParser {
    chars: Vec<char>,
    pos: usize,
    node_budget: usize,
}

impl ReParser {
    fn new(source: &str) -> Self {
        Self {
            chars: source.chars().collect(),
            pos: 0,
            node_budget: 10_000,
        }
    }

    fn err(&self, message: impl Into<String>) -> RegexError {
        RegexError {
            message: message.into(),
            offset: self.pos,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek();
        if ch.is_some() {
            self.pos += 1;
        }
        ch
    }

    fn eat(&mut self, ch: char) -> bool {
        if self.peek() == Some(ch) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn charge(&mut self) -> Result<(), RegexError> {
        if self.node_budget == 0 {
            return Err(self.err("pattern is too large"));
        }
        self.node_budget -= 1;
        Ok(())
    }

    fn parse(mut self) -> Result<Re, RegexError> {
        let re = self.parse_alt()?;
        if self.pos < self.chars.len() {
            return Err(self.err("unexpected character"));
        }
        if re.size() > 10_000 {
            return Err(self.err("pattern is too large"));
        }
        Ok(re)
    }

    fn parse_alt(&mut self) -> Result<Re, RegexError> {
        let mut branches = vec![self.parse_seq()?];
        while self.eat('|') {
            branches.push(self.parse_seq()?);
        }
        if branches.len() == 1 {
            Ok(branches.pop().unwrap_or(Re::Empty))
        } else {
            self.charge()?;
            Ok(Re::Alt(branches))
        }
    }

    fn parse_seq(&mut self) -> Result<Re, RegexError> {
        let mut items = Vec::new();
        while let Some(ch) = self.peek() {
            if matches!(ch, '|' | ')') {
                break;
            }
            let mut atom = self.parse_atom(ch)?;
            atom = self.parse_quantifier(atom)?;
            items.push(atom);
        }
        match items.len() {
            0 => Ok(Re::Empty),
            1 => Ok(items.pop().unwrap_or(Re::Empty)),
            _ => {
                self.charge()?;
                Ok(Re::Seq(items))
            }
        }
    }

    fn parse_atom(&mut self, ch: char) -> Result<Re, RegexError> {
        self.bump();
        match ch {
            '(' => {
                self.charge()?;
                let inner = self.parse_alt()?;
                if !self.eat(')') {
                    return Err(self.err("unclosed group"));
                }
                Ok(inner)
            }
            '[' => {
                self.charge()?;
                self.parse_class()
            }
            '.' => Ok(Re::One(CharClass::any())),
            '\\' => {
                self.charge()?;
                let class = self.parse_escape_class()?;
                Ok(Re::One(class))
            }
            '*' | '+' | '?' => Err(self.err("quantifier without an atom")),
            ')' => Err(self.err("unmatched closing parenthesis")),
            ']' | '}' => Err(self.err("unmatched closing bracket")),
            c => {
                self.charge()?;
                Ok(Re::One(CharClass::single(c)))
            }
        }
    }

    fn parse_quantifier(&mut self, atom: Re) -> Result<Re, RegexError> {
        match self.peek() {
            Some('*') => {
                self.bump();
                self.charge()?;
                Ok(Re::Star(Box::new(atom)))
            }
            Some('+') => {
                self.bump();
                self.charge()?;
                Ok(Re::Plus(Box::new(atom)))
            }
            Some('?') => {
                self.bump();
                self.charge()?;
                Ok(Re::Opt(Box::new(atom)))
            }
            Some('{') => {
                let save = self.pos;
                self.bump();
                let min = self.parse_u32()?;
                let max = if self.eat(',') {
                    if self.peek() == Some('}') {
                        None
                    } else {
                        Some(self.parse_u32()?)
                    }
                } else {
                    Some(min)
                };
                if !self.eat('}') {
                    self.pos = save;
                    return Ok(atom);
                }
                let min = min as usize;
                let max = max.map(|m| m as usize);
                if min > MAX_REPEAT || max.unwrap_or(min) > MAX_REPEAT {
                    return Err(self.err("repeat count exceeds 255"));
                }
                if let Some(max) = max {
                    if max < min {
                        return Err(self.err("repeat maximum is smaller than minimum"));
                    }
                }
                if min == 0 && max.is_none() {
                    self.charge()?;
                    return Ok(Re::Star(Box::new(atom)));
                }
                let mut parts = Vec::new();
                for _ in 0..min {
                    self.charge()?;
                    parts.push(atom.clone());
                }
                match max {
                    Some(max) => {
                        for _ in min..max {
                            self.charge()?;
                            parts.push(Re::Opt(Box::new(atom.clone())));
                        }
                    }
                    None => {
                        self.charge()?;
                        parts.push(Re::Star(Box::new(atom)));
                    }
                }
                match parts.len() {
                    0 => Ok(Re::Empty),
                    1 => Ok(parts.pop().unwrap_or(Re::Empty)),
                    _ => {
                        self.charge()?;
                        Ok(Re::Seq(parts))
                    }
                }
            }
            _ => Ok(atom),
        }
    }

    fn parse_u32(&mut self) -> Result<u32, RegexError> {
        let start = self.pos;
        let mut value = 0u32;
        while let Some(ch) = self.peek() {
            if let Some(d) = ch.to_digit(10) {
                value = value
                    .checked_mul(10)
                    .and_then(|v| v.checked_add(d))
                    .ok_or_else(|| self.err("repeat count is too large"))?;
                self.bump();
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(self.err("expected a number in repeat"));
        }
        Ok(value)
    }

    fn parse_class(&mut self) -> Result<Re, RegexError> {
        let mut class = CharClass {
            ranges: Vec::new(),
            negated: false,
        };
        if self.eat('^') {
            class.negated = true;
        }
        let mut first = true;
        loop {
            let Some(ch) = self.peek() else {
                return Err(self.err("unclosed character class"));
            };
            if ch == ']' && !first {
                self.bump();
                break;
            }
            self.bump();
            let escaped = if ch == '\\' {
                Some(self.parse_escape_char()?)
            } else {
                None
            };
            let start_char = match escaped {
                Some(e) => e,
                None => {
                    if ch == '[' {
                        return Err(self.err("nested character classes are not supported"));
                    }
                    CharEscape::Char(ch)
                }
            };
            if let CharEscape::Class(c) = start_char {
                class.ranges.extend(c.ranges);
                first = false;
                continue;
            }
            let lo = start_char.char().unwrap_or('\0');
            if self.peek() == Some('-') && self.chars.get(self.pos + 1).copied() != Some(']') {
                self.bump();
                let Some(end) = self.peek() else {
                    return Err(self.err("unclosed character range"));
                };
                self.bump();
                let end_char = if end == '\\' {
                    match self.parse_escape_char()? {
                        CharEscape::Char(c) => c,
                        CharEscape::Class(_) => {
                            return Err(self.err("character class cannot end a range"))
                        }
                    }
                } else {
                    end
                };
                if end_char < lo {
                    return Err(self.err("character range is reversed"));
                }
                class.ranges.push(CharRange { lo, hi: end_char });
            } else {
                class.ranges.push(CharRange { lo, hi: lo });
            }
            first = false;
        }
        if class.ranges.is_empty() {
            return Err(self.err("empty character class"));
        }
        Ok(Re::One(class))
    }

    fn parse_escape_char(&mut self) -> Result<CharEscape, RegexError> {
        let Some(ch) = self.bump() else {
            return Err(self.err("trailing backslash"));
        };
        let class = match ch {
            'n' => CharEscape::Char('\n'),
            'r' => CharEscape::Char('\r'),
            't' => CharEscape::Char('\t'),
            'f' => CharEscape::Char('\u{0c}'),
            'v' => CharEscape::Char('\u{0b}'),
            '0' => CharEscape::Char('\0'),
            'd' => CharEscape::Class(CharClass::digit()),
            'D' => {
                let mut c = CharClass::digit();
                c.negated = true;
                CharEscape::Class(c)
            }
            'w' => CharEscape::Class(CharClass::word()),
            'W' => {
                let mut c = CharClass::word();
                c.negated = true;
                CharEscape::Class(c)
            }
            's' => CharEscape::Class(CharClass::space()),
            'S' => {
                let mut c = CharClass::space();
                c.negated = true;
                CharEscape::Class(c)
            }
            'x' => {
                let hi = self
                    .bump()
                    .and_then(|c| c.to_digit(16))
                    .ok_or_else(|| self.err("expected two hex digits after \\x"))?;
                let lo = self
                    .bump()
                    .and_then(|c| c.to_digit(16))
                    .ok_or_else(|| self.err("expected two hex digits after \\x"))?;
                let value = hi * 16 + lo;
                CharEscape::Char(char::from_u32(value).unwrap_or('\u{fffd}'))
            }
            other => CharEscape::Char(other),
        };
        Ok(class)
    }

    fn parse_escape_class(&mut self) -> Result<CharClass, RegexError> {
        match self.parse_escape_char()? {
            CharEscape::Char(c) => Ok(CharClass::single(c)),
            CharEscape::Class(c) => Ok(c),
        }
    }
}

enum CharEscape {
    Char(char),
    Class(CharClass),
}

impl CharEscape {
    fn char(self) -> Option<char> {
        match self {
            CharEscape::Char(c) => Some(c),
            CharEscape::Class(_) => None,
        }
    }
}

struct NfaBuilder {
    states: Vec<NfaState>,
}

impl NfaBuilder {
    fn new() -> Self {
        Self { states: Vec::new() }
    }

    fn push(&mut self) -> Result<usize, RegexError> {
        if self.states.len() >= MAX_NFA_STATES {
            return Err(RegexError {
                message: "compiled pattern is too large".into(),
                offset: 0,
            });
        }
        self.states.push(NfaState::default());
        Ok(self.states.len() - 1)
    }

    fn compile(&mut self, re: &Re) -> Result<(usize, usize), RegexError> {
        match re {
            Re::Empty => {
                let a = self.push()?;
                let b = self.push()?;
                self.states[a].eps.push(b);
                Ok((a, b))
            }
            Re::One(class) => {
                let a = self.push()?;
                let b = self.push()?;
                self.states[a].edges.push((class.clone(), b));
                Ok((a, b))
            }
            Re::Seq(items) => {
                if items.is_empty() {
                    return self.compile(&Re::Empty);
                }
                let (start, mut end) = self.compile(&items[0])?;
                for item in &items[1..] {
                    let (s, e) = self.compile(item)?;
                    self.states[end].eps.push(s);
                    end = e;
                }
                Ok((start, end))
            }
            Re::Alt(branches) => {
                let start = self.push()?;
                let end = self.push()?;
                for branch in branches {
                    let (s, e) = self.compile(branch)?;
                    self.states[start].eps.push(s);
                    self.states[e].eps.push(end);
                }
                Ok((start, end))
            }
            Re::Star(inner) => {
                let start = self.push()?;
                let end = self.push()?;
                let (s, e) = self.compile(inner)?;
                self.states[start].eps.push(end);
                self.states[start].eps.push(s);
                self.states[e].eps.push(s);
                self.states[e].eps.push(end);
                Ok((start, end))
            }
            Re::Plus(inner) => {
                let start = self.push()?;
                let end = self.push()?;
                let (s, e) = self.compile(inner)?;
                self.states[start].eps.push(s);
                self.states[e].eps.push(s);
                self.states[e].eps.push(end);
                Ok((start, end))
            }
            Re::Opt(inner) => {
                let start = self.push()?;
                let end = self.push()?;
                let (s, e) = self.compile(inner)?;
                self.states[start].eps.push(end);
                self.states[start].eps.push(s);
                self.states[e].eps.push(end);
                Ok((start, end))
            }
        }
    }
}

impl Regex {
    /// Compiles a pattern.
    pub fn compile(source: &str) -> Result<Self, RegexError> {
        let parser = ReParser::new(source);
        let re = parser.parse()?;
        let mut builder = NfaBuilder::new();
        let (start, accept) = builder.compile(&re)?;
        builder.states[accept].accept = true;
        let nullable = Self::closure_contains_accept(&builder.states, start);
        Ok(Self {
            source: source.to_string(),
            start,
            states: builder.states,
            nullable,
        })
    }

    /// The original pattern text.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Whether the pattern can match an empty input.
    pub fn is_nullable(&self) -> bool {
        self.nullable
    }

    fn closure_contains_accept(states: &[NfaState], start: usize) -> bool {
        let mut seen = vec![false; states.len()];
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(state) = stack.pop() {
            if states[state].accept {
                return true;
            }
            for &next in &states[state].eps {
                if !seen[next] {
                    seen[next] = true;
                    stack.push(next);
                }
            }
        }
        false
    }

    fn closure(&self, seeds: &[usize], seen: &mut [bool], out: &mut Vec<usize>) {
        out.clear();
        for &seed in seeds {
            if !seen[seed] {
                seen[seed] = true;
                out.push(seed);
            }
        }
        let mut i = 0;
        while i < out.len() {
            let state = out[i];
            i += 1;
            for &next in &self.states[state].eps {
                if !seen[next] {
                    seen[next] = true;
                    out.push(next);
                }
            }
        }
        out.sort_unstable();
    }

    /// Returns the largest end offset (exclusive, in characters) for a match
    /// starting exactly at `start`, or `None`.
    pub fn match_end(&self, chars: &[char], start: usize) -> Option<usize> {
        if start > chars.len() {
            return None;
        }
        let n = self.states.len();
        let mut seen = vec![false; n];
        let mut current = Vec::with_capacity(n);
        let mut next_seeds = Vec::new();
        let mut next = Vec::with_capacity(n);
        self.closure(&[self.start], &mut seen, &mut current);
        let mut best = if current.iter().any(|&s| self.states[s].accept) {
            Some(start)
        } else {
            None
        };
        for (offset, &ch) in chars[start..].iter().enumerate() {
            next_seeds.clear();
            for &state in &current {
                for (class, target) in &self.states[state].edges {
                    if class.matches(ch) {
                        next_seeds.push(*target);
                    }
                }
            }
            if next_seeds.is_empty() {
                break;
            }
            seen.iter_mut().for_each(|v| *v = false);
            self.closure(&next_seeds, &mut seen, &mut next);
            current.clear();
            current.extend_from_slice(&next);
            if current.iter().any(|&s| self.states[s].accept) {
                best = Some(start + offset + 1);
            }
        }
        best
    }

    /// Whether the pattern matches the whole string.
    pub fn matches_full(&self, text: &str) -> bool {
        let chars: Vec<char> = text.chars().collect();
        self.match_end(&chars, 0) == Some(chars.len())
    }

    /// Whether any prefix matches.
    pub fn matches_prefix(&self, text: &str) -> bool {
        let chars: Vec<char> = text.chars().collect();
        self.match_end(&chars, 0).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(pattern: &str, text: &str) -> Option<usize> {
        Regex::compile(pattern).unwrap().match_end(&text.chars().collect::<Vec<_>>(), 0)
    }

    #[test]
    fn literals_and_prefixes() {
        assert_eq!(end("abc", "abcdef"), Some(3));
        assert_eq!(end("abc", "ab"), None);
        assert_eq!(end("", "abc"), Some(0));
        assert_eq!(end("", ""), Some(0));
    }

    #[test]
    fn classes_and_negation() {
        assert_eq!(end("[a-z]+", "hello9"), Some(5));
        assert_eq!(end("[^0-9]+", "abc123"), Some(3));
        assert_eq!(end("[0-9a-fA-F]+", "DeadBeef!"), Some(8));
        assert_eq!(end(r"\d+", "123x"), Some(3));
        assert_eq!(end(r"\w+", "a_b-1"), Some(3));
        assert_eq!(end(r"\s+", "  \tx"), Some(3));
        assert_eq!(end(r"\S+", "abc def"), Some(3));
        assert_eq!(end(r"\x41+", "AAA"), Some(3));
    }

    #[test]
    fn alternation_and_grouping() {
        assert_eq!(end("(ab|cd)+", "abcdabx"), Some(6));
        assert_eq!(end("a(b|c)d", "acd"), Some(3));
        assert_eq!(end("a(b|c)d", "ad"), None);
        assert_eq!(end("|x", "x"), Some(1));
        assert_eq!(end("a||b", "b"), Some(1));
    }

    #[test]
    fn quantifiers() {
        assert_eq!(end("a*", "aaa"), Some(3));
        assert_eq!(end("a+", "aaa"), Some(3));
        assert_eq!(end("a?", "a"), Some(1));
        assert_eq!(end("a{2,3}", "aaaa"), Some(3));
        assert_eq!(end("a{2,}", "aaaa"), Some(4));
        assert_eq!(end("a{2}", "aaa"), Some(2));
        assert_eq!(end("(ab){2}", "ababab"), Some(4));
    }

    #[test]
    fn dotted_matches_any_character() {
        assert_eq!(end(".", "\n"), Some(1));
        assert_eq!(end("a.c", "abc"), Some(3));
        assert_eq!(end(".*", "anything"), Some(8));
    }

    #[test]
    fn longest_prefix_wins() {
        assert_eq!(end("[0-9]+", "1234567890x"), Some(10));
        assert_eq!(end("a|ab", "ab"), Some(2));
    }

    #[test]
    fn invalid_patterns_report_errors() {
        for bad in ["(", "[a-", "a{3,2}", "*a", "a\\", "[z-a]", "a{999}"] {
            assert!(Regex::compile(bad).is_err(), "{bad} should fail");
        }
        assert!(Regex::compile(r"\xZZ").is_err());
        assert!(Regex::compile("[abc").is_err());
        assert!(Regex::compile("a)b").is_err());
        assert!(Regex::compile("[]").is_err());
    }

    #[test]
    fn nullability_is_reported() {
        assert!(Regex::compile("a*").unwrap().is_nullable());
        assert!(Regex::compile("(a|)").unwrap().is_nullable());
        assert!(!Regex::compile("a+").unwrap().is_nullable());
    }

    #[test]
    fn full_match_and_unicode() {
        let re = Regex::compile("[é-ü]+").unwrap();
        assert!(re.matches_full("éü"));
        assert!(!re.matches_full("éüx"));
        assert!(re.matches_prefix("éüx"));
        assert_eq!(re.source(), "[é-ü]+");
    }
}
