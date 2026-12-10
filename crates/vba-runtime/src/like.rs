//! The `Like` operator: `?`, `*`, `#`, `[list]` and `[!list]` over UTF-16 code units.
use super::{Error, Result, coercion};
use vba_values::{ScalarKind, Value};

/// Bounds the backtracking work of one comparison.
const MAX_STEPS: usize = 16 * 1024 * 1024;

enum Token {
    Any,
    Run,
    Digit,
    Unit(u16),
    List {
        negated: bool,
        ranges: Vec<(u16, u16)>,
    },
}

fn invalid() -> Error {
    Error::Vba {
        number: 93,
        message: "Invalid pattern string".into(),
    }
}

fn tokens(pattern: &[u16]) -> Result<Vec<Token>> {
    let mut tokens = Vec::new();
    let mut units = pattern.iter().copied();
    let is = |unit: u16, c: char| u32::from(unit) == u32::from(c);
    while let Some(unit) = units.next() {
        if is(unit, '?') {
            tokens.push(Token::Any);
        } else if is(unit, '*') {
            tokens.push(Token::Run);
        } else if is(unit, '#') {
            tokens.push(Token::Digit);
        } else if is(unit, '[') {
            let mut list = Vec::new();
            loop {
                let next = units.next().ok_or_else(invalid)?;
                if is(next, ']') {
                    break;
                }
                list.push(next);
            }
            // `[]` matches nothing at all.
            if list.is_empty() {
                continue;
            }
            let negated = list.len() > 1 && list.first().is_some_and(|&c| is(c, '!'));
            let mut rest = list.get(usize::from(negated)..).unwrap_or_default();
            let mut ranges = Vec::new();
            while let Some((&low, tail)) = rest.split_first() {
                match tail {
                    [dash, high, after @ ..] if is(*dash, '-') => {
                        if *high < low {
                            return Err(invalid());
                        }
                        ranges.push((low, *high));
                        rest = after;
                    }
                    _ => {
                        ranges.push((low, low));
                        rest = tail;
                    }
                }
            }
            tokens.push(Token::List { negated, ranges });
        } else {
            tokens.push(Token::Unit(unit));
        }
    }
    Ok(tokens)
}

fn one(token: &Token, unit: u16) -> bool {
    match token {
        Token::Any => true,
        Token::Run => false,
        Token::Digit => (u16::from(b'0')..=u16::from(b'9')).contains(&unit),
        Token::Unit(expected) => unit == *expected,
        Token::List { negated, ranges } => {
            ranges
                .iter()
                .any(|&(low, high)| (low..=high).contains(&unit))
                != *negated
        }
    }
}

fn matches(text: &[u16], pattern: &[Token]) -> Result<bool> {
    let (mut at, mut next, mut steps) = (0, 0, 0usize);
    let mut retry: Option<(usize, usize)> = None;
    while at < text.len() {
        steps += 1;
        if steps > MAX_STEPS {
            return Err(Error::Vba {
                number: 14,
                message: "Like comparison too large".into(),
            });
        }
        match (pattern.get(next), text.get(at)) {
            (Some(Token::Run), _) => {
                next += 1;
                retry = Some((next, at));
            }
            (Some(token), Some(&unit)) if one(token, unit) => {
                at += 1;
                next += 1;
            }
            _ => match retry {
                Some((resume, from)) => {
                    next = resume;
                    at = from + 1;
                    retry = Some((resume, at));
                }
                None => return Ok(false),
            },
        }
    }
    Ok(pattern
        .get(next..)
        .is_none_or(|rest| rest.iter().all(|t| matches!(t, Token::Run))))
}

pub(crate) fn like(left: &Value, right: &Value) -> Result<Value> {
    if matches!(left, Value::Null) || matches!(right, Value::Null) {
        return Ok(Value::Null);
    }
    let text = coercion::convert(ScalarKind::String, left)?;
    let pattern = coercion::convert(ScalarKind::String, right)?;
    let (Value::String(text), Value::String(pattern)) = (text, pattern) else {
        return Err(Error::Vba {
            number: 13,
            message: "Like requires strings".into(),
        });
    };
    Ok(Value::Boolean(matches(
        text.units(),
        &tokens(pattern.units())?,
    )?))
}
