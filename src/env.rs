//! The names in sight, for the machine and for the check.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use crate::tree::{Function, Name};

/// The nearest name comes first. Nothing that's already been captured changes when one is added.
pub struct Env<V>(Option<Rc<Known<V>>>);

struct Known<V> {
    name: Name,
    slot: Slot<V>,
    up: Env<V>,
}

enum Slot<V> {
    Fixed(V),
    Changing(RefCell<V>),
    Functions(Rc<Vec<Rc<Function>>>),
    Nothing,
}

pub enum Found<V> {
    Value(V),
    /// A function, and the names it can see.
    Function(Rc<Function>, Env<V>),
}

/// What a function calls the thing that flows into it.
pub const FLOW: &str = "";

impl<V> Clone for Env<V> {
    fn clone(&self) -> Self {
        Env(self.0.clone())
    }
}

impl<V> Default for Env<V> {
    fn default() -> Self {
        Env(None)
    }
}

impl<V> Env<V> {
    fn address(&self) -> *const Known<V> {
        self.0.as_ref().map_or(std::ptr::null(), Rc::as_ptr)
    }
}

/// Two are the same if they're the very same one.
impl<V> PartialEq for Env<V> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl<V> Eq for Env<V> {}
impl<V> PartialOrd for Env<V> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<V> Ord for Env<V> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.address().cmp(&other.address())
    }
}

impl<V: Clone> Env<V> {
    fn with(&self, name: Name, slot: Slot<V>) -> Self {
        Env(Some(Rc::new(Known { name, slot, up: self.clone() })))
    }

    pub fn fixed(&self, name: &Name, value: V) -> Self {
        self.with(name.clone(), Slot::Fixed(value))
    }

    pub fn changing(&self, name: &Name, value: V) -> Self {
        self.with(name.clone(), Slot::Changing(RefCell::new(value)))
    }

    pub fn functions(&self, functions: &Rc<Vec<Rc<Function>>>) -> Self {
        self.with(FLOW.into(), Slot::Functions(functions.clone()))
    }

    pub fn flowing(&self, value: Option<V>) -> Self {
        self.with(FLOW.into(), value.map_or(Slot::Nothing, Slot::Fixed))
    }

    pub fn flow(&self) -> Option<V> {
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

    pub fn get(&self, name: &str) -> Option<Found<V>> {
        let mut at = self;
        while let Some(known) = &at.0 {
            match &known.slot {
                Slot::Fixed(value) if *known.name == *name => return Some(Found::Value(value.clone())),
                Slot::Changing(value) if *known.name == *name => return Some(Found::Value(value.borrow().clone())),
                Slot::Functions(functions) => {
                    let named = functions.iter().find(|function| function.name.as_deref() == Some(name));
                    if let Some(function) = named {
                        return Some(Found::Function(function.clone(), at.clone()));
                    }
                }
                _ => {}
            }
            at = &known.up;
        }
        None
    }

    /// The nearest name for a value like this, unless something nearer has it now.
    pub fn name_of(&self, wanted: impl Fn(&V) -> bool) -> Option<Name> {
        let mut at = self;
        while let Some(known) = &at.0 {
            if let Slot::Fixed(value) = &known.slot
                && wanted(value)
                && matches!(self.get(&known.name), Some(Found::Value(now)) if wanted(&now))
                && *known.name != *FLOW
                && *known.name != *"_"
            {
                return Some(known.name.clone());
            }
            at = &known.up;
        }
        None
    }

    /// Only a name that can change gets here: the reader has checked.
    pub fn set(&self, name: &str, value: V) {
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
