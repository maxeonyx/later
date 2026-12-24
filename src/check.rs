//! Proves, before a program starts, that nothing is left out on any way out of it.
//!
//! It walks the program the way the machine does, but keeps only what's out and who holds it,
//! and it takes every way at once: each place a stop can land, each thing that can go wrong,
//! each `break` and `return`, and getting to the end. Each way goes back up through the same
//! `defer`s and `with`s the machine would run. Whatever is still out at the top is a leak.

use std::cmp::Ordering;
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
    /// It would go wrong, but only if somebody touched it.
    Missing,
    /// Something that's always there, like `tap`.
    Thing(&'static str),
    /// Something that has to be dealt with.
    Held(Place),
    /// A child that's been spawned.
    Child(Place),
    Word(Name),
    /// It leans on whatever it mentions, so it's no use once that's gone.
    Function(Known),
    Wait(Wait),
    /// Waits and children, among others.
    List(Vec<Kind>),
    /// `all`, or `race`.
    Together(Vec<Kind>, Rush),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rush {
    All,
    Race,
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
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Known {
    fn cmp(&self, other: &Self) -> Ordering {
        self.address().cmp(&other.address())
    }
}

/// One thing that was given, or one child, by where it began. `copy` tells apart two that came from the same place.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    kind: &'static str,
    at: Span,
    copy: usize,
}

const CHILD: &str = "child";
/// Every child that was spawned at one place and that nobody can wait for any more.
const ANY: usize = usize::MAX;
/// Whoever a child borrowed something from. The child can use it, and can't put it away.
const PARENT: Place = Place { kind: CHILD, at: Span { start: 0, end: 0 }, copy: ANY };

/// A word that takes a moment, and hasn't been awaited.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Wait {
    on: &'static str,
    name: &'static str,
    held: Option<Place>,
    takes: Option<Place>,
    span: Span,
}

impl Wait {
    fn word(&self) -> &'static Word {
        words::find(self.on, self.name).expect("it was found before")
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Hold {
    /// It's this task's to deal with. A child is held by whoever spawned it: only they can be sure it's over when they've
    /// waited for it. Anybody else could be told that everyone's waiting for each other.
    Held,
    /// These children might be using it, until they've been waited for, or their nursery ends.
    Lent(BTreeSet<Place>),
    Gone,
}

#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
struct State {
    /// The things that are out, and where each was put out.
    out: BTreeMap<&'static str, Span>,
    held: BTreeMap<Place, Hold>,
    /// Of what's gone, what went wrong when it was put away. It can be put away again, and needn't be.
    tried: BTreeSet<Place>,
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

impl Way {
    /// What went wrong and wasn't touched is thrown when it leaves a nursery, or a `with error(e)`.
    fn thrown(self) -> Way {
        match self {
            Way::Broke(Kind::Err) | Way::Returned(Kind::Err) => Way::Failed,
            way => way,
        }
    }
}

/// Where a way out began.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct At {
    /// It was already on the way out, and this is only what happened while a nursery waited for its children.
    late: bool,
    span: Span,
}

impl From<Span> for At {
    fn from(span: Span) -> At {
        At { late: false, span }
    }
}

/// Every way out so far, where each first happened, and what was tried on the way.
#[derive(Clone, Default, PartialEq)]
struct Ways(BTreeMap<(Way, State), (At, BTreeSet<Place>)>);

impl Ways {
    /// Two that only differ in what was tried come to one, and what's gone on either is gone. So there are no more ways
    /// than if nothing could be tried again, and nothing's lost: what can be done has to be fine on both.
    fn add(&mut self, way: Way, mut state: State, at: impl Into<At>) {
        let at = at.into();
        let tried = std::mem::take(&mut state.tried);
        let both = |(first, both): &mut (At, BTreeSet<Place>)| {
            // If something's wrong, it's with the one that can do less.
            *first = match tried.len().cmp(&both.len()) {
                Ordering::Less => at,
                Ordering::Equal => at.min(*first),
                Ordering::Greater => *first,
            };
            both.retain(|place| tried.contains(place));
        };
        self.0.entry((way, state)).and_modify(both).or_insert((at, tried));
    }

    fn all(self) -> impl Iterator<Item = (Way, State, At)> {
        self.0.into_iter().map(|((way, state), (at, tried))| (way, State { tried, ..state }, at))
    }
}

/// What's wrong. It's kept for each call, since a call that's been followed isn't followed again.
#[derive(Clone, Default, PartialEq)]
struct Trouble {
    leaks: BTreeMap<(&'static str, Span), (Way, At)>,
    faults: BTreeSet<Fault>,
}

impl Trouble {
    fn leak(&mut self, kind: &'static str, from: Span, way: Way, at: impl Into<At>) {
        let at = at.into();
        let found = self.leaks.entry((kind, from)).or_insert((way.clone(), at));
        if (at.late, &way, at) < (found.1.late, &found.0, found.1) {
            *found = (way, at);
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
    /// The things that somebody deals with somewhere, by where they came from, and each word that does it.
    dealt: BTreeMap<(&'static str, Span), BTreeMap<Span, Dealt>>,
    /// What a `let` took from another name: where, and the name that has it now.
    moved: BTreeMap<Place, (Span, Name)>,
    /// Where nurseries wait for their children.
    braces: BTreeSet<Span>,
    /// The `defer`s and `with`s being followed, each inside the one before.
    after: Vec<After>,
    /// The word that what's being worked out is for.
    saying: Option<Name>,
    /// The names in sight of what's being worked out.
    here: Env<Kind>,
    /// Every name that a `let` has given to what began at one place. It's only sure to be right if there's just one.
    names: BTreeMap<(&'static str, Span), BTreeSet<Name>>,
    /// The children that were given to a name that can change, and that name.
    changing: BTreeMap<Place, Name>,
    /// Somebody else's children that have been waited for.
    waited: BTreeSet<Place>,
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

#[derive(Clone, Copy)]
struct Dealt {
    word: &'static Word,
    in_defer: bool,
    /// How many `defer`s and `with`s it was inside.
    deep: usize,
}

/// How a `defer` or a `with` was got to, and with what.
struct After {
    /// What happened, and where. Nothing has to, for a `defer`.
    when: Option<(&'static str, Span)>,
    state: State,
}

/// What a nursery needs to remember from before it began.
struct Nursery {
    shielded: bool,
    held: BTreeMap<Place, Hold>,
}

impl Check {
    fn program(&mut self, program: &Program) -> Vec<Fault> {
        let env = Env::default().functions(&program.prelude);
        let mut ways = Ways::default();
        for path in self.block(&program.body, &env, &State::default(), &mut ways, None) {
            self.unawaited(&path.kind);
            for place in places(&path.kind).into_iter().filter(|place| place.kind != CHILD) {
                self.trouble.leak(place.kind, place.at, Way::Ended, place.at);
            }
            ways.add(Way::Ended, path.state, program.body.span);
        }
        self.all_in(&ways);
        let trouble = std::mem::take(&mut self.trouble);
        let mut faults: Vec<Fault> = trouble.faults.into_iter().collect();
        let refused = !faults.is_empty();
        for ((kind, from), (way, At { span, .. })) in trouble.leaks {
            if refused && self.unwaited.contains(kind) {
                continue; // It's been told to wait, and that's all that's wrong.
            }
            let name = self.only_name(kind, from);
            let put_away = words::how_to_put_away(kind, name.as_deref().unwrap_or(kind));
            faults.push(match way {
                Way::Stopped => Fault::new(span, format!("If it's stopped here, nobody says {put_away}.")).from(from),
                Way::Failed if self.braces.contains(&span) => {
                    Fault::new(span, format!("If a child goes wrong here, nobody says {put_away}.")).from(from)
                }
                Way::Failed if self.dealt.contains_key(&(kind, from)) => {
                    Fault::new(span, format!("If this goes wrong, nobody says {put_away}.")).from(from)
                }
                Way::Ended if self.dealt.contains_key(&(kind, from)) => {
                    Fault::new(from, format!("It can get to the end, and nobody's said {put_away}."))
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
        again
            .or_insert_with(|| {
                if **name == *FLOW { env.flowing(kind) } else { env.fixed(name, kind.unwrap_or(Kind::Plain)) }
            })
            .clone()
    }

    fn fault(&mut self, span: Span, message: impl Into<String>) {
        self.trouble.faults.insert(Fault::new(span, message));
    }

    /// At the end of a task, nothing may still be out.
    fn all_in(&mut self, ways: &Ways) {
        for ((way, state), (at, _)) in &ways.0 {
            for (kind, from) in &state.out {
                self.trouble.leak(kind, *from, way.clone(), *at);
            }
        }
    }

    fn block(
        &mut self,
        block: &Block,
        env: &Env<Kind>,
        state: &State,
        ways: &mut Ways,
        nursery: Option<&Nursery>,
    ) -> Vec<Path> {
        let mut inside = Ways::default();
        let paths = self.rest(block, 0, env, BTreeSet::from([state.clone()]), &mut inside, nursery);
        let mut left = BTreeSet::new();
        for mut path in paths {
            if nursery.is_some() && path.kind == Kind::Err {
                inside.add(Way::Failed, path.state, last(block));
                continue;
            }
            self.forget(state, &mut path.state, &mut path.kind, &Way::Ended, block.span.into());
            left.insert(Path { env: env.clone(), ..path });
        }
        for (mut way, mut after, at) in inside.all() {
            let what = way.clone();
            let carried = match &mut way {
                Way::Broke(kind) | Way::Returned(kind) => kind,
                _ => &mut Kind::Plain,
            };
            self.forget(state, &mut after, carried, &what, at);
            ways.add(way, after, at);
        }
        left.into_iter().collect()
    }

    /// The names of a block end with it, so what they held has to have been dealt with, unless it's carried out.
    fn forget(&mut self, before: &State, after: &mut State, carried: &mut Kind, way: &Way, at: At) {
        let owed: Vec<Place> = places(carried).into_iter().cloned().collect();
        let keeps = |place: &Place| before.held.contains_key(place) || owed.contains(place);
        for (place, hold) in set_aside(after, keeps).held {
            if place.kind == CHILD {
                let any = Place { copy: ANY, ..place.clone() };
                rename_child(after, &place, &any);
            } else if hold != Hold::Gone {
                self.trouble.leak(place.kind, place.at, way.clone(), at);
            } else if leans_on(carried).contains(&place)
                && let Kind::Function(known) = std::mem::replace(carried, Kind::Plain)
            {
                let thing = self.thing(&place);
                let message = format!("This needs {thing}, which is gone by the time anyone can use this.");
                self.trouble.faults.insert(Fault::new(known.function.span, message).from(place.at));
            }
        }
    }

    /// From this statement to the end of its block, from every state it could be got to in.
    fn rest(
        &mut self,
        block: &Block,
        at: usize,
        env: &Env<Kind>,
        states: BTreeSet<State>,
        ways: &mut Ways,
        nursery: Option<&Nursery>,
    ) -> Vec<Path> {
        let mut paths: BTreeSet<Path> =
            states.into_iter().map(|state| Path { kind: Kind::Plain, state, env: env.clone() }).collect();
        for (at, statement) in block.statements.iter().enumerate().skip(at) {
            paths = match &statement.does {
                Does::Fns(functions) => {
                    paths.into_iter().map(|path| Path { env: self.knowing(functions, &path.env), ..path }).collect()
                }
                Does::Defer(_) | Does::With(_) => {
                    let mut around: BTreeMap<Env<Kind>, BTreeSet<State>> = BTreeMap::new();
                    for path in paths {
                        around.entry(path.env).or_default().insert(path.state);
                    }
                    let under = around
                        .into_iter()
                        .flat_map(|(env, states)| self.around(block, at, &env, states, ways, nursery));
                    return under.collect();
                }
                Does::Let { value, .. } | Does::Set { value, .. } | Does::Expr(value) => {
                    let shielded = self.shielded;
                    self.shielded &= nursery.is_none();
                    let mut here = Ways::default();
                    let last = at + 1 == block.statements.len();
                    let after = self.statement(&statement.does, value, last, paths, &mut here);
                    self.shielded = shielded;
                    self.leaving(here, block.brace(), ways, nursery);
                    self.not_too_many(merged(after), statement.span)
                }
            };
        }
        self.joined(paths, block.brace(), ways, nursery)
    }

    /// A `defer` or a `with` is around everything after it.
    fn around(
        &mut self,
        block: &Block,
        at: usize,
        env: &Env<Kind>,
        states: BTreeSet<State>,
        ways: &mut Ways,
        nursery: Option<&Nursery>,
    ) -> Vec<Path> {
        let mut inside = Ways::default();
        let mut paths = self.rest(block, at + 1, env, states, &mut inside, nursery);
        let with = match &block.statements[at].does {
            Does::With(with) => with,
            Does::Defer(body) => {
                let mut after = Vec::new();
                for path in paths {
                    for (state, wrong) in self.tidy(body, env, &path.state, None) {
                        match wrong {
                            Some(at) => ways.add(Way::Failed, state, at),
                            None => after.push(Path { state, ..path.clone() }),
                        }
                    }
                }
                for (way, left, at) in inside.all() {
                    for (state, wrong) in self.tidy(body, env, &left, None) {
                        match wrong {
                            Some(wrong) => ways.add(Way::Failed, state, wrong),
                            None => ways.add(way.clone(), state, at),
                        }
                    }
                }
                return after;
            }
            _ => unreachable!("only a `defer` or a `with` is around anything"),
        };
        let catches_errors = matches!(with.catches, Catches::Error(_));
        if catches_errors {
            for path in paths.extract_if(.., |path| path.kind == Kind::Err) {
                inside.add(Way::Failed, path.state, last(block));
            }
        }
        for (way, left, at) in inside.all() {
            let way = if catches_errors { way.thrown() } else { way };
            match (&with.catches, &way) {
                (Catches::Error(name), Way::Failed) => {
                    let env = self.naming(env, name, Some(Kind::Plain));
                    let child = self.braces.contains(&at.span);
                    let when = if child { "If a child goes wrong here" } else { "If this goes wrong" };
                    self.after.push(After { when: Some((when, at.span)), state: left.clone() });
                    paths.extend(self.block(&with.body, &env, &left, ways, None));
                    self.after.pop();
                }
                (Catches::Cancel, Way::Stopped) => {
                    for (state, wrong) in self.tidy(&with.body, env, &left, Some(("If it's stopped here", at.span))) {
                        match wrong {
                            Some(wrong) => ways.add(Way::Failed, state, wrong),
                            None => ways.add(Way::Stopped, state, at),
                        }
                    }
                }
                _ => ways.add(way, left, at),
            }
        }
        paths
    }

    fn knowing(&mut self, functions: &Rc<Vec<Rc<Function>>>, env: &Env<Kind>) -> Env<Kind> {
        let again = self.neighbours.entry((env.clone(), Rc::as_ptr(functions)));
        again.or_insert_with(|| env.functions(functions)).clone()
    }

    fn statement(
        &mut self,
        does: &Does,
        value: &Rc<Expr>,
        last: bool,
        from: BTreeSet<Path>,
        ways: &mut Ways,
    ) -> BTreeSet<Path> {
        self.saying = None;
        if last && matches!(does, Does::Expr(_)) {
            return from.iter().flat_map(|path| self.expr(value, &path.env, &path.state, ways)).collect();
        }
        let drops = matches!(does, Does::Expr(_));
        let mut paths: Vec<Path> =
            from.iter().flat_map(|path| self.touch(value, &path.env, &path.state, ways, drops)).collect();
        // What only might be true or false isn't known to be.
        let unsure: BTreeSet<Env<Kind>> =
            paths.iter().filter(|path| path.kind == Kind::Plain).map(|path| path.env.clone()).collect();
        for path in &mut paths {
            self.here = path.env.clone();
            let mut kind = std::mem::replace(&mut path.kind, Kind::Plain);
            match does {
                Does::Let { name, mutable: false, .. } => {
                    // Naming what already has a name moves it, so the old name is no use now.
                    if let (Kind::Held(place), Tree::Name(_)) = (&kind, &value.kind) {
                        let moved = fresh(&path.state, place.kind, place.at);
                        if let Some(hold) = path.state.held.insert(place.clone(), Hold::Gone) {
                            path.state.held.insert(moved.clone(), hold);
                        }
                        if path.state.tried.remove(place) {
                            path.state.tried.insert(moved.clone());
                        }
                        self.moved.insert(place.clone(), (value.span, name.clone()));
                        kind = Kind::Held(moved);
                    } else if kind == Kind::Truth && unsure.contains(&path.env) {
                        kind = Kind::Plain;
                    }
                    self.named(&kind, name);
                    path.env = self.naming(&path.env, name, Some(kind));
                }
                Does::Let { name, .. } => {
                    self.changes(&kind, name);
                    self.plain(&kind, value.span);
                    path.env = self.naming(&path.env, name, Some(Kind::Plain));
                }
                Does::Set { name, .. } => {
                    self.changes(&kind, name);
                    self.plain(&kind, value.span);
                }
                _ => self.unawaited(&kind),
            }
        }
        paths.into_iter().collect()
    }

    /// Getting to the end of a nursery means waiting for its children, and any of them could go wrong.
    fn joined(&mut self, paths: BTreeSet<Path>, span: Span, ways: &mut Ways, nursery: Option<&Nursery>) -> Vec<Path> {
        let Some(nursery) = nursery else { return paths.into_iter().collect() };
        self.braces.insert(span);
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
        for (mut way, mut state, at) in from.all() {
            if let Some(nursery) = nursery {
                self.braces.insert(end);
                nursery.give_back(&mut state);
                way = way.thrown();
                let late = At { late: true, span: end };
                ways.add(Way::Failed, state.clone(), late);
                if nursery.shielded && way == Way::Stopped {
                    continue;
                }
                if !nursery.shielded {
                    ways.add(Way::Stopped, state.clone(), late);
                }
            }
            ways.add(way, state, at);
        }
    }

    /// Runs a `defer`, or a `with cancel()`. What's out afterwards, and where it went wrong if it did.
    fn tidy(
        &mut self,
        body: &Block,
        env: &Env<Kind>,
        state: &State,
        when: Option<(&'static str, Span)>,
    ) -> Vec<(State, Option<At>)> {
        let shielded = std::mem::replace(&mut self.shielded, true);
        self.after.push(After { when, state: state.clone() });
        let mut ways = Ways::default();
        let paths = self.block(body, env, state, &mut ways, None);
        self.shielded = shielded;
        self.after.pop();
        let mut after = BTreeSet::new();
        for path in paths {
            self.unawaited(&path.kind);
            after.insert((path.state, (path.kind == Kind::Err).then_some(last(body).into())));
        }
        after.extend(ways.all().map(|(_, state, at)| (state, Some(at))));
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
            Tree::Thing(name) => path(
                words::THINGS.iter().find(|thing| ***thing == **name).map_or(Kind::Plain, |thing| Kind::Thing(thing)),
            ),
            Tree::Name(name) => {
                let kind = match env.get(name) {
                    Some(env::Found::Value(kind)) => kind,
                    Some(env::Found::Function(function, env)) => Kind::Function(Known { function, env }),
                    None => Kind::Plain,
                };
                for place in self.touches(&kind) {
                    if gone(state, &place) {
                        match kind {
                            Kind::Held(_) => self.too_late(name, &place, expr.span),
                            _ => self.useless(name, &place, expr.span),
                        }
                        return Vec::new();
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
                let kind = Kind::Function(Known { function: function.clone(), env: env.clone() });
                self.touches(&kind);
                path(kind)
            }
            Tree::Group(block) => self.block(block, env, state, ways, None),
            Tree::Nursery(block) => {
                let nursery = Nursery { shielded: self.shielded, held: state.held.clone() };
                self.block(block, env, state, ways, Some(&nursery))
            }
            Tree::If { cond, then, otherwise } => {
                let mut after = BTreeSet::new();
                for path in self.touch(cond, env, state, ways, false) {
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
                let (child, state) = self.spawn(body, env, state, expr.span);
                vec![Path { kind: Kind::Child(child), state, env: env.clone() }]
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
                        self.saying = if let Some(Kind::Word(name)) = got.first() { Some(name.clone()) } else { None };
                        let mut worked_out = if hands_on {
                            self.expr(part, &env, &state, ways)
                        } else {
                            self.touch(part, &env, &state, ways, false)
                        };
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

    /// Somebody's got hold of this, and so of whatever it leans on.
    fn touches(&mut self, kind: &Kind) -> BTreeSet<Place> {
        let places = leans_on(kind);
        self.touched.extend(places.iter().cloned());
        places
    }

    /// Works something out and touches it, which throws it if it went wrong. If it's only dropped, it can be missing.
    fn touch(&mut self, expr: &Rc<Expr>, env: &Env<Kind>, state: &State, ways: &mut Ways, drops: bool) -> Vec<Path> {
        let mut paths = self.expr(expr, env, state, ways);
        for path in paths.extract_if(.., |path| path.kind == Kind::Err || path.kind == Kind::Missing && !drops) {
            ways.add(Way::Failed, path.state, expr.span);
        }
        paths
    }

    fn go_round(&mut self, body: &Block, env: &Env<Kind>, state: &State, ways: &mut Ways) -> Vec<Path> {
        let mut seen = BTreeSet::from([state.clone()]);
        let mut next = vec![state.clone()];
        let mut after = BTreeSet::new();
        while let Some(state) = next.pop() {
            let mut inside = Ways::default();
            let mut rounds = BTreeSet::new();
            for mut path in self.block(body, env, &state, &mut inside, None) {
                self.unawaited(&path.kind);
                self.forget(&state, &mut path.state, &mut Kind::Plain, &Way::Ended, body.span.into());
                if path.kind == Kind::Err {
                    ways.add(Way::Failed, path.state, body.span);
                } else {
                    rounds.insert(path.state);
                }
            }
            for (way, state, at) in inside.all() {
                match way {
                    Way::Broke(kind) => drop(after.insert(Path { kind, state, env: env.clone() })),
                    Way::Continued => drop(rounds.insert(state)),
                    way => ways.add(way, state, at),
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
    fn spawn(&mut self, body: &Block, env: &Env<Kind>, state: &State, span: Span) -> (Place, State) {
        let (trouble, touched) = (self.trouble.clone(), std::mem::take(&mut self.touched));
        // Its parent's children aren't its own. Saying so now saves following it again just for them.
        let mut given = state.clone();
        for (_, hold) in given.held.iter_mut().filter(|(place, _)| place.kind == CHILD) {
            *hold = lent(hold, &PARENT);
        }
        let mut ways = self.child(body, env, &given);
        let ends: Vec<&State> = ways.0.keys().map(|(_, state)| state).collect();
        let moved = |place: &Place| ends.iter().any(|end| end.held.get(place) == Some(&Hold::Gone));
        let mut theirs = State { tried: state.tried.clone(), ..State::default() };
        for (place, hold) in &given.held {
            let hold = if *hold == Hold::Held && moved(place) { Hold::Held } else { lent(hold, &PARENT) };
            theirs.held.insert(place.clone(), hold);
        }
        theirs.out = state.out.clone();
        theirs.out.retain(|kind, _| ends.iter().all(|end| !end.out.contains_key(kind)));
        if theirs != given {
            self.trouble = trouble;
            ways = self.child(body, env, &theirs);
        }
        self.all_in(&ways);
        for ((way, end), (at, _)) in &ways.0 {
            for (place, _) in end.held.iter().filter(|(_, hold)| **hold != Hold::Gone) {
                if theirs.held.get(place) == Some(&Hold::Held) {
                    self.trouble.leak(place.kind, place.at, way.clone(), *at);
                }
            }
        }
        let mut ours = state.clone();
        ours.out.retain(|kind, _| !theirs.out.contains_key(kind));
        ours.tried.retain(|place| !self.touched.contains(place));
        let child = fresh(state, CHILD, span);
        for (place, hold) in &mut ours.held {
            if theirs.held[place] == Hold::Held {
                *hold = Hold::Gone;
            } else if self.touched.contains(place) {
                *hold = lent(hold, &child);
            }
            // It might have left something with a child of its own, and nobody here can wait for that.
            for end in ways.0.keys().filter_map(|(_, end)| end.held.get(place)) {
                for left in new_children(&theirs.held[place], end) {
                    *hold = lent(hold, &Place { copy: ANY, ..left });
                }
            }
        }
        ours.held.insert(child.clone(), Hold::Held);
        self.touched.extend(touched);
        (child, ours)
    }

    fn child(&mut self, body: &Block, env: &Env<Kind>, state: &State) -> Ways {
        let shielded = std::mem::replace(&mut self.shielded, false);
        let mut ways = Ways::default();
        for path in self.block(body, env, state, &mut ways, None) {
            match &path.kind {
                Kind::Wait(_) | Kind::Together(..) => self.unawaited(&path.kind),
                Kind::Held(place) => {
                    let thing = self.thing(place);
                    self.fault(body.span, format!("A child can't leave {thing} behind when it goes."))
                }
                kind => self.plain(kind, body.span),
            }
            ways.add(Way::Ended, path.state, body.span);
        }
        self.shielded = shielded;
        ways
    }

    fn act(
        &mut self,
        act: &Act,
        span: Span,
        parts: &[Rc<Expr>],
        mut got: Vec<Kind>,
        state: &State,
        env: &Env<Kind>,
        ways: &mut Ways,
    ) -> Vec<Path> {
        self.here = env.clone();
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
            Act::Operate(Operator::Less | Operator::More | Operator::AtMost | Operator::AtLeast) => {
                plain(self, Kind::Truth, true, ways)
            }
            Act::Not => plain(self, Kind::Truth, got[0] != Kind::Truth, ways),
            Act::List(spread) if !spread.contains(&true) && got.iter().any(awaits) => {
                for (at, kind) in got.iter_mut().enumerate().filter(|(_, kind)| !awaits(kind)) {
                    self.plain(kind, part(at));
                    *kind = Kind::Plain;
                }
                vec![path(Kind::List(got))]
            }
            Act::List(spread) => plain(self, Kind::Plain, spread.contains(&true), ways),
            Act::Operate(_) | Act::Negate | Act::Index | Act::Join => plain(self, Kind::Plain, true, ways),
            Act::Try => vec![path(got.remove(0))],
            Act::As(name) => {
                let kind = got.remove(0);
                self.named(&kind, name);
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
                    let word = wait.word();
                    if word.leaves != Leaves::Away && !self.shielded {
                        ways.add(Way::Stopped, state.clone(), span);
                    }
                    let done = self.said(word, wait.held.as_ref(), wait.takes.as_ref(), wait.span, state);
                    done.into_iter().map(|(kind, state)| Path { kind, state, env: env.clone() }).collect()
                }
                Kind::Child(child) => {
                    if !self.shielded {
                        ways.add(Way::Stopped, state.clone(), span);
                    }
                    // It's over, unless there's been a stop. If it's somebody else's child, and this goes wrong, it might
                    // be because everyone's waiting for each other, and then it's still going.
                    let mut over = state.clone();
                    give_back(&mut over, |other| *other != child);
                    let own = state.held.get(&child) == Some(&Hold::Held);
                    if !own {
                        self.waited.insert(child.clone());
                    }
                    let wrong = if own { over.clone() } else { state.clone() };
                    let after = |kind, state| Path { kind, state, env: env.clone() };
                    vec![after(Kind::Err, wrong), after(Kind::Missing, over.clone()), after(Kind::Plain, over)]
                }
                Kind::Together(kinds, rush) => {
                    let after = self.together(&kinds, rush, span, state, ways);
                    after.into_iter().map(|(kind, state)| Path { kind, state, env: env.clone() }).collect()
                }
                kind => {
                    self.plain(&kind, part(0));
                    if !self.shielded {
                        ways.add(Way::Stopped, state.clone(), span);
                    }
                    ways.add(Way::Failed, state.clone(), span);
                    vec![path(Kind::Err), path(Kind::Missing), path(Kind::Plain)]
                }
            },
            Act::Call { flows } => match got.remove(0) {
                Kind::Word(name) => {
                    let after = self.word(&name, *flows, got, span, state, ways);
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

    /// Several at once. Each starts, and what's being put away is put away, whatever happens to the others.
    fn together(
        &mut self,
        kinds: &[Kind],
        rush: Rush,
        span: Span,
        state: &State,
        ways: &mut Ways,
    ) -> Vec<(Kind, State)> {
        let waits = || kinds.iter().filter_map(|kind| if let Kind::Wait(wait) = kind { Some(wait) } else { None });
        let stops =
            !self.shielded && (kinds.len() > waits().count() || waits().any(|wait| wait.word().leaves != Leaves::Away));
        let mut before: Vec<&Wait> = Vec::new();
        let mut done = BTreeSet::from([state.clone()]);
        for wait in waits() {
            let word = wait.word();
            if let Some(kind) = word.gives {
                let on = wait.held.as_ref().map_or(wait.on.into(), |place| self.called(place));
                let help = match rush {
                    Rush::All => format!("If another of these goes wrong, nobody has the {kind} that this gives."),
                    Rush::Race => format!(
                        "If this loses, nobody has the {kind}. To give up after a while, write `{on} {} within(1000) await`.",
                        wait.name
                    ),
                };
                self.fault(wait.span, help);
                continue;
            }
            let busy = |other: &&Wait| wait.held.is_some() && wait.held == other.held && word.clashes(other.word());
            if let (Some(place), Some(_)) = (&wait.held, before.iter().find(|other| busy(other))) {
                let thing = self.thing(place);
                self.fault(wait.span, format!("Something else here might still be using {thing}."));
                continue;
            }
            before.push(wait);
            let mut say = |state| self.said(word, wait.held.as_ref(), wait.takes.as_ref(), wait.span, &state);
            // Any of them can go wrong once this is done, so it makes no odds here whether this did.
            done = done.into_iter().flat_map(&mut say).map(|(_, state)| state).collect();
        }
        let mut after = Vec::new();
        for mut state in done {
            ways.add(Way::Failed, state.clone(), span);
            if stops {
                ways.add(Way::Stopped, state.clone(), span);
            }
            match rush {
                Rush::All => give_back(&mut state, |child| !kinds.contains(&Kind::Child(child.clone()))),
                Rush::Race => after.push((Kind::Missing, state.clone())),
            }
            after.push((Kind::Plain, state));
        }
        after
    }

    fn word(
        &mut self,
        name: &Name,
        flows: bool,
        mut args: Vec<Kind>,
        span: Span,
        state: &State,
        ways: &mut Ways,
    ) -> Vec<(Kind, State)> {
        match (&**name, &args[..]) {
            ("all", [Kind::List(kinds)]) => return vec![(Kind::Together(kinds.clone(), Rush::All), state.clone())],
            ("race", [Kind::List(kinds)]) => return vec![(Kind::Together(kinds.clone(), Rush::Race), state.clone())],
            ("within", [Kind::Wait(wait), most]) => {
                if wait.word().leaves == Leaves::Away {
                    self.fault(span, "What's being put away can't be given up on.");
                }
                self.plain(most, span);
                ways.add(Way::Failed, state.clone(), span);
                return vec![(Kind::Wait(wait.clone()), state.clone())];
            }
            ("cancel", [Kind::Child(_)]) => return vec![(Kind::Plain, state.clone())],
            _ => {}
        }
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
                let called = places(&args[0]).first().map_or(kind.into(), |place| self.called(place));
                self.fault(span, words::cannot(name, kind, &called));
            } else {
                if matters(name) {
                    self.fault(
                        span,
                        format!("I can't tell which thing would `{name}`, so I can't promise it's dealt with."),
                    );
                }
                args.iter().for_each(|kind| self.looked_at(kind, span));
            }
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
            self.fault(span, word.needs(others.len(), flows && word.on.is_empty()));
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
    fn said(
        &mut self,
        word: &'static Word,
        held: Option<&Place>,
        takes: Option<&Place>,
        span: Span,
        state: &State,
    ) -> Vec<(Kind, State)> {
        let mut after = state.clone();
        let in_defer = self.after.last().is_some_and(|after| after.when.is_none());
        let dealt = Dealt { word, in_defer, deep: self.after.len() };
        let (put_away, used) = if word.leaves == Leaves::Away { (held, None) } else { (None, held) };
        for place in takes.into_iter().chain(put_away) {
            let again = after.tried.remove(place);
            match after.held.insert(place.clone(), Hold::Gone) {
                None | Some(Hold::Gone) if !again => self.already(place, span),
                Some(Hold::Lent(children)) => self.still_using(word, &children, place, span, state),
                _ => drop(self.dealt.entry((place.kind, place.at)).or_default().insert(span, dealt)),
            }
        }
        if let Some(place) = used {
            match after.held.get(place) {
                Some(Hold::Lent(children)) if word.alone && children.iter().any(|child| *child != PARENT) => {
                    self.still_using(word, children, place, span, state);
                }
                Some(Hold::Held | Hold::Lent(_)) => {}
                _ => self.already(place, span),
            }
        }
        if word.leaves == Leaves::Away
            && let Some(from) = after.out.remove(word.on)
        {
            self.dealt.entry((word.on, from)).or_default().insert(span, dealt);
        }
        let mut wrong = after.clone();
        wrong.tried.extend(put_away.cloned());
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

    fn call(
        &mut self,
        known: Known,
        mut args: Vec<Kind>,
        span: Span,
        state: &State,
        ways: &mut Ways,
    ) -> Vec<(Kind, State)> {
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
        let mut passed = leans_on(&Kind::Function(known.clone()));
        passed.extend(args.iter().flat_map(leans_on));
        passed.extend(args.iter().flat_map(places).cloned());
        let mut inside = state.clone();
        let aside = set_aside(&mut inside, |place| passed.contains(place));
        let followed = self.follow(Call { known: known.clone(), args, state: inside, shielded: self.shielded }, span);
        // It's the outermost call that's too much.
        self.lost = self.lost.map(|_| span);

        let from_prelude = known.function.span.start >= PRELUDE;
        let here = |at: Span| if from_prelude && at.start >= PRELUDE { span } else { at };
        let here_at = |at: At| At { span: here(at.span), ..at };
        let Trouble { leaks, faults } = followed.trouble;
        for ((kind, from), (way, at)) in leaks {
            self.trouble.leak(kind, here(from), way, here_at(at));
        }
        for fault in faults {
            self.trouble.faults.insert(Fault { span: here(fault.span), from: fault.from.map(here), ..fault });
        }
        let back = |mut kind: Kind, mut after: State| {
            for place in places(&kind).into_iter().cloned().collect::<Vec<_>>() {
                if aside.held.contains_key(&place) {
                    let hold = after.held.remove(&place).unwrap_or(Hold::Gone);
                    let mut all = after.clone();
                    all.held.extend(aside.held.clone());
                    let new = fresh(&all, place.kind, place.at);
                    after.held.insert(new.clone(), hold);
                    if after.tried.remove(&place) {
                        after.tried.insert(new.clone());
                    }
                    rename_child(&mut after, &place, &new);
                    rename(&mut kind, &place, &new);
                }
            }
            after.held.extend(aside.held.clone());
            after.tried.extend(aside.tried.clone());
            (kind, after)
        };
        for (way, after, at) in followed.ways.all() {
            ways.add(way, back(Kind::Plain, after).1, here_at(at));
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
        // It might be used when the child it remembers is long gone, and another has been taken for it.
        let mut env = call.known.env.clone();
        for name in &function.captures {
            if let Some(env::Found::Value(kind @ (Kind::Child(_) | Kind::List(_) | Kind::Together(..)))) = env.get(name)
            {
                env = self.naming(&env, name, Some(any_child(kind)));
            }
        }
        let mut env = self.naming(&env, &FLOW.into(), flowing);
        for (param, kind) in function.params.iter().zip(args) {
            env = self.naming(&env, param, Some(kind));
        }
        let mut inside = Ways::default();
        let paths = self.block(&function.body, &env, &call.state, &mut inside, None);
        let mut followed =
            Followed { paths: paths.into_iter().map(|path| (path.kind, path.state)).collect(), ..Followed::default() };
        for (way, state, at) in inside.all() {
            match way {
                Way::Returned(kind) => drop(followed.paths.insert((kind, state))),
                way => followed.ways.add(way, state, at),
            }
        }
        followed.trouble = std::mem::replace(&mut self.trouble, outside);
        followed
    }

    /// From here on the check loses sight of this, so there can't be anything to deal with in it.
    fn plain(&mut self, kind: &Kind, span: Span) {
        match kind {
            Kind::Plain | Kind::Truth | Kind::Err | Kind::Missing | Kind::Child(_) => {}
            Kind::List(kinds) | Kind::Together(kinds, _) => kinds.iter().for_each(|kind| self.plain(kind, span)),
            Kind::Thing(thing) => self.fault(span, format!("I'd lose sight of the {thing} in here.")),
            Kind::Held(place) => {
                let thing = capital(&self.thing(place));
                let message = format!("{thing} has to be dealt with, so I can't lose sight of it in here.");
                self.trouble.faults.insert(Fault::new(span, message).from(place.at));
            }
            Kind::Word(name) => {
                if matters(name) {
                    self.fault(span, format!("I'd lose sight of what `{name}` does in here."));
                }
            }
            Kind::Wait(wait) => {
                let word = wait.word();
                if word.leaves != Leaves::Nothing || word.gives.is_some() || !places(kind).is_empty() {
                    let on = wait.held.as_ref().map_or(wait.on.into(), |place| self.called(place));
                    self.fault(
                        span,
                        format!("I'd lose sight of `{on} {}` in here. Give it its own `await`.", wait.name),
                    );
                }
            }
            Kind::Function(known) => {
                if let Some(place) = leans_on(kind).first() {
                    let thing = self.thing(place);
                    let message = format!("This needs {thing}, so I can't lose sight of it in here.");
                    self.trouble.faults.insert(Fault::new(span, message).from(place.at));
                    return;
                }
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

    /// This names what's already been dealt with. In a `defer` or a `with`, it can be some other line that's to blame.
    fn too_late(&mut self, name: &Name, place: &Place, at: Span) {
        if let Some((from, to)) = self.moved.get(place) {
            let message = format!("`{name}` has already been moved to `{to}`.");
            self.trouble.faults.insert(Fault::new(at, message).from(*from));
            return;
        }
        let words = self.dealt.get(&(place.kind, place.at)).cloned().unwrap_or_default();
        let others: Vec<(Span, Dealt)> = words.into_iter().filter(|(from, _)| from.to(at) != *from).collect();
        let nearest = |to: Span| others.iter().rfind(|(from, _)| *from < to).or(others.first());
        let after = self.after.iter().enumerate().find(|(_, after)| gone(&after.state, place));
        let later = others.last().filter(|(from, _)| *from > at);
        let fault = match (after.map(|(outside, after)| (outside, after.when)), later) {
            (Some((outside, Some((when, span)))), _) => {
                let this = self.saying.as_ref().map_or("this".into(), |word| format!("`{name} {word}`"));
                let why = match nearest(span) {
                    Some((_, Dealt { in_defer: true, deep, .. })) if *deep > outside => {
                        format!("a `defer` deals with `{name}` first.")
                    }
                    Some((from, Dealt { word, .. })) => {
                        let by = word.shown(place.kind, name);
                        let help = if span.to(*from) == span {
                            String::new() // It's this that uses it up, so there's nothing to keep the `with` from.
                        } else if self.braces.contains(&span) {
                            format!(" Wait until the `nursery` is over, and then `{by}`.")
                        } else {
                            " Put the `with` and what it's for in `( )` that end straight after that.".into()
                        };
                        format!("`{by}` has already dealt with it.{help}")
                    }
                    None => "it's already been dealt with.".into(),
                };
                Fault::new(span, format!("{when}, it's too late for {this}: {why}")).from(at)
            }
            (Some((outside, None)), Some((from, Dealt { word, in_defer, deep }))) => {
                let puts_away =
                    |word: &Name| words::find(place.kind, word).is_some_and(|word| word.leaves == Leaves::Away);
                if !(*in_defer && *deep > outside) {
                    let message = format!("A `defer` deals with `{name}` at the end, so it can't be dealt with here.");
                    Fault::new(*from, message).from(at)
                } else if self.saying.as_ref().is_some_and(puts_away) {
                    Fault::new(at, format!("Another `defer` has already dealt with `{name}`.")).from(*from)
                } else {
                    let by = word.shown(place.kind, name);
                    let message =
                        format!("`defer`s run last to first, so `{by}` comes before this. Put this one after it.");
                    Fault::new(at, message).from(*from)
                }
            }
            _ => {
                let from = nearest(at).map_or(place.at, |(from, _)| *from);
                Fault::new(at, format!("`{name}` has already been dealt with.")).from(from)
            }
        };
        self.trouble.faults.insert(fault);
    }

    fn unawaited(&mut self, kind: &Kind) {
        match kind {
            Kind::Wait(wait) => {
                if wait.word().leaves == Leaves::Away {
                    self.unwaited.insert(wait.on);
                }
                self.fault(wait.span, "This takes a moment, and nobody's waiting for it. It needs an `await`.");
            }
            Kind::List(kinds) | Kind::Together(kinds, _) => kinds.iter().for_each(|kind| self.unawaited(kind)),
            _ => {}
        }
    }

    /// This names what leans on something that's been dealt with.
    fn useless(&mut self, name: &Name, place: &Place, at: Span) {
        let words = self.dealt.get(&(place.kind, place.at)).into_iter().flat_map(BTreeMap::keys).copied();
        let nearest = words.clone().rfind(|from| *from < at).or(words.last()).unwrap_or(place.at);
        let (from, what) = match self.moved.get(place) {
            Some((from, to)) => (*from, format!("moved to `{to}`")),
            None => (nearest, "dealt with".into()),
        };
        let this = if at.start < PRELUDE { format!("`{name}`") } else { "This".into() };
        let thing = self.thing(place);
        let message = format!("{this} needs {thing}, which has already been {what}.");
        self.trouble.faults.insert(Fault::new(at, message).from(from));
    }

    /// A word's been said to what's already gone.
    fn already(&mut self, place: &Place, span: Span) {
        let words = self.dealt.get(&(place.kind, place.at)).into_iter().flat_map(BTreeMap::keys).copied();
        let from = words.clone().rfind(|from| *from < span).or(words.last()).unwrap_or(place.at);
        let message = format!("{} has already been dealt with.", capital(&self.thing(place)));
        self.trouble.faults.insert(Fault::new(span, message).from(from));
    }

    /// What the program calls this, where it's being said, or else the only name it's ever had.
    fn name_of(&self, place: &Place) -> Option<Name> {
        let here = self.here.name_of(|kind| matches!(kind, Kind::Held(it) | Kind::Child(it) if it == place));
        here.or_else(|| self.only_name(place.kind, place.at))
    }

    fn only_name(&self, kind: &'static str, at: Span) -> Option<Name> {
        let names = self.names.get(&(kind, at))?;
        names.first().filter(|_| names.len() == 1).cloned()
    }

    fn called(&self, place: &Place) -> String {
        self.name_of(place).map_or(place.kind.into(), |name| name.to_string())
    }

    fn thing(&self, place: &Place) -> String {
        self.name_of(place).map_or(format!("the {}", place.kind), |name| format!("`{name}`"))
    }

    fn named(&mut self, kind: &Kind, name: &Name) {
        if let Kind::Held(place) | Kind::Child(place) = kind
            && **name != *"_"
        {
            self.names.entry((place.kind, place.at)).or_default().insert(name.clone());
        }
    }

    fn changes(&mut self, kind: &Kind, name: &Name) {
        if let Kind::Child(child) = kind {
            self.changing.insert(child.clone(), name.clone());
        }
    }

    fn still_using(&mut self, word: &Word, children: &BTreeSet<Place>, place: &Place, span: Span, state: &State) {
        let thing = self.thing(place);
        let children: Vec<&Place> = children.iter().filter(|child| **child != PARENT).collect();
        let Some(last) = children.last() else {
            return self.fault(span, format!("This child only borrowed {thing}, so it can't `{}` it.", word.name));
        };
        let said = word.shown(place.kind, &self.called(place));
        // The way here, if it had already been lent by then.
        let lent = |after: &&After| match after.state.held.get(place) {
            Some(Hold::Lent(before)) => children.iter().any(|child| before.contains(child)),
            _ => false,
        };
        let when = self.after.iter().rev().filter(lent).find_map(|after| after.when);
        let in_defer = self.after.last().filter(lent).is_some_and(|after| after.when.is_none());

        // One that nobody can wait for is what most needs saying.
        let lost = children.iter().find(|child| child.copy == ANY);
        let round = lost.is_some_and(|lost| lost.at.to(span) == lost.at);
        let names: BTreeSet<Name> = children.iter().filter_map(|child| self.name_of(child)).collect();
        let who = match lost {
            Some(_) if round => "the child from the last time round".into(),
            None if !names.is_empty() => each(&names, |name| format!("`{name}`")),
            _ => "a child".into(),
        };
        let help = if lost.is_some() {
            let seen = if round { "" } else { "I can't see anything that waits for it first. " };
            format!("{seen}Put whatever started it in a `nursery {{ }}` of its own, which waits for its children.")
        } else if names.is_empty() {
            let (name, first) = match self.changing.get(*last) {
                Some(name) => (
                    name.clone(),
                    format!(
                        "`{name}` can change, so I can't tell that it's this child. Use a `let` without the `mut`."
                    ),
                ),
                None => ("child".into(), "Give the child a name, with `let child = spawn { .. }`.".into()),
            };
            format!("{first} {}", self.how_to_wait(word, &said, &[name].into(), when.is_some(), in_defer))
        } else if children.iter().any(|child| state.held.get(child) != Some(&Hold::Held) && self.waited.contains(child))
        {
            format!("If waiting for {who} goes wrong, only whoever spawned it can be sure that it's over.")
        } else {
            self.how_to_wait(word, &said, &names, when.is_some(), in_defer)
        };
        let fault = match when {
            Some((when, at)) => {
                Fault::new(at, format!("{when}, it's too soon for `{said}`: {who} might still be using it. {help}"))
            }
            None => Fault::new(span, format!("{} might still be using {thing} here. {help}", capital(&who))),
        };
        self.trouble.faults.insert(if round { fault } else { fault.from(lost.unwrap_or(last).at) });
    }

    /// What to write, so that these children are over before this is `said`.
    fn how_to_wait(
        &self,
        word: &Word,
        said: &str,
        children: &BTreeSet<Name>,
        on_the_way_out: bool,
        in_defer: bool,
    ) -> String {
        let defers = each(children, |name| format!("`defer {{ {name} await }}`"));
        let only_way = !words::how_to_put_away(word.on, "").contains(" or ");
        let wait = if word.waits { " await" } else { "" };
        if word.leaves != Leaves::Away || !(in_defer || on_the_way_out || only_way) {
            format!("Wait for it first, with {}.", each(children, |name| format!("`{name} await`")))
        } else if in_defer {
            let go = if children.len() == 1 { "goes" } else { "go" };
            format!("`defer`s run last to first, so {defers} {go} after `defer {{ {said}{wait} }}`.")
        } else {
            format!("Write `defer {{ {said}{wait} }}` and then {defers}.")
        }
    }
}

impl Nursery {
    /// Once the children have gone, what they borrowed is back.
    fn give_back(&self, state: &mut State) {
        for (place, hold) in &mut state.held {
            let before = self.held.get(place);
            returned(hold, |child| matches!(before, Some(Hold::Lent(children)) if children.contains(child)));
        }
    }
}

/// Only these children still have what they borrowed.
fn give_back(state: &mut State, still: impl Fn(&Place) -> bool) {
    state.held.values_mut().for_each(|hold| returned(hold, &still));
}

fn returned(hold: &mut Hold, still: impl Fn(&Place) -> bool) {
    if let Hold::Lent(children) = hold {
        children.retain(|child| still(child));
        if children.is_empty() {
            *hold = Hold::Held;
        }
    }
}

/// It's lent to this child too.
fn lent(hold: &Hold, child: &Place) -> Hold {
    let mut children = match hold {
        Hold::Gone => return Hold::Gone,
        Hold::Held => BTreeSet::new(),
        Hold::Lent(children) => children.clone(),
    };
    children.insert(child.clone());
    Hold::Lent(children)
}

/// Those that have it now, and didn't before.
fn new_children(before: &Hold, now: &Hold) -> Vec<Place> {
    let Hold::Lent(now) = now else { return Vec::new() };
    let had = |child: &&Place| matches!(before, Hold::Lent(before) if before.contains(child));
    now.iter().filter(|child| !had(child)).cloned().collect()
}

fn rename_child(state: &mut State, from: &Place, to: &Place) {
    for hold in state.held.values_mut() {
        if let Hold::Lent(children) = hold
            && children.remove(from)
        {
            children.insert(to.clone());
        }
    }
}

fn each(names: &BTreeSet<Name>, shown: impl Fn(&Name) -> String) -> String {
    names.iter().map(shown).collect::<Vec<_>>().join(" and ")
}

/// As it goes at the start of a sentence.
fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// The last line of a block.
fn last(block: &Block) -> Span {
    block.statements.last().map_or(block.span, |statement| statement.span)
}

/// Has it been dealt with, for good?
fn gone(state: &State, place: &Place) -> bool {
    state.held.get(place) == Some(&Hold::Gone) && !state.tried.contains(place)
}

/// Ways through come to one just as ways out do, in [`Ways::add`].
fn merged(paths: BTreeSet<Path>) -> BTreeSet<Path> {
    let mut all: BTreeMap<Path, BTreeSet<Place>> = BTreeMap::new();
    for mut path in paths {
        let tried = std::mem::take(&mut path.state.tried);
        all.entry(path).and_modify(|both| both.retain(|place| tried.contains(place))).or_insert(tried);
    }
    all.into_iter().map(|(path, tried)| Path { state: State { tried, ..path.state }, ..path }).collect()
}

/// Takes out every place that isn't kept.
fn set_aside(state: &mut State, keeps: impl Fn(&Place) -> bool) -> State {
    let (held, aside) = std::mem::take(&mut state.held).into_iter().partition(|(place, _)| keeps(place));
    let (tried, tried_aside) = std::mem::take(&mut state.tried).into_iter().partition(|place| keeps(place));
    (state.held, state.tried) = (held, tried);
    State { held: aside, tried: tried_aside, ..State::default() }
}

/// The same, but it can't be told which child is which.
fn any_child(kind: Kind) -> Kind {
    match kind {
        Kind::Child(_) => Kind::Plain,
        Kind::List(kinds) => Kind::List(kinds.into_iter().map(any_child).collect()),
        Kind::Together(kinds, rush) => Kind::Together(kinds.into_iter().map(any_child).collect(), rush),
        kind => kind,
    }
}

fn awaits(kind: &Kind) -> bool {
    matches!(kind, Kind::Wait(_) | Kind::Child(_))
}

/// Everything that has to be there still, for this to be any use.
fn leans_on(kind: &Kind) -> BTreeSet<Place> {
    let (mut on, mut seen, mut next) = (BTreeSet::new(), BTreeSet::new(), vec![kind.clone()]);
    while let Some(kind) = next.pop() {
        match kind {
            Kind::Child(_) => {}
            Kind::List(kinds) | Kind::Together(kinds, _) => next.extend(kinds),
            Kind::Function(known) => {
                if !seen.insert(known.clone()) {
                    continue;
                }
                next.extend(known.function.captures.iter().filter_map(|name| match known.env.get(name)? {
                    env::Found::Value(kind) => Some(kind),
                    env::Found::Function(function, env) => Some(Kind::Function(Known { function, env })),
                }));
            }
            kind => on.extend(places(&kind).into_iter().cloned()),
        }
    }
    on
}

/// What this value carries with it: what would have to be dealt with, and any child, so that it's still the same one.
fn places(kind: &Kind) -> Vec<&Place> {
    match kind {
        Kind::Held(place) | Kind::Child(place) => vec![place],
        Kind::List(kinds) | Kind::Together(kinds, _) => kinds.iter().flat_map(places).collect(),
        Kind::Wait(wait) => wait.held.iter().chain(&wait.takes).collect(),
        _ => Vec::new(),
    }
}

fn rename(kind: &mut Kind, from: &Place, to: &Place) {
    let places: Vec<&mut Place> = match kind {
        Kind::Held(place) | Kind::Child(place) => vec![place],
        Kind::List(kinds) | Kind::Together(kinds, _) => {
            return kinds.iter_mut().for_each(|kind| rename(kind, from, to));
        }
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
    let lent = |place: &Place| {
        state.held.values().any(|hold| matches!(hold, Hold::Lent(children) if children.contains(place)))
    };
    while state.held.contains_key(&place) || lent(&place) {
        place.copy += 1;
    }
    place
}

/// Could this word leave something to be dealt with, or use something up?
fn matters(name: &str) -> bool {
    let mut meanings = words::WORDS.iter().filter(|word| word.name == name);
    meanings.any(|word| word.leaves == Leaves::Out || word.gives.is_some() || word.takes.is_some())
}
