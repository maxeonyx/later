//! What a running program holds.

use std::cell::RefCell;
use std::fmt::{self, Display};
use std::rc::Rc;

use crate::fault::Span;
use crate::tree::{Function, Name};
use crate::words::Word;

#[derive(Clone)]
pub enum Value {
    Nil,
    Bool(bool),
    Int(i64),
    Text(Name),
    List(Rc<Vec<Value>>),
    Function(Rc<Closure>),
    Word(Name),
    Thing(Thing),
    Wait(Rc<Wait>),
    Task(Rc<Handle>),
    /// What `with error(e)` calls `e`.
    Failure(Rc<Failure>),
    /// Something that went wrong, which is thrown as soon as anything touches it.
    Err(Rc<Failure>),
}

/// Something in the world. The ones that are always there are number 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thing {
    pub kind: &'static str,
    pub id: u32,
}

/// Something that takes a moment, which starts when it's awaited.
pub enum Wait {
    World { word: &'static Word, to: Option<Thing>, args: Vec<Value>, span: Span },
    All(Rc<Vec<Value>>),
    Race(Rc<Vec<Value>>),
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
    pub env: Env,
}

/// The names in sight, the nearest first. Nothing that's already been captured changes when one is added.
#[derive(Clone, Default)]
pub struct Env(Option<Rc<Known>>);

struct Known {
    name: Name,
    slot: Slot,
    up: Env,
}

enum Slot {
    Fixed(Value),
    Changing(RefCell<Value>),
    Functions(Rc<Vec<Rc<Function>>>),
    Nothing,
}

/// What a function calls the thing that flows into it.
const FLOW: &str = "";

impl Env {
    fn with(&self, name: Name, slot: Slot) -> Env {
        Env(Some(Rc::new(Known { name, slot, up: self.clone() })))
    }

    pub fn fixed(&self, name: &Name, value: Value) -> Env {
        self.with(name.clone(), Slot::Fixed(value))
    }

    pub fn changing(&self, name: &Name, value: Value) -> Env {
        self.with(name.clone(), Slot::Changing(RefCell::new(value)))
    }

    pub fn functions(&self, functions: &Rc<Vec<Rc<Function>>>) -> Env {
        self.with(FLOW.into(), Slot::Functions(functions.clone()))
    }

    pub fn flowing(&self, value: Option<Value>) -> Env {
        self.with(FLOW.into(), value.map_or(Slot::Nothing, Slot::Fixed))
    }

    pub fn flow(&self) -> Option<Value> {
        let mut at = self;
        while let Some(known) = &at.0 {
            match &known.slot {
                Slot::Fixed(value) if &*known.name == FLOW => return Some(value.clone()),
                Slot::Nothing => return None,
                _ => at = &known.up,
            }
        }
        None
    }

    pub fn get(&self, name: &str) -> Option<Value> {
        let mut at = self;
        while let Some(known) = &at.0 {
            match &known.slot {
                Slot::Fixed(value) if *known.name == *name => return Some(value.clone()),
                Slot::Changing(value) if *known.name == *name => return Some(value.borrow().clone()),
                Slot::Functions(functions) => {
                    let named = functions.iter().find(|function| function.name.as_deref() == Some(name));
                    if let Some(function) = named {
                        return Some(Value::Function(Rc::new(Closure { function: function.clone(), env: at.clone() })));
                    }
                }
                _ => {}
            }
            at = &known.up;
        }
        None
    }

    /// Only a name that can change gets here: the reader has checked.
    pub fn set(&self, name: &str, value: Value) {
        let mut at = self;
        while let Some(known) = &at.0 {
            if let Slot::Changing(slot) = &known.slot
                && *known.name == *name
            {
                slot.replace(value);
                return;
            }
            at = &known.up;
        }
    }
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
            Value::Failure(_) | Value::Err(_) => "something that went wrong".into(),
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
                one.len() == other.len() && one.iter().zip(other.iter()).all(|(one, other)| one.same(other))
            }
            _ => false,
        }
    }
}

impl Display for Value {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Nil => write!(out, "nil"),
            Value::Bool(value) => write!(out, "{value}"),
            Value::Int(value) => write!(out, "{value}"),
            Value::Text(value) => write!(out, "{value}"),
            Value::List(items) => {
                write!(out, "[")?;
                for (at, item) in items.iter().enumerate() {
                    let gap = if at == 0 { "" } else { ", " };
                    match item {
                        Value::Text(text) => write!(out, "{gap}{text:?}")?,
                        item => write!(out, "{gap}{item}")?,
                    }
                }
                write!(out, "]")
            }
            Value::Failure(failure) | Value::Err(failure) => write!(out, "{}", failure.message),
            Value::Thing(thing) => write!(out, "{}", thing.kind),
            other => write!(out, "<{}>", other.sort()),
        }
    }
}
