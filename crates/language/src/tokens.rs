use std::ops::Range;

use text::{InvalidOffset, TextSnapshot};

/// Theme-independent roles shared by syntax and semantic providers.
/// Source coordinates follow Tarkka's UTF-8 byte contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenRole {
    Keyword,
    String,
    Number,
    Comment,
    Type,
    AbstractClass,
    Interface,
    Enum,
    Function,
    FunctionCall,
    Method,
    StaticMethod,
    AbstractMethod,
    MethodCall,
    Variable,
    Parameter,
    Property,
    Constant,
    Annotation,
    TypeParameter,
    Operator,
    Plain,
    Tag,
    TagAttribute,
    TagValue,
    CapturedVariable,
}

/// A validated half-open UTF-8 byte range in a particular input snapshot.
/// The producer must retain that snapshot's stamp with its result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenSpan {
    bytes: Range<usize>,
    role: TokenRole,
}

impl TokenSpan {
    pub fn new(
        snapshot: &TextSnapshot,
        bytes: Range<usize>,
        role: TokenRole,
    ) -> Result<Self, InvalidOffset> {
        text::validate_range(snapshot.rope(), &bytes)?;
        Ok(Self { bytes, role })
    }

    pub fn bytes(&self) -> Range<usize> {
        self.bytes.clone()
    }

    pub fn role(&self) -> TokenRole {
        self.role
    }
}

/// `under` with `over` laid on top, in order. Where they overlap, `over` wins and a span of
/// `under` is cut around it. Both must be ordered without overlaps, in the same snapshot.
pub fn overlay(under: &[TokenSpan], over: &[TokenSpan]) -> Vec<TokenSpan> {
    let mut shown = Vec::with_capacity(under.len() + over.len());
    let mut over = over.iter().peekable();
    // Where the last span laid over ends.
    let mut covered = 0;
    for span in under {
        let mut start = span.bytes.start.max(covered);
        while let Some(top) = over.next_if(|top| top.bytes.start < span.bytes.end) {
            if start < top.bytes.start {
                shown.push(TokenSpan {
                    bytes: start..top.bytes.start,
                    role: span.role,
                });
            }
            shown.push(top.clone());
            covered = top.bytes.end;
            start = start.max(covered);
        }
        if start < span.bytes.end {
            shown.push(TokenSpan {
                bytes: start..span.bytes.end,
                role: span.role,
            });
        }
    }
    shown.extend(over.cloned());
    shown
}

#[cfg(test)]
mod tests;
