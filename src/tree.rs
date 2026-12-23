//! A program, once it's been read.

use std::collections::BTreeSet;
use std::rc::Rc;

use crate::fault::Span;

pub type Name = Rc<str>;

#[derive(Debug)]
pub struct Block {
    pub span: Span,
    pub statements: Vec<Statement>,
}

impl Block {
    /// Its `}`, where a nursery waits for its children.
    pub fn brace(&self) -> Span {
        Span { start: self.span.end - 1, end: self.span.end }
    }
}

#[derive(Debug)]
pub struct Statement {
    pub span: Span,
    pub does: Does,
}

#[derive(Debug)]
pub enum Does {
    Let {
        name: Name,
        mutable: bool,
        value: Rc<Expr>,
    },
    Set {
        name: Name,
        value: Rc<Expr>,
    },
    /// Neighbours, which can all see each other.
    Fns(Rc<Vec<Rc<Function>>>),
    Defer(Rc<Block>),
    With(Rc<With>),
    Expr(Rc<Expr>),
}

/// `with error(e) { .. }` or `with cancel() { .. }`, over the rest of its block.
#[derive(Debug)]
pub struct With {
    pub catches: Catches,
    pub body: Rc<Block>,
}

#[derive(Debug)]
pub enum Catches {
    Error(Name),
    Cancel,
}

#[derive(Debug)]
pub struct Function {
    pub name: Option<Name>,
    pub params: Vec<Name>,
    pub body: Rc<Block>,
    pub span: Span,
    /// It calls itself, perhaps by way of its neighbours.
    pub goes_round: bool,
    /// The names from outside that it uses.
    pub captures: BTreeSet<Name>,
}

#[derive(Debug)]
pub struct Expr {
    pub span: Span,
    pub kind: Kind,
}

#[derive(Debug)]
pub enum Kind {
    Nil,
    Bool(bool),
    Int(i64),
    Text(Name),
    Name(Name),
    /// What flows into the function from its left.
    Flow,
    /// Something in the world, like `tap`.
    Thing(Name),
    /// A word that isn't the program's own, like `open` or `print`.
    Word(Name),
    Function(Rc<Function>),
    /// `( .. )`
    Group(Rc<Block>),
    If {
        cond: Rc<Expr>,
        then: Rc<Block>,
        otherwise: Option<Rc<Block>>,
    },
    Loop(Rc<Block>),
    Nursery(Rc<Block>),
    /// It's `sure` when its nursery can't have shut.
    Spawn {
        body: Rc<Block>,
        sure: bool,
    },
    Continue,
    /// Work out every part, left to right, and then act on them.
    Act(Act, Vec<Rc<Expr>>),
}

#[derive(Debug)]
pub enum Act {
    /// The first part is what's called. The next one flows in, if `flows`.
    Call {
        flows: bool,
    },
    Operate(Operator),
    Not,
    Negate,
    Index,
    /// Which of the parts are `...spread`.
    List(Vec<bool>),
    Join,
    Await,
    Try,
    As(Name),
    Break,
    Return,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Equal,
    Unequal,
    Less,
    More,
    AtMost,
    AtLeast,
}
