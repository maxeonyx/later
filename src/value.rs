//! What a running program holds.

use std::cell::RefCell;
use std::fmt::{self, Display, Write};
use std::rc::Rc;

use crate::env::Env;
use crate::fault::Span;
use crate::tree::{Function, Name};
use crate::words::Word;

#[derive(Clone)]
pub enum Value {
    Nil,
    Bool(bool),
    Int(i64),
    Text(Name),
    List(Rc<List>),
    Function(Rc<Closure>),
    Word(Name),
    Thing(Thing),
    Wait(Rc<Wait>),
    Task(Rc<Handle>),
    /// What `with error(e)` calls `e`.
    Failure(Rc<Failure>),
    /// Something that went wrong, which is thrown as soon as anything touches it.
    Err(Rc<Failure>),
    /// A child was stopped, so this is what there is instead of what it would have given. It can be left alone, and
    /// it goes wrong if anything uses it.
    Missing(Rc<Failure>),
}

/// Something in the world. The ones that are always there are number 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thing {
    pub kind: &'static str,
    pub id: u32,
}

/// Something that takes a moment, which starts when it's awaited.
#[derive(Clone)]
pub enum Wait {
    World {
        word: &'static Word,
        to: Option<Thing>,
        args: Vec<Value>,
        /// How long to give it, in thousandths, if that's been said.
        within: Option<i64>,
        span: Span,
    },
    All(Rc<List>),
    Race(Rc<List>),
}

pub struct Handle {
    pub id: usize,
    pub end: RefCell<Option<End>>,
}

#[derive(Clone)]
pub enum End {
    Done(Value),
    Stopped,
    Failed(Rc<Failure>),
}

pub struct Failure {
    pub message: String,
    pub span: Span,
    /// What else went wrong on the way out.
    pub also: Vec<Rc<Failure>>,
}

impl Failure {
    /// The first one wins, and remembers the rest.
    pub fn and(self: &Rc<Failure>, other: &Rc<Failure>) -> Rc<Failure> {
        if Rc::ptr_eq(self, other) {
            return self.clone();
        }
        let mut also = self.also.clone();
        also.push(other.clone());
        Rc::new(Failure { message: self.message.clone(), span: self.span, also })
    }

    pub fn show(&self, text: &str) -> String {
        let mut lines = vec![format!("line {}: {}", self.span.line(text), self.message)];
        lines.extend(self.also.iter().map(|other| format!("and {}", other.show(text))));
        lines.join("\n")
    }
}

pub struct Closure {
    pub function: Rc<Function>,
    pub env: Env<Value>,
}

impl Value {
    /// What to call this in a message.
    pub fn sort(&self) -> String {
        match self {
            Value::Nil => "nil".into(),
            Value::Bool(value) => value.to_string(),
            Value::Int(_) => "a number".into(),
            Value::Text(_) => "some text".into(),
            Value::List(_) => "a list".into(),
            Value::Function(_) | Value::Word(_) => "a function".into(),
            Value::Thing(thing) => format!("the {}", thing.kind),
            Value::Wait(_) => "something that needs an `await`".into(),
            Value::Task(_) => "a child".into(),
            Value::Failure(_) | Value::Err(_) | Value::Missing(_) => "something that went wrong".into(),
        }
    }

    pub fn same(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Nil, Value::Nil) => true,
            (Value::Bool(one), Value::Bool(other)) => one == other,
            (Value::Int(one), Value::Int(other)) => one == other,
            (Value::Text(one), Value::Text(other)) => one == other,
            (Value::Thing(one), Value::Thing(other)) => one == other,
            (Value::List(one), Value::List(other)) => {
                one.items.len() == other.items.len()
                    && one.items.iter().zip(&other.items).all(|(one, other)| one.same(other))
            }
            _ => false,
        }
    }
}

/// Text with more letters than this is too big, and so is a list with more in it.
const MOST: usize = 1_000_000;
/// And so is a list that has lists in it, this many deep. It has to be gone through, and a browser's stack is small.
const DEEPEST: usize = 1_000;
const TOO_BIG: &str = "This got too big for me.";

#[derive(Clone, Default)]
pub struct List {
    pub items: Vec<Value>,
    /// How many lists there are, one in another, under this.
    deep: usize,
}

impl List {
    pub fn new(items: Vec<Value>) -> Result<List, String> {
        let deep = items.iter().map(under).max().unwrap_or(0);
        List { items, deep }.fits()
    }

    pub fn append(mut self, item: Value) -> Result<List, String> {
        self.deep = self.deep.max(under(&item));
        self.items.push(item);
        self.fits()
    }

    fn fits(self) -> Result<List, String> {
        if self.items.len() > MOST || self.deep > DEEPEST { Err(TOO_BIG.into()) } else { Ok(self) }
    }
}

fn under(item: &Value) -> usize {
    if let Value::List(list) = item { list.deep + 1 } else { 0 }
}

/// These, one after another, as text.
pub fn written<'a>(values: impl IntoIterator<Item = &'a Value>) -> Result<String, String> {
    let mut text = Short(String::new());
    let fits = values.into_iter().all(|value| write!(text, "{value}").is_ok());
    if fits { Ok(text.0) } else { Err(TOO_BIG.into()) }
}

/// Writing in this goes wrong when it's too big.
struct Short(String);

impl Write for Short {
    fn write_str(&mut self, more: &str) -> fmt::Result {
        if self.0.len() + more.len() > MOST {
            return Err(fmt::Error);
        }
        self.0.push_str(more);
        Ok(())
    }
}

impl Display for Value {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Nil => write!(out, "nil"),
            Value::Bool(value) => write!(out, "{value}"),
            Value::Int(value) => write!(out, "{value}"),
            Value::Text(value) => write!(out, "{value}"),
            Value::List(list) => {
                write!(out, "[")?;
                for (at, item) in list.items.iter().enumerate() {
                    let gap = if at == 0 { "" } else { ", " };
                    match item {
                        Value::Text(text) => write!(out, "{gap}{text:?}")?,
                        item => write!(out, "{gap}{item}")?,
                    }
                }
                write!(out, "]")
            }
            Value::Failure(failure) | Value::Err(failure) | Value::Missing(failure) => {
                write!(out, "{}", failure.message)
            }
            Value::Thing(thing) => write!(out, "{}", thing.kind),
            other => write!(out, "<{}>", other.sort()),
        }
    }
}
