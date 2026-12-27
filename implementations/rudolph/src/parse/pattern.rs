//! Both modes share one walker. A single name set is threaded through all
//! the parameters of a function, including nested list and dictionary binds.
use super::{Class, Literal, ParseError, Parser, Pat, Pattern, Result, Token};
use std::collections::HashSet;

type Names = HashSet<String>;

fn bind_name(name: Token<'_>, names: &mut Names) -> Result<String> {
    if !names.insert(name.raw.to_owned()) {
        return Err(ParseError::syntax(
            name.start,
            "duplicate binding in pattern",
        ));
    }
    Ok(name.raw.to_owned())
}

impl Parser<'_> {
    pub(super) fn binding(&mut self) -> Result<Pattern> {
        self.pattern(false, &mut Names::new())
    }

    pub(super) fn arm_pattern(&mut self) -> Result<Pattern> {
        self.pattern(true, &mut Names::new())
    }

    pub(super) fn parameters(&mut self) -> Result<Vec<Pattern>> {
        self.positions("|", false, &mut Names::new())
    }

    fn positions(
        &mut self,
        close: &str,
        matching: bool,
        names: &mut Names,
    ) -> Result<Vec<Pattern>> {
        let mut positions = Vec::new();
        let mut has_rest = false;
        while !self.eat(close) {
            if has_rest && close == "|" {
                return Err(self.error("rest parameter must come last"));
            }
            positions.push(if self.cur().raw == ".." {
                if has_rest {
                    return Err(self.error("duplicate rest in list pattern"));
                }
                has_rest = true;
                self.rest(names)?
            } else {
                self.pattern(matching, names)?
            });
            if !self.eat(",") {
                self.require(close)?;
                break;
            }
        }
        Ok(positions)
    }

    fn rest(&mut self, names: &mut Names) -> Result<Pattern> {
        let start = self.bump().start;
        let target = if self.eat("_") {
            None
        } else {
            Some(bind_name(self.name()?, names)?)
        };
        Ok(Pattern {
            start,
            end: self.end(),
            kind: Pat::Rest(target),
        })
    }

    fn fields(&mut self, matching: bool, names: &mut Names) -> Result<Pat> {
        let mut fields = Vec::new();
        let mut rest = None;
        let mut keys = HashSet::new();
        while !self.eat("}") {
            if rest.is_some() {
                return Err(self.error("dictionary rest must come last"));
            }
            if self.cur().raw == ".." {
                rest = Some(Box::new(self.rest(names)?));
            } else {
                let token = self.cur();
                let key = match token.class {
                    Class::Str => self.bump().string(),
                    Class::Name => self.bump().raw.to_owned(),
                    _ => return Err(self.error("expected a name or quoted key")),
                };
                if !keys.insert(key.clone()) {
                    return Err(ParseError::syntax(
                        token.start,
                        "duplicate dictionary key in pattern",
                    ));
                }
                let value = if token.class == Class::Name && self.cur().raw != ":" {
                    Pattern {
                        start: token.start,
                        end: token.end,
                        kind: Pat::Name(bind_name(token, names)?),
                    }
                } else {
                    self.require(":")?;
                    self.pattern(matching, names)?
                };
                fields.push((key, value));
            }
            if !self.eat(",") {
                self.require("}")?;
                break;
            }
        }
        Ok(Pat::Dict(fields, rest))
    }

    fn pattern(&mut self, matching: bool, names: &mut Names) -> Result<Pattern> {
        self.nested(|p| p.pattern_inner(matching, names))
    }

    fn pattern_inner(&mut self, matching: bool, names: &mut Names) -> Result<Pattern> {
        let first = self.cur();
        let kind = match first.raw {
            "_" => {
                self.bump();
                Pat::Wild
            }
            "[" => {
                self.bump();
                Pat::List(self.positions("]", matching, names)?)
            }
            "#{" => {
                self.bump();
                self.fields(matching, names)?
            }
            _ if first.class == Class::Name => {
                self.bump();
                if self.eat("(") {
                    if !matches!(
                        first.raw,
                        "Nil"
                            | "Boolean"
                            | "Integer"
                            | "Decimal"
                            | "String"
                            | "List"
                            | "Set"
                            | "Dictionary"
                            | "BoundedRange"
                            | "UnboundedRange"
                            | "LazySequence"
                            | "Function"
                    ) {
                        return Err(ParseError::syntax(first.start, "unknown tag in pattern"));
                    }
                    let child = self.pattern(matching, names)?;
                    self.require(")")?;
                    Pat::Tag(first.raw.to_owned(), Box::new(child))
                } else {
                    Pat::Name(bind_name(first, names)?)
                }
            }
            _ if matching => {
                let negative = self.eat("-");
                let literal = self.literal(negative)?;
                match literal {
                    Literal::Int(lower) if matches!(self.cur().raw, ".." | "..=") => {
                        let inclusive = self.bump().raw == "..=";
                        let upper =
                            if inclusive || self.cur().raw == "-" || self.cur().class == Class::Int
                            {
                                let negative = self.eat("-");
                                if self.cur().class != Class::Int {
                                    return Err(self.error("expected integer range endpoint"));
                                }
                                let Literal::Int(value) = self.literal(negative)? else {
                                    unreachable!()
                                };
                                Some(value)
                            } else {
                                None
                            };
                        Pat::Range(lower, upper, inclusive)
                    }
                    other => Pat::Lit(other),
                }
            }
            _ => return Err(self.error("expected a binding pattern")),
        };
        Ok(Pattern {
            start: first.start,
            end: self.end(),
            kind,
        })
    }
}
