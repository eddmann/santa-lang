//! Dancer, the Santa register VM, compiler and hosts.
use std::rc::Rc;

type Name = Rc<str>;
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PartialOrd, Ord)]
pub struct Pos {
    pub line: u32,
    pub column: u32,
    // Zero is the entry source. Error::file names the others.
    file: u32,
}
impl Pos {
    pub const START: Self = Self::start(0);
    const fn start(file: u32) -> Self {
        Self {
            line: 1,
            column: 1,
            file,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Error {
    pub code: &'static str,
    pub pos: Pos,
    pub stack: Vec<(Name, Pos)>,
    payload: Option<Value>,
    detail: Option<Box<str>>,
    // A library function that the program called describes the failure instead
    // of the code inside it, until the error has left a function of the program.
    settled: bool,
    files: Files,
}
/// The sources of a program, the entry first.
type Files = Rc<[File]>;
#[derive(Clone)]
struct File {
    /// Relative to the directory of the entry source, which has none.
    name: Option<Name>,
    source: Rc<[u8]>,
}
impl std::fmt::Debug for File {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        self.name.fmt(f)
    }
}
impl Error {
    fn new(code: &'static str, pos: Pos) -> Self {
        Self {
            code,
            pos,
            stack: Vec::new(),
            payload: None,
            detail: None,
            settled: false,
            files: Rc::default(),
        }
    }
    fn because(mut self, message: impl Into<Box<str>>) -> Self {
        self.detail = Some(message.into());
        self
    }
    /// Speak of the library function that was called with these arguments.
    fn blame(mut self, name: &str, given: message::Kinds) -> Self {
        if !self.settled {
            if let Some(text) = message::library(self.code, name, given) {
                self.detail = Some(text.into());
            }
        }
        self
    }
    fn settle(mut self) -> Self {
        self.settled = true;
        self
    }
    fn within(mut self, files: &Files) -> Self {
        self.files = files.clone();
        if let Some(file) = self.source(self.pos) {
            let detail = self.detail.as_deref();
            if let Some(text) = message::complete(self.code, detail, &file.source, self.pos) {
                self.detail = Some(text.into());
            }
        }
        self
    }
    fn source(&self, pos: Pos) -> Option<&File> {
        self.files.get(pos.file as usize)
    }
    /// The imported file that holds a position of this error, or None for
    /// the entry source.
    pub fn file(&self, pos: Pos) -> Option<&str> {
        self.source(pos)?.name.as_deref()
    }
    pub fn message(&self) -> &str {
        self.detail.as_deref().unwrap_or(match self.code {
            "Numeric" => "This number is out of range.",
            "ZeroDivision" => "Cannot divide by zero.",
            "Control" => "`break` has nothing to stop.",
            "Resource" => "The program needs too much memory or too many nested calls.",
            _ => "The program cannot continue.",
        })
    }
    fn heading(&self, entry: Option<&str>) -> String {
        let place = match self.file(self.pos).or(entry) {
            Some(file) => format!("in {file},"),
            None => "at".into(),
        };
        let Pos { line, column, .. } = self.pos;
        format!("{} error {place} line {line}, column {column}", self.code)
    }
    /// The diagnostic with its source line and frames. The entry is the name
    /// of the main source, if it has one.
    pub fn report(&self, entry: Option<&str>) -> String {
        const SHOWN: usize = 20;
        let excerpt = self.source(self.pos);
        let excerpt = excerpt.map_or(String::new(), |f| message::excerpt(&f.source, self.pos));
        let heading = self.heading(entry);
        let mut text = format!("{heading}\n\n{excerpt}{}\n", self.message());
        let depth = self.stack.len();
        for (i, (name, p)) in self.stack.iter().enumerate().skip(usize::from(depth < 2)) {
            if depth <= 2 * SHOWN || i < SHOWN || i >= depth - SHOWN {
                let file = self.file(*p).map_or(String::new(), |f| format!("{f}, "));
                text += &format!("  in {name}, {file}line {}, column {}\n", p.line, p.column);
            } else if i == SHOWN {
                text += &format!("  ... {} more frames\n", depth - 2 * SHOWN);
            }
        }
        text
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
        self.settle()
    }
}
/// One line, with the position before the message.
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}: {}", self.heading(None), self.message())
    }
}
impl std::error::Error for Error {}

mod bytecode;
#[cfg(not(target_arch = "wasm32"))]
pub mod cli;
mod imports;
mod items;
mod lexer;
pub mod memory;
mod message;
mod parser;
mod pattern;
#[cfg(not(target_arch = "wasm32"))]
mod reader;
mod regex;
mod runner;
pub mod stack;
mod syntax;
mod table;
mod text;
mod value;
mod vm;
pub use runner::{Assertion, Config, Core, Event, Program, STANDARD};
pub use value::Value;
pub use vm::Host;
#[cfg(target_arch = "wasm32")]
mod web;
