//! Dancer, the Santa register VM, compiler and hosts.
use std::rc::Rc;

type Name = Rc<str>;
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PartialOrd, Ord)]
pub struct Pos {
    pub line: usize,
    pub column: usize,
}
impl Pos {
    pub const START: Self = Self { line: 1, column: 1 };
}

#[derive(Debug, Clone)]
pub struct Error {
    pub code: &'static str,
    pub pos: Pos,
    pub stack: Vec<(Name, Pos)>,
    payload: Option<Value>,
    detail: Option<Box<str>>,
}
impl Error {
    fn new(code: &'static str, pos: Pos) -> Self {
        Self {
            code,
            pos,
            stack: Vec::new(),
            payload: None,
            detail: None,
        }
    }
    fn because(mut self, message: impl Into<Box<str>>) -> Self {
        self.detail = Some(message.into());
        self
    }
    fn frame(mut self, name: Name, call: Pos) -> Self {
        self.stack.push((
            name,
            if self.stack.is_empty() {
                self.pos
            } else {
                call
            },
        ));
        self
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let detail = self.detail.as_deref().unwrap_or(match self.code {
            "Import" => "cannot resolve module",
            "Name" => "unknown or uninitialized binding",
            "Immutable" => "cannot assign to an immutable binding",
            "Section" => "invalid section declaration or placement",
            "Syntax" => "unexpected token or invalid source text",
            "Type" => "incompatible operand or argument type",
            "Domain" => "argument outside the permitted domain",
            "Arity" => "too many argument positions",
            "Pattern" => "value does not satisfy the required pattern",
            "Hash" => "value cannot be used as a key or set member",
            "ZeroDivision" => "division or remainder by zero",
            "Numeric" => "decimal outside the finite binary64 range",
            "Empty" => "operation requires a nonempty collection",
            "Control" => "return or break has no enclosing handler",
            "Regex" => "invalid or unsupported regular expression",
            "Resource" => "implementation limit exceeded",
            _ => "execution failed",
        });
        write!(
            f,
            "{} at line {}, column {} — {}",
            self.code, self.pos.line, self.pos.column, detail
        )
    }
}
impl std::error::Error for Error {}

mod bytecode;
#[cfg(not(target_arch = "wasm32"))]
pub mod cli;
mod imports;
mod items;
mod lexer;
mod parser;
mod pattern;
#[cfg(not(target_arch = "wasm32"))]
mod reader;
mod regex;
mod runner;
mod syntax;
mod text;
mod value;
mod vm;
pub use runner::{Assertion, Config, Core, Event, Program, STANDARD};
pub use value::Value;
pub use vm::Host;
#[cfg(target_arch = "wasm32")]
mod web;
