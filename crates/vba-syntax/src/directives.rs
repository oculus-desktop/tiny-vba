//! Conditional compilation: `#Const`, `#If`, `#ElseIf`, `#Else`, `#End If`.
//!
//! Directives and the lines they exclude become comments, so line numbers and the token
//! stream are kept. The predefined constants are those of 64-bit Excel for Windows, the
//! target most workbooks are written for.
use std::collections::BTreeMap;

const MAX_DEPTH: usize = 32;
const MAX_CONSTANTS: usize = 256;

struct Block {
    /// Whether the surrounding code is compiled at all.
    outer: bool,
    /// Whether the current branch is compiled.
    active: bool,
    /// Whether any branch of this block has been compiled.
    taken: bool,
}

pub(crate) struct Directives {
    constants: BTreeMap<String, i64>,
    blocks: Vec<Block>,
}

impl Directives {
    pub(crate) fn new() -> Self {
        let constants = [
            ("win32", -1),
            ("win64", -1),
            ("vba6", -1),
            ("vba7", -1),
            ("mac", 0),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
        Self {
            constants,
            blocks: Vec::new(),
        }
    }
    pub(crate) fn compiling(&self) -> bool {
        self.blocks.last().is_none_or(|block| block.active)
    }
    pub(crate) fn unterminated(&self) -> bool {
        !self.blocks.is_empty()
    }
    /// Apply `line`; `None` if it is not a directive.
    pub(crate) fn line(&mut self, line: &str) -> Option<Result<(), &'static str>> {
        let body = line.trim_start().strip_prefix('#')?;
        let body = body
            .split('\'')
            .next()
            .unwrap_or(body)
            .trim()
            .to_ascii_lowercase();
        let (word, rest) = body
            .split_once(char::is_whitespace)
            .unwrap_or((body.as_str(), ""));
        let rest = rest.trim();
        Some(match word {
            "if" => self.open(rest),
            "elseif" => self.branch(Some(rest)),
            "else" if rest.is_empty() => self.branch(None),
            "end" if rest == "if" => self.blocks.pop().map(|_| ()).ok_or("#End If without #If"),
            "const" => self.define(rest),
            _ => return None,
        })
    }
    fn condition(&self, text: &str) -> Result<bool, &'static str> {
        let text = text
            .strip_suffix("then")
            .ok_or("conditional compilation needs Then")?;
        Ok(self.value(text)? != 0)
    }
    fn open(&mut self, text: &str) -> Result<(), &'static str> {
        if self.blocks.len() >= MAX_DEPTH {
            return Err("conditional compilation nested too deeply");
        }
        let outer = self.compiling();
        let condition = self.condition(text);
        let active = outer && condition.unwrap_or(false);
        self.blocks.push(Block {
            outer,
            active,
            taken: active,
        });
        condition.map(|_| ())
    }
    fn branch(&mut self, text: Option<&str>) -> Result<(), &'static str> {
        let condition = match text {
            Some(text) => self.condition(text),
            None => Ok(true),
        };
        let block = self.blocks.last_mut().ok_or("#Else without #If")?;
        block.active = block.outer && !block.taken && condition.unwrap_or(false);
        block.taken |= block.active;
        condition.map(|_| ())
    }
    fn define(&mut self, text: &str) -> Result<(), &'static str> {
        if !self.compiling() {
            return Ok(());
        }
        let (name, value) = text.split_once('=').ok_or("#Const needs a value")?;
        if self.constants.len() >= MAX_CONSTANTS {
            return Err("too many conditional compilation constants");
        }
        let value = self.value(value)?;
        self.constants.insert(name.trim().to_owned(), value);
        Ok(())
    }
    /// Integers, names, `True`/`False`, `Not`, `And`, `Or`, `=`, `<>` and parentheses.
    fn value(&self, text: &str) -> Result<i64, &'static str> {
        let spaced = text
            .replace('(', " ( ")
            .replace(')', " ) ")
            .replace("<>", " # ")
            .replace('=', " = ");
        let words: Vec<&str> = spaced.split_whitespace().collect();
        if words.len() > 128 {
            return Err("conditional expression too long");
        }
        let mut at = 0;
        let value = self.either(&words, &mut at)?;
        if at == words.len() {
            Ok(value)
        } else {
            Err("unsupported conditional expression")
        }
    }
    fn either(&self, words: &[&str], at: &mut usize) -> Result<i64, &'static str> {
        let mut value = self.both(words, at)?;
        while words.get(*at) == Some(&"or") {
            *at += 1;
            value |= self.both(words, at)?;
        }
        Ok(value)
    }
    fn both(&self, words: &[&str], at: &mut usize) -> Result<i64, &'static str> {
        let mut value = self.negation(words, at)?;
        while words.get(*at) == Some(&"and") {
            *at += 1;
            value &= self.negation(words, at)?;
        }
        Ok(value)
    }
    fn negation(&self, words: &[&str], at: &mut usize) -> Result<i64, &'static str> {
        let mut invert = false;
        while words.get(*at) == Some(&"not") {
            *at += 1;
            invert = !invert;
        }
        let mut value = self.atom(words, at)?;
        if let Some(op @ (&"=" | &"#")) = words.get(*at) {
            *at += 1;
            let other = self.atom(words, at)?;
            value = if (value == other) == (*op == "=") {
                -1
            } else {
                0
            };
        }
        Ok(if invert { !value } else { value })
    }
    fn atom(&self, words: &[&str], at: &mut usize) -> Result<i64, &'static str> {
        let word = *words.get(*at).ok_or("incomplete conditional expression")?;
        *at += 1;
        match word {
            "(" => {
                // Bounded by the word limit above.
                let value = self.either(words, at)?;
                if words.get(*at) != Some(&")") {
                    return Err("unbalanced conditional expression");
                }
                *at += 1;
                Ok(value)
            }
            "true" => Ok(-1),
            "false" => Ok(0),
            _ if word.bytes().all(|b| b.is_ascii_digit()) => {
                word.parse().map_err(|_| "conditional number too large")
            }
            _ if word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') => {
                // An undefined constant is Empty, which tests False.
                Ok(self.constants.get(word).copied().unwrap_or(0))
            }
            _ => Err("unsupported conditional expression"),
        }
    }
}
