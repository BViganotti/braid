//! Independent regex reference used to cross-check the production NFA engine.
//!
//! The reference is a deliberately simple backtracking enumerator over a small
//! pattern AST. It is not used by the product; it is a second implementation
//! written in this repository, as required by the no-external-oracle rule.

use braid_grammar::regex::Regex;
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
enum Ref {
    Empty,
    Char(char),
    Class(Vec<(char, char)>, bool),
    Any,
    Seq(Vec<Ref>),
    Alt(Vec<Ref>),
    Star(Box<Ref>),
    Plus(Box<Ref>),
    Opt(Box<Ref>),
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn parse(source: &str) -> Result<Ref, String> {
        let mut parser = Parser {
            chars: source.chars().collect(),
            pos: 0,
        };
        let re = parser.alt()?;
        if parser.pos != parser.chars.len() {
            return Err("trailing".into());
        }
        Ok(re)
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

    fn alt(&mut self) -> Result<Ref, String> {
        let mut items = vec![self.seq()?];
        while self.peek() == Some('|') {
            self.bump();
            items.push(self.seq()?);
        }
        Ok(if items.len() == 1 {
            items.remove(0)
        } else {
            Ref::Alt(items)
        })
    }

    fn seq(&mut self) -> Result<Ref, String> {
        let mut items = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == '|' || ch == ')' {
                break;
            }
            let atom = self.atom()?;
            items.push(self.quant(atom)?);
        }
        Ok(match items.len() {
            0 => Ref::Empty,
            1 => items.remove(0),
            _ => Ref::Seq(items),
        })
    }

    fn atom(&mut self) -> Result<Ref, String> {
        match self.bump().ok_or("missing atom")? {
            '(' => {
                let inner = self.alt()?;
                if self.bump() != Some(')') {
                    return Err("unclosed group".into());
                }
                Ok(inner)
            }
            '[' => self.class(),
            '.' => Ok(Ref::Any),
            '\\' => self.escape_class(),
            '*' | '+' | '?' => Err("quantifier without atom".into()),
            ch => Ok(Ref::Char(ch)),
        }
    }

    fn quant(&mut self, atom: Ref) -> Result<Ref, String> {
        Ok(match self.peek() {
            Some('*') => {
                self.bump();
                Ref::Star(Box::new(atom))
            }
            Some('+') => {
                self.bump();
                Ref::Plus(Box::new(atom))
            }
            Some('?') => {
                self.bump();
                Ref::Opt(Box::new(atom))
            }
            Some('{') => {
                self.bump();
                let min = self.number()?;
                let max = if self.peek() == Some(',') {
                    self.bump();
                    if self.peek() == Some('}') {
                        None
                    } else {
                        Some(self.number()?)
                    }
                } else {
                    Some(min)
                };
                if self.bump() != Some('}') {
                    return Err("unclosed repeat".into());
                }
                if let Some(max) = max {
                    if max < min {
                        return Err("reversed repeat".into());
                    }
                }
                let mut parts = Vec::new();
                for _ in 0..min {
                    parts.push(atom.clone());
                }
                match max {
                    Some(max) => {
                        for _ in min..max {
                            parts.push(Ref::Opt(Box::new(atom.clone())));
                        }
                    }
                    None => parts.push(Ref::Star(Box::new(atom))),
                }
                match parts.len() {
                    0 => Ref::Empty,
                    1 => parts.remove(0),
                    _ => Ref::Seq(parts),
                }
            }
            _ => atom,
        })
    }

    fn number(&mut self) -> Result<usize, String> {
        let mut value = 0usize;
        let mut any = false;
        while let Some(ch) = self.peek() {
            let Some(digit) = ch.to_digit(10) else {
                break;
            };
            any = true;
            value = value * 10 + digit as usize;
            self.bump();
        }
        if any {
            Ok(value)
        } else {
            Err("missing number".into())
        }
    }

    fn class(&mut self) -> Result<Ref, String> {
        let mut negated = false;
        if self.peek() == Some('^') {
            negated = true;
            self.bump();
        }
        let mut ranges = Vec::new();
        let mut first = true;
        loop {
            let Some(ch) = self.peek() else {
                return Err("unclosed class".into());
            };
            if ch == ']' && !first {
                self.bump();
                break;
            }
            self.bump();
            let start = if ch == '\\' {
                match self.escape_class()? {
                    Ref::Char(c) => c,
                    Ref::Class(rs, false) => {
                        ranges.extend(rs);
                        first = false;
                        continue;
                    }
                    _ => return Err("bad class escape".into()),
                }
            } else {
                ch
            };
            if self.peek() == Some('-') && self.chars.get(self.pos + 1) != Some(&']') {
                self.bump();
                let end = self.bump().ok_or("unclosed range")?;
                if end < start {
                    return Err("reversed range".into());
                }
                ranges.push((start, end));
            } else {
                ranges.push((start, start));
            }
            first = false;
        }
        Ok(Ref::Class(ranges, negated))
    }

    fn escape_class(&mut self) -> Result<Ref, String> {
        let ch = self.bump().ok_or("trailing escape")?;
        Ok(match ch {
            'n' => Ref::Char('\n'),
            'r' => Ref::Char('\r'),
            't' => Ref::Char('\t'),
            'd' => Ref::Class(vec![('0', '9')], false),
            'D' => Ref::Class(vec![('0', '9')], true),
            'w' => Ref::Class(vec![('a', 'z'), ('A', 'Z'), ('0', '9'), ('_', '_')], false),
            'W' => Ref::Class(vec![('a', 'z'), ('A', 'Z'), ('0', '9'), ('_', '_')], true),
            's' => Ref::Class(vec![('\t', '\r'), (' ', ' ')], false),
            'S' => Ref::Class(vec![('\t', '\r'), (' ', ' ')], true),
            'x' => {
                let hi = self.bump().and_then(|c| c.to_digit(16)).ok_or("hex")?;
                let lo = self.bump().and_then(|c| c.to_digit(16)).ok_or("hex")?;
                Ref::Char(char::from_u32(hi * 16 + lo).ok_or("scalar")?)
            }
            other => Ref::Char(other),
        })
    }
}

fn ends(re: &Ref, chars: &[char], positions: BTreeSet<usize>) -> BTreeSet<usize> {
    match re {
        Ref::Empty => positions,
        Ref::Char(expected) => positions
            .into_iter()
            .filter(|p| chars.get(*p) == Some(expected))
            .map(|p| p + 1)
            .collect(),
        Ref::Any => positions
            .into_iter()
            .filter(|p| *p < chars.len())
            .map(|p| p + 1)
            .collect(),
        Ref::Class(ranges, negated) => positions
            .into_iter()
            .filter(|p| {
                chars.get(*p).is_some_and(|ch| {
                    let inside = ranges.iter().any(|(lo, hi)| lo <= ch && ch <= hi);
                    inside != *negated
                })
            })
            .map(|p| p + 1)
            .collect(),
        Ref::Alt(items) => {
            let mut out = BTreeSet::new();
            for item in items {
                out.extend(ends(item, chars, positions.clone()));
            }
            out
        }
        Ref::Seq(items) => {
            let mut current = positions;
            for item in items {
                current = ends(item, chars, current);
                if current.is_empty() {
                    break;
                }
            }
            current
        }
        Ref::Opt(inner) => {
            let mut out = positions.clone();
            out.extend(ends(inner, chars, positions));
            out
        }
        Ref::Star(inner) => {
            let mut out = positions.clone();
            let mut frontier = positions;
            while !frontier.is_empty() {
                let next = ends(inner, chars, frontier);
                let fresh: BTreeSet<usize> = next.difference(&out).copied().collect();
                out.extend(fresh.iter().copied());
                frontier = fresh;
            }
            out
        }
        Ref::Plus(inner) => {
            let first = ends(inner, chars, positions);
            let mut out = first.clone();
            let mut frontier = first;
            while !frontier.is_empty() {
                let next = ends(inner, chars, frontier);
                let fresh: BTreeSet<usize> = next.difference(&out).copied().collect();
                out.extend(fresh.iter().copied());
                frontier = fresh;
            }
            out
        }
    }
}

fn reference_longest(pattern: &str, text: &str) -> Option<usize> {
    let re = Parser::parse(pattern).unwrap_or_else(|e| panic!("reference parser failed for {pattern}: {e}"));
    let chars: Vec<char> = text.chars().collect();
    ends(&re, &chars, [0].into_iter().collect())
        .into_iter()
        .max()
}

fn all_strings(alphabet: &[char], max_len: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut frontier = vec![String::new()];
    for _ in 0..max_len {
        let mut next = Vec::new();
        for prefix in &frontier {
            for ch in alphabet {
                let mut s = prefix.clone();
                s.push(*ch);
                next.push(s);
            }
        }
        out.extend(next.iter().cloned());
        frontier = next;
    }
    out
}

#[test]
fn nfa_and_reference_agree_on_generated_languages() {
    let patterns = [
        "a",
        "ab",
        "a|b",
        "(a|b)*",
        "a+",
        "a?",
        "[a-c]+",
        "[^ab]+",
        r"\d+",
        r"\w+",
        r"\s+",
        "a.c",
        "(ab|a)+",
        "a{1,3}",
        "a{2,}",
        "(a|bc)*d?",
        "[a-c]{1,2}",
        r"\x61+",
        "(a?b?)+",
        "a*b*c*",
    ];
    let alphabet = ['a', 'b', 'c', '0', ' ', '\n'];
    let strings = all_strings(&alphabet, 4);
    for pattern in patterns {
        let compiled = Regex::compile(pattern).unwrap_or_else(|e| panic!("{pattern}: {e}"));
        for text in &strings {
            let expected = reference_longest(pattern, text);
            let actual = compiled.match_end(&text.chars().collect::<Vec<_>>(), 0);
            assert_eq!(actual, expected, "pattern {pattern:?} text {text:?}");
            assert_eq!(
                compiled.matches_full(text),
                expected == Some(text.chars().count()),
                "full match {pattern:?} {text:?}"
            );
        }
    }
}

#[test]
fn reference_and_engine_agree_on_unicode() {
    let patterns = ["[é-ü]+", ".", "é|😀", "[^😀]+"];
    let alphabet = ['é', 'ü', '😀', 'a'];
    for pattern in patterns {
        let compiled = Regex::compile(pattern).unwrap();
        for text in all_strings(&alphabet, 3) {
            assert_eq!(
                compiled.match_end(&text.chars().collect::<Vec<_>>(), 0),
                reference_longest(pattern, &text),
                "{pattern:?} {text:?}"
            );
        }
    }
}

#[test]
fn invalid_patterns_are_rejected_by_both() {
    for pattern in ["(", "[a-", "a{3,2}", "*a", "a\\", "[z-a]", "a)", "[]"] {
        assert!(Regex::compile(pattern).is_err(), "engine accepted {pattern}");
        assert!(Parser::parse(pattern).is_err(), "reference accepted {pattern}");
    }
    // The reference regards this as a valid (large) pattern; Braid rejects it
    // because of its documented repeat bound, not because the syntax is wrong.
    assert!(Regex::compile("a{999}").is_err());
    assert!(Parser::parse("a{999}").is_ok());
}
