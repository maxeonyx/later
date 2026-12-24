//! A world to run programs in, for the terminal and the tests. It has the only clock.
//!
//! It knows nothing of the machine but the words it hears, and keeps its own list of what's
//! out. So if the machine forgets something, it's still on that list at the end.

use std::collections::{BTreeMap, BTreeSet};

use crate::Program;
use crate::run::{Event, Machine};
use crate::value::{End, Thing};
use crate::words::{self, Leaves, Word};

/// In millionths of a second. A turn of a loop takes one.
pub type Time = u64;
const MS: Time = 1000;

/// How long a word takes, in thousandths. `None` never happens.
fn takes(word: &Word, args: &[String], heard: &[(Time, String)]) -> Option<Time> {
    let ms = match (word.on, word.name) {
        ("", "sleep") => return args[0].parse::<Time>().ok()?.checked_mul(MS),
        ("kettle", "fill") => 3000,
        ("soup", "warm") => 4000,
        ("milk", "find") => 2000,
        ("tap" | "fridge" | "ring", _) => 400,
        // Three people call, and then it's quiet.
        ("socket", "accept") if heard.iter().filter(|(_, said)| said == "socket accept").count() > 3 => return None,
        ("socket", "accept") => 300,
        ("connection", "handle-request") => 1000,
        _ => 100,
    };
    Some(ms * MS)
}

#[derive(Default)]
pub struct World {
    pub now: Time,
    /// Everything that's out right now, and how it got there.
    pub out: BTreeMap<(&'static str, u32), &'static str>,
    /// Every word, and when it was said.
    pub heard: Vec<(Time, String)>,
    /// What each `print` said, in among the words.
    pub printed: BTreeSet<usize>,
    due: BTreeSet<(Time, u32)>,
    asked: BTreeMap<u32, (&'static Word, Option<Thing>)>,
    /// Which words go wrong, counting from 0.
    breaks: BTreeSet<usize>,
    /// Things that wouldn't be put away.
    pub broken: BTreeSet<(&'static str, u32)>,
    /// What was said to something that had already gone, or was still busy, by its place in `heard`.
    pub late: Vec<usize>,
}

impl World {
    fn hear(&mut self, event: Event, machine: &mut Machine) {
        match event {
            Event::Say { id, to, word, args, taking } => {
                let said_before = self.heard.len();
                let to_say = to.map(|thing| format!("{} ", thing.kind)).unwrap_or_default();
                let mut said = format!("{to_say}{}", word.name);
                if word.name == "print" {
                    self.printed.insert(said_before);
                    said = args.join("");
                } else if !args.is_empty() {
                    said += &format!("({})", args.join(", "));
                }
                self.heard.push((self.now, said));
                // What's always there is number 0.
                let theirs = to.filter(|thing| thing.id > 0);
                let mut late = theirs.is_some_and(|thing| !self.out.contains_key(&(thing.kind, thing.id)));
                let busy = |(other, to): &(&Word, Option<Thing>)| theirs == *to && word.clashes(other);
                late |= theirs.is_some() && self.asked.values().any(busy);
                self.asked.insert(id, (word, to));
                // A flame's used up as soon as it's put to something.
                if let (Some(kind), Some(taken)) = (word.takes, taking) {
                    late |= self.out.remove(&(kind, taken)).is_none();
                }
                if late {
                    self.late.push(said_before);
                }
                if self.breaks.contains(&said_before) {
                    self.asked.remove(&id);
                    if let (Leaves::Away, Some(thing)) = (word.leaves, to) {
                        self.broken.insert((thing.kind, thing.id));
                    }
                    machine.answer(id, Err(format!("`{}` went wrong", self.heard[said_before].1)));
                } else if !word.waits {
                    self.done(id, machine);
                } else if let Some(time) = takes(word, &args, &self.heard).and_then(|time| self.now.checked_add(time)) {
                    self.due.insert((time, id));
                }
            }
            Event::Forget { id } => {
                self.due.retain(|(_, due)| *due != id);
                self.asked.remove(&id);
            }
            Event::At { .. } | Event::Back { .. } | Event::Out { .. } => {}
        }
    }

    fn done(&mut self, id: u32, machine: &mut Machine) {
        let (word, to) = self.asked.remove(&id).expect("it was asked for");
        if let Some(thing) = to {
            match word.leaves {
                Leaves::Out => drop(self.out.insert((thing.kind, thing.id), word.name)),
                Leaves::Away => drop(self.out.remove(&(thing.kind, thing.id))),
                Leaves::Nothing => {}
            }
        }
        if let Some(kind) = word.gives {
            self.out.insert((kind, id), word.name);
        }
        machine.answer(id, Ok(()));
    }
}

/// How a run went.
pub struct Ran {
    pub world: World,
    /// `None` if it was still going after `patience` steps.
    pub end: Option<End>,
    /// How many places there were for a stop to land.
    pub moments: usize,
    /// Everyone was waiting for something that never came.
    pub quiet: bool,
}

/// What happens to a run from outside.
#[derive(Clone, Debug, Default)]
pub struct Meddling {
    /// The moments it's asked to stop, counting from 0.
    pub stops: BTreeSet<usize>,
    /// The words that go wrong, counting from 0.
    pub breaks: BTreeSet<usize>,
}

/// Runs a program to its end. Only what's passed in can make it go differently.
pub fn run(program: &Program, meddling: &Meddling, patience: usize) -> Ran {
    watch(program, meddling, patience, |_| true)
}

/// The same, and `look` sees the world whenever everyone's waiting, until it doesn't want to go on.
pub fn watch(program: &Program, meddling: &Meddling, patience: usize, mut look: impl FnMut(&World) -> bool) -> Ran {
    let mut machine = Machine::new(program);
    let mut world = World { breaks: meddling.breaks.clone(), ..World::default() };
    let mut quiet = false;
    let mut moments = 0;
    while moments < patience {
        settle(&mut machine, &mut world);
        if !look(&world) || machine.end().is_some() {
            break;
        }
        if meddling.stops.contains(&moments) {
            machine.stop();
            settle(&mut machine, &mut world);
            look(&world);
            if machine.end().is_some() {
                moments += 1;
                break;
            }
        }
        moments += 1;
        match world.due.first().copied() {
            Some((time, id)) if !machine.turning() || time <= world.now + 1 => {
                world.due.pop_first();
                world.now = time;
                world.done(id, &mut machine);
            }
            _ if machine.turning() => {
                world.now += 1;
                machine.turn();
            }
            _ if quiet => break,
            _ => {
                quiet = true;
                machine.stop();
            }
        }
    }
    Ran { end: machine.end().cloned(), world, moments, quiet }
}

/// Lets the machine and the world talk until there's nothing left to say right now.
fn settle(machine: &mut Machine, world: &mut World) {
    loop {
        let events = machine.go();
        if events.is_empty() {
            return;
        }
        for event in events {
            world.hear(event, machine);
        }
    }
}

/// What's left out, in the words that would put it away, and what was said too late.
pub fn left(world: &World) -> Vec<String> {
    let out = world.out.keys().map(|(kind, _)| format!("nobody said {}", words::how_to_put_away(kind, kind)));
    let late = world.late.iter().map(|at| format!("`{}` was said when it couldn't be done", world.heard[*at].1));
    out.chain(late).collect()
}
