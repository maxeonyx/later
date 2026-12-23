//! **later**: anything can be stopped, and what's stopped tidies up.
//!
//! [`read`] settles what a program says, [`check`] proves that nothing is left out on any way
//! out of it, and [`Machine`] runs it.

use std::rc::Rc;

mod check;
mod env;
pub mod fault;
#[cfg(target_arch = "wasm32")]
mod page;
mod read;
pub mod run;
mod tree;
pub mod value;
pub mod words;
pub mod world;

pub use check::check;
pub use fault::{Fault, Span};
pub use run::{Event, Machine};
use tree::{Block, Does, Function, Name};

/// Where the prelude's text starts, so nothing in it is taken for part of the program.
const PRELUDE: usize = 1 << 30;

/// A program that reads as `later`. Nothing says yet that it's safe to start.
pub struct Program {
    prelude: Rc<Vec<Rc<Function>>>,
    body: Rc<Block>,
}

pub fn read(text: &str) -> Result<Program, Vec<Fault>> {
    let prelude = read::read(include_str!("prelude.later"), PRELUDE, &[])?;
    let Some(Does::Fns(prelude)) = prelude.statements.into_iter().next().map(|statement| statement.does) else {
        unreachable!("the prelude is one run of functions");
    };
    let names: Vec<Name> = prelude.iter().filter_map(|function| function.name.clone()).collect();
    let body = Rc::new(read::read(text, 0, &names)?);
    Ok(Program { prelude, body })
}
