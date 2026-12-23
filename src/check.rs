//! Proves, before a program starts, that nothing is left out on any way out of it.
//!
//! It walks the program the way the machine does, but keeps only what's out and who holds it,
//! and it takes every way at once: each place a stop can land, each thing that can go wrong,
//! each `break` and `return`, and getting to the end. Each way goes back up through the same
//! `defer`s and `with`s the machine would run. Whatever is still out at the top is a leak.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use crate::env::{self, Env, FLOW};
use crate::fault::{Fault, Span};
use crate::tree::{Act, Block, Catches, Does, Expr, Function, Kind as Tree, Name, Operator};
use crate::words::{self, Leaves, Word};
use crate::{PRELUDE, Program};

/// More ways through than this, and it says so rather than going on.
const MOST_WAYS: usize = 300;
const TOO_MANY: &str = "There are too many ways through this for me to follow.";
/// As many things as it'll look at before it says so. A program of 2,000 lines needs a tenth of this.
const PATIENCE: usize = 100_000;
const DEEPEST: usize = 40;
const TOO_DEEP: &str = "The calls here go too deep for me to follow.";

/// As much as the check needs to know about a value.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// Nothing that has to be dealt with, and nothing it knows more about.
    Plain,
    /// Certainly true or false.
    Truth,
    /// It went wrong, and nobody's touched it yet.
    Err,
    /// Something that's always there, like `tap`.
    Thing(&'static str),
    /// Something that has to be dealt with.
    Held(Place),
    Word(Name),
    Function(Known),
    Wait(Wait),
}

#[derive(Clone)]
struct Known {
    function: Rc<Function>,
    env: Env<Kind>,
}

impl Known {
    fn address(&self) -> (*const Function, &Env<Kind>) {
        (Rc::as_ptr(&self.function), &self.env)
    }
}
impl PartialEq for Known {
    fn eq(&self, other: &Self) -> bool {
        self.address() == other.address()
    }
}
impl Eq for Known {}
impl PartialOrd for Known {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Known {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.address().cmp(&other.address())
    }
}

/// One thing that was given, by where it was given. `copy` tells apart two that came from the same place.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    kind: &'static str,
    at: Span,
    copy: usize,
}

/// A word that takes a moment, and hasn't been awaited.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Wait {
    on: &'static str,
    name: &'static str,
    held: Option<Place>,
    takes: Option<Place>,
    span: Span,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Hold {
    Held,
    /// A child might be using it, until its nursery ends.
    Lent,
    Gone,
}

#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
struct State {
    /// The things that are out, and where each was put out.
    out: BTreeMap<&'static str, Span>,
    held: BTreeMap<Place, Hold>,
}

/// One way through, so far.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Path {
    kind: Kind,
    state: State,
    env: Env<Kind>,
}

/// One way out. In order of how much a reader would want to be told about it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Way {
    Stopped,
    Failed,
    Broke(Kind),
    Continued,
    Returned(Kind),
    Ended,
}

/// Every way out so far, and where each first happened.
#[derive(Clone, Default, PartialEq)]
struct Ways(BTreeMap<(Way, State), Span>);

impl Ways {
    fn add(&mut self, way: Way, state: State, span: Span) {
        let first = self.0.entry((way, state)).or_insert(span);
        *first = span.min(*first);
    }
}

/// What's wrong. It's kept for each call, since a call that's been followed isn't followed again.
#[derive(Clone, Default, PartialEq)]
struct Trouble {
    leaks: BTreeMap<(&'static str, Span), (Way, Span)>,
    faults: BTreeSet<Fault>,
}

impl Trouble {
    fn leak(&mut self, kind: &'static str, from: Span, way: Way, span: Span) {
        let found = self.leaks.entry((kind, from)).or_insert((way.clone(), span));
        if (&way, span) < (&found.0, found.1) {
            *found = (way, span);
        }
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Call {
    known: Known,
    args: Vec<Kind>,
    state: State,
    shielded: bool,
}

#[derive(Clone, Default, PartialEq)]
struct Followed {
    paths: BTreeSet<(Kind, State)>,
    ways: Ways,
    trouble: Trouble,
}

#[derive(Default)]
struct Check {
    trouble: Trouble,
    /// In a `defer`, where a stop can't land.
    shielded: bool,
    /// What's been named since this was last emptied.
    touched: BTreeSet<Place>,
    /// And how many had been followed before each.
    followed: BTreeMap<Call, (usize, Followed)>,
    count: usize,
    /// How much it's looked at, and where it lost patience.
    looked: usize,
    lost: Option<Span>,
    /// The calls being followed right now, and whether what's known of each so far was used.
    following: Vec<(Call, bool)>,
    /// The functions being lost sight of right now. One can give back another, or itself.
    losing: Vec<Known>,
    /// The functions that can come back round to themselves, so any call to one might go too deep.
    round: BTreeSet<*const Function>,
    /// The names there have been, so what's been the same before is found to be the same again.
    named: BTreeMap<(Env<Kind>, Name, Option<Kind>), Env<Kind>>,
    neighbours: BTreeMap<(Env<Kind>, *const Vec<Rc<Function>>), Env<Kind>>,
    /// The things that somebody deals with somewhere, and where they came from.
    dealt: BTreeSet<(&'static str, Span)>,
    /// The kinds that somebody would have put away, if they'd waited for it.
    unwaited: BTreeSet<&'static str>,
}

pub fn check(program: &Program) -> Result<(), Vec<Fault>> {
    let mut check = Check::default();
    // It can find out that a function comes back round after it's followed calls to it.
    loop {
        let round = check.round.clone();
        let faults = check.program(program);
        if let Some(span) = check.lost {
            return Err(vec![Fault::new(span, TOO_MANY)]);
        }
        if check.round == round {
            return if faults.is_empty() { Ok(()) } else { Err(faults) };
        }
        check = Check { round: check.round, ..Check::default() };
    }
}

/// What a nursery needs to remember from before it began.
struct Nursery {
    shielded: bool,
    lent: BTreeSet<Place>,
}

impl Check {
    fn program(&mut self, program: &Program) -> Vec<Fault> {
        let env = Env::default().functions(&program.prelude);
        let mut ways = Ways::default();
        for path in self.block(&program.body, &env, &State::default(), &mut ways, None) {
            self.unawaited(&path.kind);
            for place in places(&path.kind) {
                self.trouble.leak(place.kind, place.at, Way::Ended, place.at);
            }
            ways.add(Way::Ended, path.state, program.body.span);
        }
        self.all_in(&ways);
        let trouble = std::mem::take(&mut self.trouble);
        let mut faults: Vec<Fault> = trouble.faults.into_iter().collect();
        let refused = !faults.is_empty();
        for ((kind, from), (way, span)) in trouble.leaks {
            if refused && self.unwaited.contains(kind) {
                continue; // It's been told to wait, and that's all that's wrong.
            }
            let put_away = words::how_to_put_away(kind);
            faults.push(match way {
                Way::Stopped => Fault::new(span, format!("If it's stopped here, nobody says {put_away}.")).from(from),
                Way::Failed if self.dealt.contains(&(kind, from)) => {
                    Fault::new(span, format!("If this goes wrong, nobody says {put_away}.")).from(from)
                }
                Way::Failed | Way::Ended => Fault::new(from, format!("Nobody ever says {put_away}.")),
                _ => Fault::new(span, format!("This leaves, and nobody's said {put_away}.")).from(from),
            });
        }
        faults.sort();
        faults
    }

    /// These names, and one more. `None` is a function that nothing flows into.
    fn naming(&mut self, env: &Env<Kind>, name: &Name, kind: Option<Kind>) -> Env<Kind> {
        let again = self.named.entry((env.clone(), name.clone(), kind.clone()));
        again.or_insert_with(|| if **name == *FLOW { env.flowing(kind) } else { env.fixed(name, kind.unwrap_or(Kind::Plain)) }).clone()
    }

    fn fault(&mut self, span: Span, message: impl Into<String>) {
        self.trouble.faults.insert(Fault::new(span, message));
    }

    /// At the end of a task, nothing may still be out.
    fn all_in(&mut self, ways: &Ways) {
        for ((way, state), span) in &ways.0 {
            for (kind, from) in &state.out {
                self.trouble.leak(kind, *from, way.clone(), *span);
            }
        }
    }

    fn block(&mut self, block: &Block, env: &Env<Kind>, state: &State, ways: &mut Ways, nursery: Option<&Nursery>) -> Vec<Path> {
        let mut inside = Ways::default();
        let paths = self.rest(block, 0, env, BTreeSet::from([state.clone()]), &mut inside, nursery);
        let mut left = BTreeSet::new();
        for mut path in paths {
            self.forget(state, &mut path.state, &path.kind, &Way::Ended, block.span);
            left.insert(Path { env: env.clone(), ..path });
        }
        for ((way, mut after), span) in inside.0 {
            let carried = match &way {
                Way::Broke(kind) | Way::Returned(kind) => kind.clone(),
                _ => Kind::Plain,
            };
            self.forget(state, &mut after, &carried, &way, span);
            ways.add(way, after, span);
        }
        left.into_iter().collect()
    }

    /// The names of a block end with it, so what they held has to have been dealt with, unless it's carried out.
    fn forget(&mut self, before: &State, after: &mut State, carried: &Kind, way: &Way, span: Span) {
        let carried = places(carried);
        let keeps = |place: &Place| before.held.contains_key(place) || carried.contains(&place);
        for (place, hold) in set_aside(after, keeps) {
            if hold != Hold::Gone {
                self.trouble.leak(place.kind, place.at, way.clone(), span);
            }
        }
    }

    /// From this statement to the end of its block, from every state it could be got to in.
    fn rest(&mut self, block: &Block, at: usize, env: &Env<Kind>, states: BTreeSet<State>, ways: &mut Ways, nursery: Option<&Nursery>) -> Vec<Path> {
        let mut paths: BTreeSet<Path> = states.into_iter().map(|state| Path { kind: Kind::Plain, state, env: env.clone() }).collect();
        for (at, statement) in block.statements.iter().enumerate().skip(at) {
            paths = match &statement.does {
                Does::Fns(functions) => paths.into_iter().map(|path| Path { env: self.knowing(functions, &path.env), ..path }).collect(),
                Does::Defer(_) | Does::With(_) => {
                    let mut around: BTreeMap<Env<Kind>, BTreeSet<State>> = BTreeMap::new();
                    for path in paths {
                        around.entry(path.env).or_default().insert(path.state);
                    }
                    let under = around.into_iter().flat_map(|(env, states)| self.around(block, at, &env, states, ways, nursery));
                    return under.collect();
                }
                Does::Let { value, .. } | Does::Set { value, .. } | Does::Expr(value) => {
                    let shielded = self.shielded;
                    self.shielded &= nursery.is_none();
                    let mut here = Ways::default();
                    let last = at + 1 == block.statements.len();
                    let after = self.statement(&statement.does, value, last, paths, &mut here);
                    self.shielded = shielded;
                    self.leaving(here, brace(block), ways, nursery);
                    self.not_too_many(after, statement.span)
                }
            };
        }
        self.joined(paths, brace(block), ways, nursery)
    }

    /// A `defer` or a `with` is around everything after it.
    fn around(&mut self, block: &Block, at: usize, env: &Env<Kind>, states: BTreeSet<State>, ways: &mut Ways, nursery: Option<&Nursery>) -> Vec<Path> {
        let mut inside = Ways::default();
        let mut paths = self.rest(block, at + 1, env, states, &mut inside, nursery);
        let with = match &block.statements[at].does {
            Does::With(with) => with,
            Does::Defer(body) => {
                let mut after = Vec::new();
                for path in paths {
                    for (state, wrong) in self.tidy(body, env, &path.state) {
                        match wrong {
                            Some(span) => ways.add(Way::Failed, state, span),
                            None => after.push(Path { state, ..path.clone() }),
                        }
                    }
                }
                for ((way, left), span) in inside.0 {
                    for (state, wrong) in self.tidy(body, env, &left) {
                        match wrong {
                            Some(wrong) => ways.add(Way::Failed, state, wrong),
                            None => ways.add(way.clone(), state, span),
                        }
                    }
                }
                return after;
            }
            _ => unreachable!("only a `defer` or a `with` is around anything"),
        };
        for ((way, left), span) in inside.0 {
            match (&with.catches, &way) {
                (Catches::Error(name), Way::Failed) => {
                    let env = self.naming(env, name, Some(Kind::Plain));
                    paths.extend(self.block(&with.body, &env, &left, ways, None));
                }
                (Catches::Cancel, Way::Stopped) => {
                    for (state, wrong) in self.tidy(&with.body, env, &left) {
                        match wrong {
                            Some(wrong) => ways.add(Way::Failed, state, wrong),
                            None => ways.add(Way::Stopped, state, span),
                        }
                    }
                }
                _ => ways.add(way, left, span),
            }
        }
        paths
    }

    fn knowing(&mut self, functions: &Rc<Vec<Rc<Function>>>, env: &Env<Kind>) -> Env<Kind> {
        for function in &**functions {
            self.remembers(function, env, function.span);
        }
        let again = self.neighbours.entry((env.clone(), Rc::as_ptr(functions)));
        again.or_insert_with(|| env.functions(functions)).clone()
    }

    fn statement(&mut self, does: &Does, value: &Rc<Expr>, last: bool, from: BTreeSet<Path>, ways: &mut Ways) -> BTreeSet<Path> {
        if last && matches!(does, Does::Expr(_)) {
            return from.iter().flat_map(|path| self.expr(value, &path.env, &path.state, ways)).collect();
        }
        let mut paths: Vec<Path> = from.iter().flat_map(|path| self.touch(value, &path.env, &path.state, ways)).collect();
        // What only might be true or false isn't known to be.
        let unsure: BTreeSet<Env<Kind>> = paths.iter().filter(|path| path.kind == Kind::Plain).map(|path| path.env.clone()).collect();
        for path in &mut paths {
            let mut kind = std::mem::replace(&mut path.kind, Kind::Plain);
            match does {
                Does::Let { name, mutable: false, .. } => {
                    // Naming what already has a name moves it, so the old name is no use now.
                    if let (Kind::Held(place), Tree::Name(_)) = (&kind, &value.kind) {
                        let moved = fresh(&path.state, place.kind, place.at);
                        path.state.held.insert(place.clone(), Hold::Gone);
                        path.state.held.insert(moved.clone(), Hold::Held);
                        kind = Kind::Held(moved);
                    } else if kind == Kind::Truth && unsure.contains(&path.env) {
                        kind = Kind::Plain;
                    }
                    path.env = self.naming(&path.env, name, Some(kind));
                }
                Does::Let { name, .. } => {
                    self.plain(&kind, value.span);
                    path.env = self.naming(&path.env, name, Some(Kind::Plain));
                }
                Does::Set { .. } => self.plain(&kind, value.span),
                _ => self.unawaited(&kind),
            }
        }
        paths.into_iter().collect()
    }

    /// Getting to the end of a nursery means waiting for its children, and any of them could go wrong.
    fn joined(&mut self, paths: BTreeSet<Path>, span: Span, ways: &mut Ways, nursery: Option<&Nursery>) -> Vec<Path> {
        let Some(nursery) = nursery else { return paths.into_iter().collect() };
        let mut after = Vec::new();
        for mut path in paths {
            nursery.give_back(&mut path.state);
            if !nursery.shielded {
                ways.add(Way::Stopped, path.state.clone(), span);
            }
            ways.add(Way::Failed, path.state.clone(), span);
            after.push(path);
        }
        after
    }

    /// Every other way out of a nursery waits for the children too, at its `}`.
    fn leaving(&mut self, from: Ways, end: Span, ways: &mut Ways, nursery: Option<&Nursery>) {
        for ((way, mut state), span) in from.0 {
            if let Some(nursery) = nursery {
                nursery.give_back(&mut state);
                ways.add(Way::Failed, state.clone(), end);
                if nursery.shielded && way == Way::Stopped {
                    continue;
                }
                if !nursery.shielded {
                    ways.add(Way::Stopped, state.clone(), end);
                }
            }
            ways.add(way, state, span);
        }
    }

    /// Runs a `defer`, or a `with cancel()`. What's out afterwards, and where it went wrong if it did.
    fn tidy(&mut self, body: &Block, env: &Env<Kind>, state: &State) -> Vec<(State, Option<Span>)> {
        let shielded = std::mem::replace(&mut self.shielded, true);
        let mut ways = Ways::default();
        let paths = self.block(body, env, state, &mut ways, None);
        self.shielded = shielded;
        let mut after = BTreeSet::new();
        for path in paths {
            self.unawaited(&path.kind);
            after.insert((path.state, (path.kind == Kind::Err).then_some(body.span)));
        }
        after.extend(ways.0.into_iter().map(|((_, state), span)| (state, Some(span))));
        after.into_iter().collect()
    }

    fn not_too_many<T: Ord>(&mut self, ways: BTreeSet<T>, span: Span) -> BTreeSet<T> {
        if ways.len() <= MOST_WAYS {
            return ways;
        }
        self.fault(span, TOO_MANY);
        ways.into_iter().take(1).collect()
    }

    fn expr(&mut self, expr: &Rc<Expr>, env: &Env<Kind>, state: &State, ways: &mut Ways) -> Vec<Path> {
        self.looked += 1;
        if self.looked > PATIENCE {
            self.lost.get_or_insert(expr.span);
            return Vec::new();
        }
        let path = |kind| vec![Path { kind, state: state.clone(), env: env.clone() }];
        match &expr.kind {
            Tree::Bool(_) => path(Kind::Truth),
            Tree::Nil | Tree::Int(_) | Tree::Text(_) => path(Kind::Plain),
            Tree::Word(name) => path(Kind::Word(name.clone())),
            Tree::Thing(name) => path(words::THINGS.iter().find(|thing| ***thing == **name).map_or(Kind::Plain, |thing| Kind::Thing(thing))),
            Tree::Name(name) => {
                let kind = match env.get(name) {
                    Some(env::Found::Value(kind)) => kind,
                    Some(env::Found::Function(function, env)) => Kind::Function(Known { function, env }),
                    None => Kind::Plain,
                };
                for place in places(&kind) {
                    self.touched.insert(place.clone());
                    if state.held.get(place) == Some(&Hold::Gone) {
                        self.trouble.faults.insert(Fault::new(expr.span, format!("`{name}` has already been dealt with.")).from(place.at));
                        return path(Kind::Plain);
                    }
                }
                path(kind)
            }
            Tree::Flow => match env.flow() {
                Some(kind) => path(kind),
                None => {
                    ways.add(Way::Failed, state.clone(), expr.span);
                    Vec::new()
                }
            },
            Tree::Function(function) => {
                self.remembers(function, env, expr.span);
                path(Kind::Function(Known { function: function.clone(), env: env.clone() }))
            }
            Tree::Group(block) => self.block(block, env, state, ways, None),
            Tree::Nursery(block) => {
                let lent = state.held.iter().filter(|(_, hold)| **hold == Hold::Lent).map(|(place, _)| place.clone());
                let nursery = Nursery { shielded: self.shielded, lent: lent.collect() };
                self.block(block, env, state, ways, Some(&nursery))
            }
            Tree::If { cond, then, otherwise } => {
                let mut after = BTreeSet::new();
                for path in self.touch(cond, env, state, ways) {
                    self.plain(&path.kind, cond.span);
                    if path.kind != Kind::Truth {
                        ways.add(Way::Failed, path.state.clone(), cond.span);
                    }
                    after.extend(self.block(then, &path.env, &path.state, ways, None));
                    match otherwise {
                        Some(block) => after.extend(self.block(block, &path.env, &path.state, ways, None)),
                        None => drop(after.insert(Path { kind: Kind::Plain, ..path })),
                    }
                }
                after.into_iter().collect()
            }
            Tree::Loop(body) => self.go_round(body, env, state, ways),
            Tree::Spawn { body, sure } => {
                if !sure {
                    ways.add(Way::Failed, state.clone(), expr.span);
                }
                vec![Path { kind: Kind::Plain, state: self.spawn(body, env, state), env: env.clone() }]
            }
            Tree::Continue => {
                ways.add(Way::Continued, state.clone(), expr.span);
                Vec::new()
            }
            Tree::Act(act, parts) => {
                let mut paths = vec![(Vec::new(), state.clone(), env.clone())];
                let hands_on = matches!(act, Act::Break | Act::Return);
                for part in parts {
                    let mut next = BTreeSet::new();
                    for (mut got, state, env) in paths {
                        let mut worked_out = if hands_on { self.expr(part, &env, &state, ways) } else { self.touch(part, &env, &state, ways) };
                        let Some(last) = worked_out.pop() else { continue };
                        for path in worked_out {
                            next.insert(([&got[..], &[path.kind]].concat(), path.state, path.env));
                        }
                        got.push(last.kind);
                        next.insert((got, last.state, last.env));
                    }
                    paths = self.not_too_many(next, part.span).into_iter().collect();
                }
                let mut after = BTreeSet::new();
                for (got, state, env) in paths {
                    after.extend(self.act(act, expr.span, parts, got, &state, &env, ways));
                }
                after.into_iter().collect()
            }
        }
    }

    /// What a function remembers from outside it can't be anything that has to be dealt with.
    fn remembers(&mut self, function: &Function, env: &Env<Kind>, span: Span) {
        for name in &function.captures {
            if let Some(env::Found::Value(kind)) = env.get(name)
                && let Some(place) = places(&kind).first()
            {
                self.fault(span, holds_on(place.kind));
            }
        }
    }

    /// Works something out and touches it, which throws it if it went wrong.
    fn touch(&mut self, expr: &Rc<Expr>, env: &Env<Kind>, state: &State, ways: &mut Ways) -> Vec<Path> {
        let mut paths = self.expr(expr, env, state, ways);
        paths.retain(|path| {
            if path.kind == Kind::Err {
                ways.add(Way::Failed, path.state.clone(), expr.span);
            }
            path.kind != Kind::Err
        });
        paths
    }

    fn go_round(&mut self, body: &Block, env: &Env<Kind>, state: &State, ways: &mut Ways) -> Vec<Path> {
        let mut seen = BTreeSet::from([state.clone()]);
        let mut next = vec![state.clone()];
        let mut after = BTreeSet::new();
        while let Some(state) = next.pop() {
            let mut inside = Ways::default();
            let mut rounds = BTreeSet::new();
            for path in self.block(body, env, &state, &mut inside, None) {
                self.unawaited(&path.kind);
                if path.kind == Kind::Err {
                    ways.add(Way::Failed, path.state, body.span);
                } else {
                    rounds.insert(path.state);
                }
            }
            for ((way, state), span) in inside.0 {
                match way {
                    Way::Broke(kind) => drop(after.insert(Path { kind, state, env: env.clone() })),
                    Way::Continued => drop(rounds.insert(state)),
                    way => ways.add(way, state, span),
                }
            }
            for state in rounds {
                if !self.shielded {
                    ways.add(Way::Stopped, state.clone(), body.span);
                }
                if seen.insert(state.clone()) {
                    next.push(state);
                }
            }
            if seen.len() > MOST_WAYS {
                self.not_too_many(seen, body.span);
                break;
            }
        }
        after.into_iter().collect()
    }

    /// A child takes over whatever it deals with. The rest it can only use, while its parent holds on to it.
    fn spawn(&mut self, body: &Block, env: &Env<Kind>, state: &State) -> State {
        let (trouble, touched) = (self.trouble.clone(), std::mem::take(&mut self.touched));
        let mut ways = self.child(body, env, state);
        let ends: Vec<&State> = ways.0.keys().map(|(_, state)| state).collect();
        let moved = |place: &Place| ends.iter().any(|end| end.held.get(place) == Some(&Hold::Gone));
        let mut theirs = State::default();
        for (place, hold) in &state.held {
            let hold = if *hold == Hold::Held && !moved(place) { Hold::Lent } else { hold.clone() };
            theirs.held.insert(place.clone(), hold);
        }
        theirs.out = state.out.clone();
        theirs.out.retain(|kind, _| ends.iter().all(|end| !end.out.contains_key(kind)));
        if theirs != *state {
            self.trouble = trouble;
            ways = self.child(body, env, &theirs);
        }
        self.all_in(&ways);
        for ((way, end), span) in &ways.0 {
            for (place, hold) in &end.held {
                if *hold == Hold::Held {
                    self.trouble.leak(place.kind, place.at, way.clone(), *span);
                }
            }
        }
        let mut ours = state.clone();
        ours.out.retain(|kind, _| !theirs.out.contains_key(kind));
        for (place, hold) in &mut ours.held {
            match theirs.held[place] {
                Hold::Held => *hold = Hold::Gone,
                Hold::Lent if self.touched.contains(place) => *hold = Hold::Lent,
                _ => {}
            }
        }
        self.touched.extend(touched);
        ours
    }

    fn child(&mut self, body: &Block, env: &Env<Kind>, state: &State) -> Ways {
        let shielded = std::mem::replace(&mut self.shielded, false);
        let mut ways = Ways::default();
        for path in self.block(body, env, state, &mut ways, None) {
            match &path.kind {
                Kind::Wait(_) => self.unawaited(&path.kind),
                Kind::Held(place) => self.fault(body.span, format!("A child can't leave the {} behind when it goes.", place.kind)),
                kind => self.plain(kind, body.span),
            }
            ways.add(Way::Ended, path.state, body.span);
        }
        self.shielded = shielded;
        ways
    }

    fn act(&mut self, act: &Act, span: Span, parts: &[Rc<Expr>], mut got: Vec<Kind>, state: &State, env: &Env<Kind>, ways: &mut Ways) -> Vec<Path> {
        let path = |kind| Path { kind, state: state.clone(), env: env.clone() };
        let part = |at: usize| parts.get(at).map_or(span, |part| part.span);
        let plain = |check: &mut Check, comes_to: Kind, can_fail: bool, ways: &mut Ways| {
            for (at, kind) in got.iter().enumerate() {
                // Only a list keeps what it's given.
                if matches!(act, Act::List(_)) { check.plain(kind, part(at)) } else { check.looked_at(kind, part(at)) }
            }
            if can_fail {
                ways.add(Way::Failed, state.clone(), span);
            }
            vec![path(comes_to)]
        };
        match act {
            Act::Operate(Operator::Equal | Operator::Unequal) => plain(self, Kind::Truth, false, ways),
            Act::Operate(Operator::Less | Operator::More | Operator::AtMost | Operator::AtLeast) => plain(self, Kind::Truth, true, ways),
            Act::Not => plain(self, Kind::Truth, got[0] != Kind::Truth, ways),
            Act::List(spread) => plain(self, Kind::Plain, spread.contains(&true), ways),
            Act::Operate(_) | Act::Negate | Act::Index | Act::Join => plain(self, Kind::Plain, true, ways),
            Act::Try => vec![path(got.remove(0))],
            Act::As(name) => {
                let kind = got.remove(0);
                vec![Path { env: self.naming(env, name, Some(kind.clone())), ..path(kind) }]
            }
            Act::Break => {
                ways.add(Way::Broke(got.remove(0)), state.clone(), span);
                Vec::new()
            }
            Act::Return => {
                ways.add(Way::Returned(got.remove(0)), state.clone(), span);
                Vec::new()
            }
            Act::Await => match got.remove(0) {
                Kind::Wait(wait) => {
                    let word = words::find(wait.on, wait.name).expect("it was found before");
                    if word.leaves != Leaves::Away && !self.shielded {
                        ways.add(Way::Stopped, state.clone(), span);
                    }
                    let done = self.said(word, wait.held.as_ref(), wait.takes.as_ref(), wait.span, state);
                    done.into_iter().map(|(kind, state)| Path { kind, state, env: env.clone() }).collect()
                }
                kind => {
                    self.plain(&kind, part(0));
                    if !self.shielded {
                        ways.add(Way::Stopped, state.clone(), span);
                    }
                    ways.add(Way::Failed, state.clone(), span);
                    vec![path(Kind::Err), path(Kind::Plain)]
                }
            },
            Act::Call { .. } => match got.remove(0) {
                Kind::Word(name) => {
                    let after = self.word(&name, got, span, state, ways);
                    after.into_iter().map(|(kind, state)| Path { kind, state, env: env.clone() }).collect()
                }
                Kind::Function(known) => {
                    let after = self.call(known, got, span, state, ways);
                    after.into_iter().map(|(kind, state)| Path { kind, state, env: env.clone() }).collect()
                }
                kind => {
                    self.plain(&kind, part(0));
                    for (at, kind) in got.iter().enumerate() {
                        self.plain(kind, part(at + 1));
                    }
                    ways.add(Way::Failed, state.clone(), span);
                    if !self.shielded {
                        ways.add(Way::Stopped, state.clone(), span);
                    }
                    // Whatever this is, it could call any of these.
                    self.comes_round(0);
                    vec![path(Kind::Err), path(Kind::Plain)]
                }
            },
        }
    }

    fn word(&mut self, name: &Name, mut args: Vec<Kind>, span: Span, state: &State, ways: &mut Ways) -> Vec<(Kind, State)> {
        if words::BUILT_IN.contains(&&**name) {
            args.iter().for_each(|kind| self.plain(kind, span));
            ways.add(Way::Failed, state.clone(), span);
            return if &**name == "throw" { Vec::new() } else { vec![(Kind::Plain, state.clone())] };
        }
        let on = match args.first() {
            Some(Kind::Thing(kind)) => Some(*kind),
            Some(Kind::Held(place)) => Some(place.kind),
            _ => None,
        };
        let Some(word) = on.and_then(|kind| words::find(kind, name)).or_else(|| words::find("", name)) else {
            if let Some(kind) = on {
                self.fault(span, words::cannot(name, kind));
            } else if matters(name) {
                self.fault(span, format!("I can't tell which thing would `{name}`, so I can't promise it's dealt with."));
            }
            args.iter().for_each(|kind| self.looked_at(kind, span));
            ways.add(Way::Failed, state.clone(), span);
            return vec![(Kind::Err, state.clone()), (Kind::Plain, state.clone())];
        };
        let to = if word.on.is_empty() { None } else { Some(args.remove(0)) };
        let takes = match (word.takes, args.first()) {
            (Some(kind), Some(Kind::Held(place))) if place.kind == kind => Some(place.clone()),
            (Some(kind), _) => {
                self.fault(span, format!("`{name}` needs a {kind}."));
                return vec![(Kind::Plain, state.clone())];
            }
            _ => None,
        };
        let others = &args[usize::from(takes.is_some())..];
        if others.len() != word.plain {
            self.fault(span, format!("`{name}` needs {} in the brackets, not {}.", word.plain, others.len()));
        }
        others.iter().for_each(|kind| self.looked_at(kind, span));
        let held = to.and_then(|kind| places(&kind).first().map(|place| (*place).clone()));
        if word.waits {
            let wait = Wait { on: word.on, name: word.name, held, takes, span };
            return vec![(Kind::Wait(wait), state.clone())];
        }
        self.said(word, held.as_ref(), takes.as_ref(), span, state)
    }

    /// A word the world has heard. Either it's done, or it went wrong and what it used up is gone all the same.
    fn said(&mut self, word: &'static Word, held: Option<&Place>, takes: Option<&Place>, span: Span, state: &State) -> Vec<(Kind, State)> {
        let mut after = state.clone();
        for place in takes.into_iter().chain(held.filter(|_| word.leaves == Leaves::Away)) {
            match after.held.insert(place.clone(), Hold::Gone) {
                Some(Hold::Held) => drop(self.dealt.insert((place.kind, place.at))),
                Some(Hold::Lent) => self.fault(span, format!("A child might still be using the {} here.", place.kind)),
                Some(Hold::Gone) => self.fault(span, format!("The {} has already been dealt with.", place.kind)),
                None => self.fault(span, holds_on(place.kind)),
            }
        }
        if word.leaves == Leaves::Away
            && let Some(from) = after.out.remove(word.on)
        {
            self.dealt.insert((word.on, from));
        }
        let wrong = after.clone();
        if word.leaves == Leaves::Out {
            after.out.entry(word.on).or_insert(span);
        }
        let kind = match word.gives {
            Some(kind) => {
                let place = fresh(&after, kind, span);
                after.held.insert(place.clone(), Hold::Held);
                Kind::Held(place)
            }
            None => Kind::Plain,
        };
        vec![(Kind::Err, wrong), (kind, after)]
    }

    fn call(&mut self, known: Known, mut args: Vec<Kind>, span: Span, state: &State, ways: &mut Ways) -> Vec<(Kind, State)> {
        let params = known.function.params.len();
        if args.len() != params && args.len() != params + 1 {
            let name = known.function.name.as_deref().unwrap_or("This function");
            self.fault(span, format!("{name} needs {params} in the brackets, not {}.", args.len()));
            return vec![(Kind::Plain, state.clone())];
        }
        if known.function.goes_round && !self.shielded {
            ways.add(Way::Stopped, state.clone(), span);
        }
        let function = Rc::as_ptr(&known.function);
        if let Some(before) = self.following.iter().position(|(call, _)| Rc::as_ptr(&call.known.function) == function) {
            self.comes_round(before);
        }
        if known.function.goes_round || self.round.contains(&function) {
            ways.add(Way::Failed, state.clone(), span);
        }
        for arg in &mut args {
            // A function that's handed on is only followed as far as this call can see.
            if self.following.len() > DEEPEST {
                self.plain(arg, span);
                *arg = Kind::Plain;
            }
        }
        // It can't see what only its caller holds, so that's set aside.
        let passed: BTreeSet<Place> = args.iter().flat_map(places).cloned().collect();
        let mut inside = state.clone();
        let aside = set_aside(&mut inside, |place| passed.contains(place));
        let followed = self.follow(Call { known: known.clone(), args, state: inside, shielded: self.shielded }, span);
        // It's the outermost call that's too much.
        self.lost = self.lost.map(|_| span);

        let from_prelude = known.function.span.start >= PRELUDE;
        let here = |at: Span| if from_prelude && at.start >= PRELUDE { span } else { at };
        let Trouble { leaks, faults } = followed.trouble;
        for ((kind, from), (way, at)) in leaks {
            self.trouble.leak(kind, here(from), way, here(at));
        }
        for fault in faults {
            self.trouble.faults.insert(Fault { span: here(fault.span), from: fault.from.map(here), ..fault });
        }
        let back = |mut kind: Kind, mut after: State| {
            for place in places(&kind).into_iter().cloned().collect::<Vec<_>>() {
                if aside.contains_key(&place) {
                    let hold = after.held.remove(&place).unwrap_or(Hold::Gone);
                    let mut all = after.clone();
                    all.held.extend(aside.clone());
                    let new = fresh(&all, place.kind, place.at);
                    after.held.insert(new.clone(), hold);
                    rename(&mut kind, &place, &new);
                }
            }
            after.held.extend(aside.clone());
            (kind, after)
        };
        for ((way, after), at) in followed.ways.0 {
            ways.add(way, back(Kind::Plain, after).1, here(at));
        }
        followed.paths.into_iter().map(|(kind, after)| back(kind, after)).collect()
    }

    /// The calls from this one on are all on the way back round to where they were.
    fn comes_round(&mut self, from: usize) {
        self.round.extend(self.following[from..].iter().map(|(call, _)| Rc::as_ptr(&call.known.function)));
    }

    /// Follows a call through its function. One that comes back to itself is followed until there's nothing new.
    fn follow(&mut self, call: Call, span: Span) -> Followed {
        if let Some((_, used)) = self.following.iter_mut().find(|(other, _)| *other == call) {
            *used = true;
            return self.followed.get(&call).map(|(_, followed)| followed.clone()).unwrap_or_default();
        }
        if let Some((_, followed)) = self.followed.get(&call) {
            return followed.clone();
        }
        if self.following.len() > DEEPEST * 2 {
            self.fault(span, TOO_DEEP);
            return Followed::default();
        }
        let mut known = Followed::default();
        loop {
            let before = self.count;
            self.count += 1;
            self.followed.insert(call.clone(), (before, known.clone()));
            self.following.push((call.clone(), false));
            let now = self.through(&call);
            let used = self.following.pop().is_some_and(|(_, used)| used);
            if !used || now == known {
                self.followed.insert(call, (before, now.clone()));
                return now;
            }
            // What was worked out from half an answer is worked out again.
            self.followed.retain(|_, (when, _)| *when < before);
            known = now;
        }
    }

    fn through(&mut self, call: &Call) -> Followed {
        let outside = std::mem::take(&mut self.trouble);
        let function = &call.known.function;
        let mut args = call.args.iter().cloned();
        let flowing = if args.len() > function.params.len() { args.next() } else { None };
        let mut env = self.naming(&call.known.env, &FLOW.into(), flowing);
        for (param, kind) in function.params.iter().zip(args) {
            env = self.naming(&env, param, Some(kind));
        }
        let mut inside = Ways::default();
        let paths = self.block(&function.body, &env, &call.state, &mut inside, None);
        let mut followed = Followed { paths: paths.into_iter().map(|path| (path.kind, path.state)).collect(), ..Followed::default() };
        for ((way, state), span) in inside.0 {
            match way {
                Way::Returned(kind) => drop(followed.paths.insert((kind, state))),
                way => followed.ways.add(way, state, span),
            }
        }
        followed.trouble = std::mem::replace(&mut self.trouble, outside);
        followed
    }

    /// From here on the check loses sight of this, so there can't be anything to deal with in it.
    fn plain(&mut self, kind: &Kind, span: Span) {
        match kind {
            Kind::Plain | Kind::Truth | Kind::Err => {}
            Kind::Thing(thing) => self.fault(span, format!("I'd lose sight of the {thing} in here.")),
            Kind::Held(place) => {
                let message = format!("The {} has to be dealt with, so I can't lose sight of it in here.", place.kind);
                self.trouble.faults.insert(Fault::new(span, message).from(place.at));
            }
            Kind::Word(name) => {
                if matters(name) {
                    self.fault(span, format!("I'd lose sight of what `{name}` does in here."));
                }
            }
            Kind::Wait(wait) => {
                let word = words::find(wait.on, wait.name).expect("it was found before");
                if word.leaves != Leaves::Nothing || word.gives.is_some() || !places(kind).is_empty() {
                    self.fault(span, format!("I'd lose sight of `{} {}` in here. Give it its own `await`.", wait.on, wait.name));
                }
            }
            Kind::Function(known) => {
                if self.losing.contains(known) {
                    return;
                }
                if self.losing.len() > DEEPEST {
                    return self.fault(span, TOO_DEEP);
                }
                self.losing.push(known.clone());
                let args = vec![Kind::Plain; known.function.params.len() + 1];
                let shielded = std::mem::replace(&mut self.shielded, false);
                let mut ways = Ways::default();
                for (kind, state) in self.call(known.clone(), args, span, &State::default(), &mut ways) {
                    self.plain(&kind, span);
                    ways.add(Way::Ended, state, span);
                }
                self.all_in(&ways);
                self.shielded = shielded;
                self.losing.pop();
            }
        }
    }

    /// This is only read, and not kept, so it can be one of the things that are always there.
    fn looked_at(&mut self, kind: &Kind, span: Span) {
        if !matches!(kind, Kind::Thing(_)) {
            self.plain(kind, span);
        }
    }

    fn unawaited(&mut self, kind: &Kind) {
        if let Kind::Wait(wait) = kind {
            if words::find(wait.on, wait.name).is_some_and(|word| word.leaves == Leaves::Away) {
                self.unwaited.insert(wait.on);
            }
            self.fault(wait.span, "This takes a moment, and nobody's waiting for it. It needs an `await`.");
        }
    }
}

impl Nursery {
    /// Once the children have gone, what they borrowed is back.
    fn give_back(&self, state: &mut State) {
        for (place, hold) in &mut state.held {
            if *hold == Hold::Lent && !self.lent.contains(place) {
                *hold = Hold::Held;
            }
        }
    }
}

/// Where a nursery waits for its children.
fn brace(block: &Block) -> Span {
    Span { start: block.span.end - 1, end: block.span.end }
}

/// Takes out every place that isn't kept.
fn set_aside(state: &mut State, keeps: impl Fn(&Place) -> bool) -> BTreeMap<Place, Hold> {
    let (kept, aside) = std::mem::take(&mut state.held).into_iter().partition(|(place, _)| keeps(place));
    state.held = kept;
    aside
}

/// The things this value would have to be dealt with for.
fn places(kind: &Kind) -> Vec<&Place> {
    match kind {
        Kind::Held(place) => vec![place],
        Kind::Wait(wait) => wait.held.iter().chain(&wait.takes).collect(),
        _ => Vec::new(),
    }
}

fn rename(kind: &mut Kind, from: &Place, to: &Place) {
    let places: Vec<&mut Place> = match kind {
        Kind::Held(place) => vec![place],
        Kind::Wait(wait) => wait.held.iter_mut().chain(&mut wait.takes).collect(),
        _ => Vec::new(),
    };
    for place in places {
        if place == from {
            *place = to.clone();
        }
    }
}

fn fresh(state: &State, kind: &'static str, at: Span) -> Place {
    let mut place = Place { kind, at, copy: 0 };
    while state.held.contains_key(&place) {
        place.copy += 1;
    }
    place
}

fn holds_on(kind: &str) -> String {
    format!("A function can be kept, or used twice, so it can't hold on to the {kind}.")
}

/// Could this word leave something to be dealt with, or use something up?
fn matters(name: &str) -> bool {
    let mut meanings = words::WORDS.iter().filter(|word| word.name == name);
    meanings.any(|word| word.leaves == Leaves::Out || word.gives.is_some() || word.takes.is_some())
}
