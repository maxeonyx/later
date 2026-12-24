//! Runs a program, one step at a time, and never forgets anything on the way out.
//!
//! The machine only speaks to the world: it says a word, and hears later that it's done.
//! It has no clock. What it does next depends only on the program and on what it's told, so
//! any run can be had again.
//!
//! Every way out of a block goes through [`Machine::leave_block`]: getting to the end, `break`,
//! `return`, something going wrong, and being stopped. That one place is the promise.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::env::{Env, Found};
use crate::fault::Span;
use crate::tree::{Act, Block, Catches, Does, Expr, Function, Kind, Operator, With};
use crate::value::{Closure, End, Failure, Handle, List, Thing, Value, Wait, written};
use crate::words::{self, Leaves, Word};
use crate::{PRELUDE, Program};

/// How deep a task can be when a function comes back round to itself.
const DEEPEST: usize = 50_000;

/// What the machine tells whoever is running it.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A word for the world, which has to answer `id`: at once, unless the word takes a moment.
    Say { id: u32, to: Option<Thing>, word: &'static Word, args: Vec<String>, taking: Option<u32> },
    /// Never mind `id`. Don't do it, and don't answer it. So the world hears this before it does anything else.
    Forget { id: u32 },
    /// This task has got to this statement, or to a nursery's `}`, where it waits for its children.
    At { task: usize, span: Span },
    /// This task is on its way out, and has come back up to this `defer` or `with`.
    Back { task: usize, span: Span },
    /// This task is out of this block.
    Out { task: usize, span: Span },
}

pub struct Machine {
    tasks: BTreeMap<usize, Task>,
    count: usize,
    asked: u32,
    events: Vec<Event>,
    end: Option<End>,
    /// Somebody's been marked as stopped since everyone was last told.
    marked: bool,
}

struct Task {
    frames: Vec<Frame>,
    state: State,
    /// The task and the frame that wait for this one.
    parent: Option<(usize, usize)>,
    stopped: bool,
    handle: Rc<Handle>,
}

enum State {
    Ready(Next),
    Waiting(For),
}

enum For {
    World {
        id: u32,
        /// The `sleep` that it has to come before.
        limit: Option<(u32, i64)>,
        stoppable: bool,
        gives: Option<&'static str>,
        span: Span,
    },
    Task(Rc<Handle>, Span),
    Children,
    /// The next turn of a loop, or of a function that calls itself.
    Turn(Next),
}

/// What a task does next.
enum Next {
    Work(Rc<Expr>, Here),
    Enter(Rc<Block>, Env<Value>),
    Give(Value),
    Leave(Exit),
    Call(Rc<Closure>, Vec<Value>, Span),
}

enum Exit {
    End(Value),
    Broke(Value),
    Continued,
    Returned(Value),
    Failed(Rc<Failure>),
    Stopped,
}

impl Exit {
    /// What went wrong and wasn't touched is thrown when it leaves a nursery, or a `with error(e)`.
    fn thrown(self) -> Exit {
        match self {
            Exit::End(Value::Err(failure)) | Exit::Broke(Value::Err(failure)) | Exit::Returned(Value::Err(failure)) => {
                Exit::Failed(failure)
            }
            exit => exit,
        }
    }
}

/// The names in sight at this point in a block.
type Here = Rc<RefCell<Env<Value>>>;

enum Undo {
    Defer(Rc<Block>, Env<Value>, Span),
    With(Rc<With>, Env<Value>, Span),
}

#[derive(Default)]
struct Children {
    here: usize,
    /// They've all been told to stop.
    stopped: bool,
    failure: Option<Rc<Failure>>,
    /// Everyone's gone, and nobody else can come in.
    closed: bool,
}

impl Children {
    fn failed(&mut self, failure: &Rc<Failure>) {
        self.stopped = true;
        self.failure = Some(self.failure.as_ref().map_or_else(|| failure.clone(), |first| first.and(failure)));
    }
}

enum Frame {
    Block {
        block: Rc<Block>,
        next: usize,
        here: Here,
        undo: Vec<Undo>,
        children: Option<Children>,
        leaving: Option<Exit>,
    },
    /// A `defer` or a `with cancel()`, while `kept` waits its turn. A stop from outside can't get in here.
    Tidying {
        kept: Exit,
    },
    /// A `with error(e)`.
    Handling {
        first: Rc<Failure>,
    },
    Call {
        function: Rc<Function>,
        span: Span,
    },
    Loop {
        body: Rc<Block>,
        here: Here,
    },
    If {
        then: Rc<Block>,
        otherwise: Option<Rc<Block>>,
        here: Here,
        span: Span,
    },
    Act {
        expr: Rc<Expr>,
        got: Vec<Value>,
        here: Here,
    },
    /// `all` or `race`, and what each child came back with.
    Together {
        children: Children,
        first: usize,
        results: Vec<Option<Value>>,
        race: Option<Race>,
        span: Span,
    },
}

/// The tasks in a race. The first to finish stops the rest.
type Race = Vec<usize>;

impl Frame {
    fn children(&mut self) -> Option<&mut Children> {
        match self {
            Frame::Block { children, .. } => children.as_mut(),
            Frame::Together { children, .. } => Some(children),
            _ => None,
        }
    }
}

impl Task {
    fn new(parent: Option<(usize, usize)>, id: usize, next: Next) -> Task {
        let handle = Rc::new(Handle { id, end: RefCell::new(None) });
        Task { frames: Vec::new(), state: State::Ready(next), parent, stopped: false, handle }
    }
}

impl Machine {
    pub fn new(program: &Program) -> Machine {
        let env = Env::default().functions(&program.prelude);
        let root = Task::new(None, 0, Next::Enter(program.body.clone(), env));
        Machine { tasks: BTreeMap::from([(0, root)]), count: 1, asked: 0, events: Vec::new(), end: None, marked: false }
    }

    pub fn end(&self) -> Option<&End> {
        self.end.as_ref()
    }

    /// Goes on until everyone is waiting, and says what happened.
    pub fn go(&mut self) -> Vec<Event> {
        loop {
            while let Some((id, mut task)) = self.take(|state| matches!(state, State::Ready(_))) {
                let handle = task.handle.clone();
                self.run(&mut task);
                if handle.end.borrow().is_none() {
                    self.tasks.insert(id, task);
                }
                // Only now is everyone where they can be found, whoever it was that stopped them.
                if std::mem::take(&mut self.marked) {
                    self.spread();
                }
            }
            if !self.stuck() {
                return std::mem::take(&mut self.events);
            }
        }
    }

    /// If all that anyone's waiting for is each other, nobody will ever come, and one of them is told so. Going from each
    /// to whoever they're waiting for comes round in the end, and the one that's told is in that ring, and waits there
    /// for someone older. There always is one, and whoever waits for a child of their own is never told it's over when it
    /// isn't.
    fn stuck(&mut self) -> bool {
        if self.tasks.values().any(|task| matches!(task.state, State::Waiting(For::World { .. } | For::Turn(_)))) {
            return false;
        }
        let Some(first) = self.tasks.keys().next() else { return false };
        let mut ring = vec![*first];
        loop {
            let id = ring[ring.len() - 1];
            let task = &self.tasks[&id];
            let theirs = |(_, child): &(&usize, &Task)| child.parent == Some((id, task.frames.len() - 1));
            let next = match &task.state {
                State::Waiting(For::Task(handle, _)) => handle.id,
                _ => *self.tasks.iter().find(theirs).expect("it's waiting for a child").0,
            };
            if let Some(round) = ring.iter().position(|id| *id == next) {
                ring.drain(..round);
                break;
            }
            ring.push(next);
        }
        let (id, span) = ring
            .iter()
            .find_map(|id| match &self.tasks[id].state {
                State::Waiting(For::Task(handle, span)) if handle.id <= self.who(*id) => Some((*id, *span)),
                _ => None,
            })
            .expect("a child is younger than its parent, so somebody waits for someone older");
        let task = self.tasks.get_mut(&id).expect("it was found just now");
        task.state = ready(Next::Give(Value::Err(failure(task, span, "Everyone here is waiting for each other."))));
        true
    }

    /// Who's really waiting. Each wait in an `all` or a `race` has a task to itself, for whoever wrote it.
    fn who(&self, id: usize) -> usize {
        match self.tasks[&id].parent {
            Some((up, depth)) if matches!(self.tasks[&up].frames[depth], Frame::Together { .. }) => self.who(up),
            _ => id,
        }
    }

    fn take(&mut self, wanted: impl Fn(&State) -> bool) -> Option<(usize, Task)> {
        let id = *self.tasks.iter().find(|(_, task)| wanted(&task.state))?.0;
        self.tasks.remove_entry(&id)
    }

    /// Is someone between two turns of a loop? They go on at the next [`Machine::turn`].
    pub fn turning(&self) -> bool {
        self.tasks.values().any(|task| matches!(task.state, State::Waiting(For::Turn(_))))
    }

    pub fn turn(&mut self) {
        for task in self.tasks.values_mut() {
            task.state = match std::mem::replace(&mut task.state, State::Waiting(For::Children)) {
                State::Waiting(For::Turn(next)) => State::Ready(next),
                other => other,
            };
        }
    }

    /// The world has done what was asked, or couldn't.
    pub fn answer(&mut self, answered: u32, result: Result<(), String>) {
        let waiting = self.tasks.values_mut().find_map(|task| match task.state {
            State::Waiting(For::World { id, limit, gives, span, .. }) => match limit {
                _ if id == answered => Some((task, gives, span, limit.map(|(sleep, _)| sleep), None)),
                Some((sleep, most)) if sleep == answered => Some((task, gives, span, Some(id), Some(most))),
                _ => None,
            },
            _ => None,
        });
        if let Some((task, gives, span, other, late)) = waiting {
            self.events.extend(other.map(|id| Event::Forget { id }));
            let result = late.map_or(result, |most| Err(format!("This took longer than {most}.")));
            let value = match (result, gives) {
                (Ok(()), Some(kind)) => Value::Thing(Thing { kind, id: answered }),
                (Ok(()), None) => Value::Nil,
                (Err(message), _) => Value::Err(failure(task, span, message)),
            };
            task.state = State::Ready(Next::Give(value));
        }
    }

    /// Asks the whole program to stop. Asking twice is the same as asking once.
    pub fn stop(&mut self) {
        if let Some(root) = self.tasks.get_mut(&0) {
            root.stopped = true;
            self.spread();
        }
    }

    /// Has whoever this task belongs to been told to stop, with no tidying in between?
    fn stopping(&self, task: &Task) -> bool {
        let mut at = task;
        let mut frames = &task.frames[..];
        loop {
            for frame in frames.iter().rev() {
                match frame {
                    Frame::Tidying { .. } => return false,
                    Frame::Block { children: Some(children), .. } | Frame::Together { children, .. }
                        if children.stopped =>
                    {
                        return true;
                    }
                    _ => {}
                }
            }
            if at.stopped {
                return true;
            }
            let Some((parent, depth)) = at.parent else { return false };
            // The one that's running isn't in `tasks`, and it's nobody's parent while it's here.
            let Some(up) = self.tasks.get(&parent) else { return false };
            at = up;
            frames = &up.frames[..=depth];
        }
    }

    /// A stop lands on everyone it reaches who is somewhere a stop can land.
    fn spread(&mut self) {
        let caught: Vec<usize> = self
            .tasks
            .iter()
            .filter(|(_, task)| {
                let stoppable = match &task.state {
                    State::Waiting(For::World { stoppable, .. }) => *stoppable,
                    State::Waiting(For::Task(..) | For::Turn(_)) => true,
                    _ => false,
                };
                stoppable && self.stopping(task)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in caught {
            let task = self.tasks.get_mut(&id).expect("it was found just now");
            if let State::Waiting(For::World { id, limit, .. }) = task.state {
                self.events.push(Event::Forget { id });
                self.events.extend(limit.map(|(id, _)| Event::Forget { id }));
            }
            task.state = State::Ready(Next::Leave(Exit::Stopped));
        }
    }

    fn tell(&mut self, span: Span, event: impl FnOnce(Span) -> Event) {
        if span.start < PRELUDE {
            self.events.push(event(span));
        }
    }

    fn run(&mut self, task: &mut Task) {
        loop {
            let next = match std::mem::replace(&mut task.state, State::Waiting(For::Children)) {
                State::Ready(next) => next,
                waiting => {
                    task.state = waiting;
                    return;
                }
            };
            task.state = match next {
                Next::Work(expr, here) => self.work(task, &expr, &here),
                Next::Enter(block, env) => self.enter(task, block, env, None),
                Next::Give(value) => self.give(task, value),
                Next::Leave(exit) => self.leave(task, exit),
                Next::Call(closure, args, span) => self.call(task, &closure, args, span),
            };
        }
    }

    fn enter(&mut self, task: &mut Task, block: Rc<Block>, env: Env<Value>, children: Option<Children>) -> State {
        let here = Rc::new(RefCell::new(env));
        task.frames.push(Frame::Block { block, next: 0, here, undo: Vec::new(), children, leaving: None });
        self.advance(task)
    }

    /// The next statement of the block on top.
    fn advance(&mut self, task: &mut Task) -> State {
        loop {
            let Some(Frame::Block { block, next, here, undo, .. }) = task.frames.last_mut() else {
                unreachable!("only a block has statements");
            };
            let block = block.clone();
            let Some(statement) = block.statements.get(*next) else {
                return ready(Next::Leave(Exit::End(Value::Nil)));
            };
            *next += 1;
            let env = here.borrow().clone();
            let id = task.handle.id;
            self.tell(statement.span, |span| Event::At { task: id, span });
            match &statement.does {
                Does::Fns(functions) => {
                    here.replace(env.functions(functions));
                }
                Does::Defer(body) => undo.push(Undo::Defer(body.clone(), env, statement.span)),
                Does::With(with) => undo.push(Undo::With(with.clone(), env, statement.span)),
                Does::Let { value, .. } | Does::Set { value, .. } | Does::Expr(value) => {
                    return ready(Next::Work(value.clone(), here.clone()));
                }
            }
        }
    }

    fn work(&mut self, task: &mut Task, expr: &Rc<Expr>, here: &Here) -> State {
        let give = |value| ready(Next::Give(value));
        let env = || here.borrow().clone();
        match &expr.kind {
            Kind::Nil => give(Value::Nil),
            Kind::Bool(value) => give(Value::Bool(*value)),
            Kind::Int(value) => give(Value::Int(*value)),
            Kind::Text(value) => give(Value::Text(value.clone())),
            Kind::Word(name) => give(Value::Word(name.clone())),
            Kind::Thing(name) => {
                let kind = words::THINGS
                    .iter()
                    .find(|thing| ***thing == **name)
                    .expect("the reader only finds things that are there");
                give(Value::Thing(Thing { kind, id: 0 }))
            }
            Kind::Name(name) => match env().get(name) {
                Some(Found::Value(value)) => give(value),
                Some(Found::Function(function, env)) => give(Value::Function(Rc::new(Closure { function, env }))),
                None => fail(task, expr.span, format!("I don't know `{name}`.")),
            },
            Kind::Flow => match env().flow() {
                Some(value) => give(value),
                None => fail(task, expr.span, "Nothing flows into this."),
            },
            Kind::Function(function) => {
                give(Value::Function(Rc::new(Closure { function: function.clone(), env: env() })))
            }
            Kind::Group(block) => self.enter(task, block.clone(), env(), None),
            Kind::Nursery(block) => self.enter(task, block.clone(), env(), Some(Children::default())),
            Kind::If { cond, then, otherwise } => {
                let frame =
                    Frame::If { then: then.clone(), otherwise: otherwise.clone(), here: here.clone(), span: cond.span };
                task.frames.push(frame);
                ready(Next::Work(cond.clone(), here.clone()))
            }
            Kind::Loop(body) => {
                task.frames.push(Frame::Loop { body: body.clone(), here: here.clone() });
                self.enter(task, body.clone(), env(), None)
            }
            Kind::Spawn { body, .. } => self.spawn(task, body, env(), expr.span),
            Kind::Continue => ready(Next::Leave(Exit::Continued)),
            Kind::Act(_, parts) => {
                task.frames.push(Frame::Act { expr: expr.clone(), got: Vec::new(), here: here.clone() });
                match parts.first() {
                    Some(first) => ready(Next::Work(first.clone(), here.clone())),
                    None => self.act(task),
                }
            }
        }
    }

    fn give(&mut self, task: &mut Task, value: Value) -> State {
        // What went wrong is thrown when it's touched. Only what hands a value on, untouched, lets it by.
        let hands_on = match task.frames.last() {
            Some(Frame::Block { block, next, .. }) => {
                *next == block.statements.len() && matches!(block.statements[*next - 1].does, Does::Expr(_))
            }
            Some(Frame::Act { expr, .. }) => matches!(expr.kind, Kind::Act(Act::Break | Act::Return, _)),
            Some(Frame::Call { .. } | Frame::Handling { .. }) | None => true,
            Some(_) => false,
        };
        let drops = match task.frames.last() {
            Some(Frame::Block { block, next, .. }) => matches!(block.statements[*next - 1].does, Does::Expr(_)),
            Some(Frame::Loop { .. } | Frame::Tidying { .. }) => true,
            _ => false,
        };
        match &value {
            Value::Err(failure) if !hands_on => return ready(Next::Leave(Exit::Failed(failure.clone()))),
            Value::Missing(failure) if !hands_on && !drops => return ready(Next::Leave(Exit::Failed(failure.clone()))),
            _ => {}
        }
        match task.frames.last_mut() {
            None => self.finish(task, Exit::End(value)),
            Some(Frame::Block { .. }) if hands_on => ready(Next::Leave(Exit::End(value))),
            Some(Frame::Block { block, next, here, .. }) => {
                let env = here.borrow().clone();
                match &block.statements[*next - 1].does {
                    Does::Let { name, mutable: false, .. } => drop(here.replace(env.fixed(name, value))),
                    Does::Let { name, mutable: true, .. } => drop(here.replace(env.changing(name, value))),
                    Does::Set { name, .. } => env.set(name, value),
                    _ => {}
                }
                self.advance(task)
            }
            Some(Frame::Act { expr, got, here }) => {
                got.push(value);
                let Kind::Act(_, parts) = &expr.kind else { unreachable!("an act has parts") };
                match parts.get(got.len()) {
                    Some(part) => ready(Next::Work(part.clone(), here.clone())),
                    None => self.act(task),
                }
            }
            Some(Frame::Loop { body, here }) => {
                let next = Next::Enter(body.clone(), here.borrow().clone());
                self.turn_round(task, next)
            }
            Some(_) => match task.frames.pop() {
                Some(Frame::Tidying { kept }) => ready(Next::Leave(kept)),
                Some(Frame::Handling { .. }) => ready(Next::Leave(Exit::End(value))),
                Some(Frame::If { then, otherwise, here, span }) => {
                    let block = match value {
                        Value::Bool(true) => Some(then),
                        Value::Bool(false) => otherwise,
                        other => {
                            return fail(
                                task,
                                span,
                                format!("`if` needs true or false, and this is {}.", other.sort()),
                            );
                        }
                    };
                    match block {
                        Some(block) => self.enter(task, block, here.borrow().clone(), None),
                        None => ready(Next::Give(Value::Nil)),
                    }
                }
                _ => ready(Next::Give(value)),
            },
        }
    }

    /// Going round again is somewhere a stop can land.
    fn turn_round(&self, task: &Task, next: Next) -> State {
        if self.stopping(task) { ready(Next::Leave(Exit::Stopped)) } else { State::Waiting(For::Turn(next)) }
    }

    fn leave(&mut self, task: &mut Task, exit: Exit) -> State {
        match task.frames.last() {
            None => return self.finish(task, exit),
            Some(Frame::Block { .. }) => return self.leave_block(task, exit),
            _ => {}
        }
        match (task.frames.pop(), exit) {
            (Some(Frame::Tidying { kept }), Exit::Failed(failure)) => ready(Next::Leave(match kept.thrown() {
                Exit::Failed(first) => Exit::Failed(first.and(&failure)),
                _ => Exit::Failed(failure),
            })),
            (Some(Frame::Tidying { kept }), _) => ready(Next::Leave(kept)),
            (Some(Frame::Handling { first }), Exit::Failed(failure)) => {
                ready(Next::Leave(Exit::Failed(first.and(&failure))))
            }
            (Some(Frame::Call { .. }), Exit::Returned(value)) => ready(Next::Give(value)),
            (Some(Frame::Loop { .. }), Exit::Broke(value)) => ready(Next::Give(value)),
            (Some(Frame::Loop { body, here }), Exit::Continued) => {
                let next = Next::Enter(body.clone(), here.borrow().clone());
                task.frames.push(Frame::Loop { body, here });
                self.turn_round(task, next)
            }
            (_, exit) => ready(Next::Leave(exit)),
        }
    }

    /// The only way out of a block: its children first, and then everything it put off, last to first.
    fn leave_block(&mut self, task: &mut Task, mut exit: Exit) -> State {
        let id = task.handle.id;
        if let Some(Frame::Block { block, children: Some(children), leaving, .. }) = task.frames.last_mut() {
            exit = exit.thrown();
            if !children.closed {
                match &exit {
                    Exit::Failed(failure) => children.failed(failure),
                    Exit::Stopped => children.stopped = true,
                    _ => {}
                }
                if children.here > 0 {
                    self.marked |= children.stopped;
                    *leaving = Some(exit);
                    self.tell(block.brace(), |span| Event::At { task: id, span });
                    return State::Waiting(For::Children);
                }
                children.closed = true;
                let failure = children.failure.clone();
                children.stopped = false;
                exit = match (failure, exit) {
                    (Some(failure), _) => Exit::Failed(failure),
                    (None, _) if self.stopping(task) => Exit::Stopped,
                    (None, exit) => exit,
                };
            }
        }
        loop {
            let Some(Frame::Block { undo, block, .. }) = task.frames.last_mut() else {
                unreachable!("only called with a block on top");
            };
            match (undo.pop(), exit) {
                (None, left) => {
                    let span = block.span;
                    task.frames.pop();
                    self.tell(span, |span| Event::Out { task: id, span });
                    return ready(match left {
                        Exit::End(value) => Next::Give(value),
                        left => Next::Leave(left),
                    });
                }
                (Some(Undo::Defer(body, env, span)), kept) => {
                    task.frames.push(Frame::Tidying { kept });
                    self.tell(span, |span| Event::Back { task: id, span });
                    return ready(Next::Enter(body, env));
                }
                (Some(Undo::With(with, env, span)), left) => {
                    let left = if let Catches::Error(_) = with.catches { left.thrown() } else { left };
                    let (frame, env) = match (&with.catches, left) {
                        (Catches::Error(name), Exit::Failed(first)) => {
                            let env = env.fixed(name, Value::Failure(first.clone()));
                            (Frame::Handling { first }, env)
                        }
                        (Catches::Cancel, Exit::Stopped) => (Frame::Tidying { kept: Exit::Stopped }, env),
                        (_, missed) => {
                            exit = missed;
                            continue;
                        }
                    };
                    task.frames.push(frame);
                    self.tell(span, |span| Event::Back { task: id, span });
                    return ready(Next::Enter(with.body.clone(), env));
                }
            }
        }
    }

    fn finish(&mut self, task: &mut Task, exit: Exit) -> State {
        let end = match exit {
            Exit::Failed(failure) | Exit::End(Value::Err(failure)) => End::Failed(failure),
            Exit::End(value) => End::Done(value),
            _ => End::Stopped,
        };
        *task.handle.end.borrow_mut() = Some(end.clone());
        let id = task.handle.id;
        for other in self.tasks.values_mut() {
            if let State::Waiting(For::Task(handle, span)) = &other.state
                && handle.id == id
            {
                other.state = after(other, *span, &end);
            }
        }
        let Some((parent, depth)) = task.parent else {
            self.end = Some(end);
            return State::Waiting(For::Children);
        };
        let parent = self.tasks.get_mut(&parent).expect("a parent never leaves before its children");
        let frame = &mut parent.frames[depth];
        let children = frame.children().expect("a parent has children");
        children.here -= 1;
        if let End::Failed(failure) = &end {
            children.failed(failure);
        }
        let mut losers = Race::new();
        if let (Frame::Together { children, first, results, race, .. }, End::Done(value)) = (frame, end) {
            // The first of a race stops the others. Any of them that finishes anyway is too late.
            if race.is_none() || results.iter().all(Option::is_none) {
                results[id - *first] = Some(value);
            }
            children.stopped |= race.is_some();
            losers = race.as_mut().map(std::mem::take).unwrap_or_default();
        }
        for loser in losers {
            if let Some(loser) = self.tasks.get_mut(&loser) {
                loser.stopped = true;
            }
        }
        self.join(task.parent);
        self.marked = true;
        State::Waiting(For::Children)
    }

    /// If that was the last child of someone who's waiting to go, they go.
    fn join(&mut self, parent: Option<(usize, usize)>) {
        let Some((parent, depth)) = parent else { return };
        let task = self.tasks.get_mut(&parent).expect("a parent never leaves before its children");
        let last = depth + 1 == task.frames.len();
        if !last || !matches!(task.state, State::Waiting(For::Children)) {
            return;
        }
        match &mut task.frames[depth] {
            Frame::Block { children: Some(children), leaving, .. } if children.here == 0 => {
                if let Some(exit) = leaving.take() {
                    task.state = State::Ready(Next::Leave(exit));
                }
            }
            Frame::Together { children, .. } if children.here == 0 => {
                let Some(Frame::Together { children, results, race, span, .. }) = task.frames.pop() else { return };
                let winner = results.iter().flatten().next().cloned();
                let next = match (children.failure, winner) {
                    (Some(failure), _) => Next::Leave(Exit::Failed(failure)),
                    (None, Some(winner)) if race.is_some() => Next::Give(winner),
                    _ if results.iter().any(Option::is_none) => Next::Leave(Exit::Stopped),
                    _ => match List::new(results.into_iter().flatten().collect()) {
                        Ok(list) => Next::Give(Value::List(Rc::new(list))),
                        Err(message) => Next::Leave(Exit::Failed(failure(task, span, message))),
                    },
                };
                task.state = State::Ready(next);
            }
            _ => {}
        }
    }

    fn spawn(&mut self, task: &mut Task, body: &Rc<Block>, env: Env<Value>, span: Span) -> State {
        let nearest =
            |frames: &[Frame]| frames.iter().rposition(|frame| matches!(frame, Frame::Block { children: Some(_), .. }));
        let id = self.count;
        let mut found = nearest(&task.frames).map(|depth| (task.handle.id, depth));
        let mut up = task.parent;
        while let (None, Some((parent, depth))) = (found, up) {
            let above = self.tasks.get(&parent).expect("a parent never leaves before its children");
            found = nearest(&above.frames[..=depth]).map(|depth| (parent, depth));
            up = above.parent;
        }
        let Some((parent, depth)) = found else {
            return fail(task, span, "There's no nursery open here. `spawn` goes inside a `nursery { }`.");
        };
        let frames = match self.tasks.get_mut(&parent) {
            Some(above) => &mut above.frames,
            None => &mut task.frames,
        };
        let children = frames[depth].children().expect("it was found by its children");
        if children.closed {
            return fail(task, span, "This nursery's children have all gone, so it's shut.");
        }
        children.here += 1;
        self.count += 1;
        let child = Task::new(Some((parent, depth)), id, Next::Enter(body.clone(), env));
        let handle = child.handle.clone();
        self.tasks.insert(id, child);
        ready(Next::Give(Value::Task(handle)))
    }

    /// Everything the act on top needs is there.
    fn act(&mut self, task: &mut Task) -> State {
        let Some(Frame::Act { expr, mut got, here }) = task.frames.pop() else { unreachable!("an act is on top") };
        let Kind::Act(act, _) = &expr.kind else { unreachable!("an act is on top") };
        let span = expr.span;
        let give = |value| ready(Next::Give(value));
        match act {
            Act::Call { .. } => {
                let to = got.remove(0);
                self.apply(task, to, got, span)
            }
            Act::Operate(operator) => match operate(*operator, &got[0], &got[1]) {
                Ok(value) => give(value),
                Err(message) => fail(task, span, message),
            },
            Act::Not => match got[0] {
                Value::Bool(value) => give(Value::Bool(!value)),
                ref other => fail(task, span, format!("`not` needs true or false, and this is {}.", other.sort())),
            },
            Act::Negate => match got[0] {
                Value::Int(value) if value != i64::MIN => give(Value::Int(-value)),
                ref other => fail(task, span, format!("I can't take {} away from 0.", other.sort())),
            },
            Act::Index => {
                let (count, Value::Int(at)) = (count(&got[0]), &got[1]) else {
                    return fail(task, span, format!("I can't look up {} in {}.", got[1].sort(), got[0].sort()));
                };
                let Some(count) = count else {
                    return fail(task, span, format!("I can't look inside {}.", got[0].sort()));
                };
                let from_end = if *at < 0 { count as i64 } else { 0 };
                let found = at.checked_add(from_end).and_then(|at| usize::try_from(at).ok());
                let value = found.and_then(|at| match &got[0] {
                    Value::List(list) => list.items.get(at).cloned(),
                    Value::Text(text) => text.chars().nth(at).map(|letter| Value::Text(letter.to_string().into())),
                    _ => None,
                });
                match value {
                    Some(Value::Missing(failure)) => ready(Next::Leave(Exit::Failed(failure))),
                    Some(value) => give(value),
                    None => fail(task, span, format!("There's no {at} in {} of {count}.", got[0].sort())),
                }
            }
            Act::List(spread) => {
                let mut items = Vec::new();
                for (value, spread) in got.into_iter().zip(spread) {
                    match value {
                        Value::List(inner) if *spread => items.extend(inner.items.iter().cloned()),
                        other if *spread => {
                            return fail(task, span, format!("`...` needs a list, and this is {}.", other.sort()));
                        }
                        value => items.push(value),
                    }
                }
                match List::new(items) {
                    Ok(list) => give(Value::List(Rc::new(list))),
                    Err(message) => fail(task, span, message),
                }
            }
            Act::Join => match written(&got) {
                Ok(text) => give(Value::Text(text.into())),
                Err(message) => fail(task, span, message),
            },
            Act::Try => give(got.remove(0)),
            Act::As(name) => {
                let value = got.remove(0);
                let env = here.borrow().fixed(name, value.clone());
                here.replace(env);
                give(value)
            }
            Act::Break => ready(Next::Leave(Exit::Broke(got.remove(0)))),
            Act::Return => ready(Next::Leave(Exit::Returned(got.remove(0)))),
            Act::Await => self.wait(task, &got[0], span),
        }
    }

    fn wait(&mut self, task: &mut Task, value: &Value, span: Span) -> State {
        // What puts something away is started, and finishes, whether or not there's been a stop.
        let stopping = !puts_away(value) && self.stopping(task);
        match value {
            Value::Wait(_) | Value::Task(_) if stopping => ready(Next::Leave(Exit::Stopped)),
            Value::Wait(wait) => match &**wait {
                Wait::World { word, to, args, within, span } => {
                    self.say(task, word, *to, args, *span, !puts_away(value), *within)
                }
                Wait::All(list) if list.items.is_empty() => ready(Next::Give(Value::List(list.clone()))),
                Wait::Race(list) if list.items.is_empty() => fail(task, span, "Nobody's in this race."),
                Wait::All(list) => self.together(task, &list.items, false, span),
                Wait::Race(list) => self.together(task, &list.items, true, span),
            },
            Value::Task(handle) => {
                let end = handle.end.borrow().clone();
                match end {
                    Some(end) => after(task, span, &end),
                    None => State::Waiting(For::Task(handle.clone(), span)),
                }
            }
            other => fail(task, span, format!("There's nothing to wait for here: this is {}.", other.sort())),
        }
    }

    fn together(&mut self, task: &mut Task, items: &[Value], race: bool, span: Span) -> State {
        let depth = task.frames.len();
        let children = Children { here: items.len(), ..Children::default() };
        let tasks = || {
            items
                .iter()
                .filter_map(|item| if let Value::Task(handle) = item { Some(handle.id) } else { None })
                .collect()
        };
        let race = race.then(tasks);
        task.frames.push(Frame::Together { children, first: self.count, results: vec![None; items.len()], race, span });
        for item in items.iter() {
            let await_it =
                Rc::new(Expr { span, kind: Kind::Act(Act::Await, vec![Rc::new(Expr { span, kind: Kind::Nil })]) });
            let mut child = Task::new(Some((task.handle.id, depth)), self.count, Next::Give(item.clone()));
            child.frames.push(Frame::Act { expr: await_it, got: Vec::new(), here: Here::default() });
            self.tasks.insert(self.count, child);
            self.count += 1;
        }
        State::Waiting(For::Children)
    }

    fn say(
        &mut self,
        task: &Task,
        word: &'static Word,
        to: Option<Thing>,
        args: &[Value],
        span: Span,
        stoppable: bool,
        within: Option<i64>,
    ) -> State {
        let restless = |arg: &&Value| word.name == "sleep" && !matches!(arg, Value::Int(0..));
        let said = match args.iter().find(restless) {
            Some(time) => written([time]).and_then(|time| Err(format!("I can't sleep for {time}."))),
            None => args.iter().map(|arg| written([arg])).collect(),
        };
        // This goes wrong just as it would if the world had heard it, and couldn't.
        let said = match said {
            Ok(said) => said,
            Err(message) => return ready(Next::Give(Value::Err(failure(task, span, message)))),
        };
        self.asked += 1;
        let id = self.asked;
        let taking = args.iter().find_map(|arg| match arg {
            Value::Thing(thing) if word.takes == Some(thing.kind) => Some(thing.id),
            _ => None,
        });
        self.events.push(Event::Say { id, to, word, args: said, taking });
        let limit = within.map(|most| {
            self.asked += 1;
            let sleep = words::find("", "sleep").expect("it's there");
            self.events.push(Event::Say {
                id: self.asked,
                to: None,
                word: sleep,
                args: vec![most.to_string()],
                taking: None,
            });
            (self.asked, most)
        });
        State::Waiting(For::World { id, limit, stoppable, gives: word.gives, span })
    }

    fn apply(&mut self, task: &mut Task, to: Value, mut args: Vec<Value>, span: Span) -> State {
        match to {
            Value::Function(closure) => {
                let next = Next::Call(closure.clone(), args, span);
                if closure.function.goes_round { self.turn_round(task, next) } else { ready(next) }
            }
            Value::Word(name) if &*name == "throw" && matches!(args[..], [Value::Text(_)]) => {
                fail(task, span, args[0].to_string())
            }
            Value::Word(name) if words::BUILT_IN.contains(&&*name) => match built_in(&name, &mut args) {
                Ok(Built::Value(value)) => ready(Next::Give(value)),
                Ok(Built::Throw(first)) => ready(Next::Leave(Exit::Failed(first))),
                Ok(Built::Cancel(handle)) => {
                    if handle.id == task.handle.id {
                        task.stopped = true;
                    } else if let Some(other) = self.tasks.get_mut(&handle.id) {
                        other.stopped = true;
                    }
                    self.marked = true;
                    ready(Next::Give(Value::Nil))
                }
                Err(message) => fail(task, span, message),
            },
            Value::Word(name) => {
                let to = match args.first() {
                    Some(Value::Thing(thing)) if words::find(thing.kind, &name).is_some() => Some(*thing),
                    _ => None,
                };
                let Some(word) = words::find(to.map_or("", |thing| thing.kind), &name) else {
                    let what = args.first().map_or("nothing".into(), Value::sort);
                    return fail(task, span, format!("I can't `{name}` {what}."));
                };
                if to.is_some() {
                    args.remove(0);
                }
                let wanted = usize::from(word.takes.is_some()) + word.plain;
                let fits = match (word.takes, args.first()) {
                    (Some(kind), Some(Value::Thing(thing))) => thing.kind == kind,
                    (Some(_), _) => false,
                    (None, _) => true,
                };
                if args.len() != wanted || !fits {
                    let help = match word.takes {
                        Some(kind) => format!("`{name}` needs a {kind}."),
                        None => word.needs(args.len(), false),
                    };
                    return fail(task, span, help);
                }
                if word.waits {
                    ready(Next::Give(Value::Wait(Rc::new(Wait::World { word, to, args, within: None, span }))))
                } else {
                    self.say(task, word, to, &args, span, false, None)
                }
            }
            other => fail(task, span, format!("I can't use {} as a function.", other.sort())),
        }
    }

    /// A call that comes round, and is the last thing a function does, takes its place. So going round this way never gets
    /// deeper. A function that's come round some other way takes no turn, so it has to get deeper and stop.
    fn make_way(&mut self, task: &mut Task) {
        let finished = |frame: &&Frame| match frame {
            Frame::Block { block, next, undo, children: None, .. } => {
                *next == block.statements.len()
                    && undo.is_empty()
                    && matches!(block.statements[*next - 1].does, Does::Expr(_))
            }
            _ => false,
        };
        let blocks = task.frames.iter().rev().take_while(finished).count();
        let under = task.frames.len() - blocks;
        if blocks == 0 || !matches!(task.frames[..under].last(), Some(Frame::Call { .. })) {
            return;
        }
        while task.frames.len() >= under {
            if let Some(Frame::Block { block, .. }) = task.frames.pop() {
                let id = task.handle.id;
                self.tell(block.span, |span| Event::Out { task: id, span });
            }
        }
    }

    fn call(&mut self, task: &mut Task, closure: &Closure, mut args: Vec<Value>, span: Span) -> State {
        let params = &closure.function.params;
        let flowing = if args.len() == params.len() + 1 { Some(args.remove(0)) } else { None };
        if args.len() != params.len() {
            let name = closure.function.name.as_deref().unwrap_or("This function");
            return fail(task, span, format!("{name} needs {} in the brackets, not {}.", params.len(), args.len()));
        }
        // Anything else here is only as deep as the program's text, so whatever this put off can still be done.
        let again =
            |frame: &Frame| matches!(frame, Frame::Call { function, .. } if Rc::ptr_eq(function, &closure.function));
        if task.frames.len() > DEEPEST && task.frames.iter().any(again) {
            return fail(task, span, "This goes too deep.");
        }
        let mut env = closure.env.flowing(flowing);
        for (param, value) in params.iter().zip(args) {
            env = env.fixed(param, value);
        }
        if closure.function.goes_round {
            self.make_way(task);
        }
        task.frames.push(Frame::Call { function: closure.function.clone(), span });
        self.enter(task, closure.function.body.clone(), env, None)
    }
}

fn ready(next: Next) -> State {
    State::Ready(next)
}

fn fail(task: &Task, span: Span, message: impl Into<String>) -> State {
    ready(Next::Leave(Exit::Failed(failure(task, span, message))))
}

fn failure(task: &Task, span: Span, message: impl Into<String>) -> Rc<Failure> {
    Rc::new(Failure { message: message.into(), span: outside(&task.frames, span), also: Vec::new() })
}

/// Where in the program's own text this is: inside `map`, it's where `map` was called.
fn outside(frames: &[Frame], span: Span) -> Span {
    if span.start < PRELUDE {
        return span;
    }
    let calls = frames.iter().rev().filter_map(|frame| match frame {
        Frame::Call { span, .. } if span.start < PRELUDE => Some(*span),
        _ => None,
    });
    calls.into_iter().next().unwrap_or(span)
}

/// What whoever waited for a child gets.
fn after(task: &Task, span: Span, end: &End) -> State {
    ready(Next::Give(match end {
        End::Done(value) => value.clone(),
        End::Stopped => {
            Value::Missing(failure(task, span, "This child was stopped, so there's nothing for it to give."))
        }
        End::Failed(failure) => Value::Err(failure.clone()),
    }))
}

fn puts_away(value: &Value) -> bool {
    match value {
        Value::Wait(wait) => match &**wait {
            Wait::World { word, .. } => word.leaves == Leaves::Away,
            Wait::All(list) | Wait::Race(list) => list.items.iter().any(puts_away),
        },
        _ => false,
    }
}

enum Built {
    Value(Value),
    Throw(Rc<Failure>),
    Cancel(Rc<Handle>),
}

/// How many things a list has in it, or letters some text has.
fn count(value: &Value) -> Option<usize> {
    match value {
        Value::List(list) => Some(list.items.len()),
        Value::Text(text) => Some(text.chars().count()),
        _ => None,
    }
}

fn built_in(name: &str, args: &mut Vec<Value>) -> Result<Built, String> {
    let value = match (name, &args[..]) {
        ("len", [value]) if count(value).is_some() => Value::Int(count(value).unwrap_or(0) as i64),
        ("append", [Value::List(_), _]) => {
            let item = args.pop().expect("there are two");
            let Some(Value::List(list)) = args.pop() else { unreachable!("it was a list just now") };
            Value::List(Rc::new(Rc::unwrap_or_clone(list).append(item)?))
        }
        ("join", [Value::List(list), Value::Text(between)]) => {
            let between = Value::Text(between.clone());
            Value::Text(written(list.items.iter().flat_map(|item| [&between, item]).skip(1))?.into())
        }
        ("to-string", [value]) => Value::Text(written([value])?.into()),
        ("all", [Value::List(list)]) => Value::Wait(Rc::new(Wait::All(list.clone()))),
        ("race", [Value::List(list)]) => Value::Wait(Rc::new(Wait::Race(list.clone()))),
        ("within", [Value::Wait(wait), Value::Int(most @ 0..)]) => {
            let mut wait = Wait::clone(wait);
            match &mut wait {
                Wait::World { word, within, .. } if word.leaves != Leaves::Away => {
                    *within = Some(within.map_or(*most, |before| before.min(*most)));
                }
                _ => {
                    return Err(
                        "I can only give up on a word that takes a moment, and doesn't put anything away.".into()
                    );
                }
            }
            Value::Wait(Rc::new(wait))
        }
        ("cancel", [Value::Task(handle)]) => return Ok(Built::Cancel(handle.clone())),
        ("throw", [Value::Failure(failure)]) => return Ok(Built::Throw(failure.clone())),
        _ => {
            let what: Vec<String> = args.iter().map(Value::sort).collect();
            let what = if what.is_empty() { "nothing".to_string() } else { what.join(" and ") };
            return Err(format!("I can't `{name}` {what}."));
        }
    };
    Ok(Built::Value(value))
}

fn operate(operator: Operator, left: &Value, right: &Value) -> Result<Value, String> {
    use Operator::*;
    let value = match (operator, left, right) {
        (Equal, left, right) => return Ok(Value::Bool(left.same(right))),
        (Unequal, left, right) => return Ok(Value::Bool(!left.same(right))),
        (Add, Value::Text(_), Value::Text(_)) => return written([left, right]).map(|text| Value::Text(text.into())),
        (Add, Value::Text(_), _) | (Add, _, Value::Text(_)) => {
            return Err("Only text adds to text. A number goes inside it, like `\"{5} cups\"`.".into());
        }
        (_, Value::Int(left), Value::Int(right)) => match operator {
            Less => return Ok(Value::Bool(left < right)),
            More => return Ok(Value::Bool(left > right)),
            AtMost => return Ok(Value::Bool(left <= right)),
            AtLeast => return Ok(Value::Bool(left >= right)),
            Add => left.checked_add(*right),
            Subtract => left.checked_sub(*right),
            Multiply => left.checked_mul(*right),
            Divide | Remainder if *right == 0 => return Err("I can't divide by 0.".into()),
            Divide => left.checked_div(*right),
            _ => left.checked_rem(*right),
        },
        _ => return Err(format!("I can't do this with {} and {}.", left.sort(), right.sort())),
    };
    value.map(Value::Int).ok_or_else(|| "The number got too big for me.".into())
}
