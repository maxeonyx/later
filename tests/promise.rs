//! The promise: if the check lets a program start, nothing is left out, whenever it's stopped
//! and whatever goes wrong. And if it's refused, there's a way it would have gone wrong.
//!
//! Programs are made up at random, and each is run with every stop and every failure.

use std::fmt::Write;

use later::world::{Meddling, run};

/// Enough for any program here that ends at all.
const PATIENCE: usize = 400;

/// The same numbers every time, for the same seed.
struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % limit
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

#[derive(Clone, Copy, Default)]
struct Around {
    depth: usize,
    in_loop: bool,
    in_nursery: bool,
    /// This block is the nursery's own.
    its_own: bool,
    in_fn: bool,
}

/// Writes a program down, one statement at a time.
struct Writer {
    dice: Dice,
    text: String,
    /// Each choice the program makes as it runs, and how many ways it can go.
    knobs: Vec<usize>,
    names: usize,
    budget: usize,
    fns: Vec<(String, bool)>,
    /// The functions in sight that lean on something.
    lean: Vec<String>,
}

impl Writer {
    fn line(&mut self, depth: usize, text: &str) {
        writeln!(self.text, "{}{text}", "  ".repeat(depth)).unwrap();
    }

    fn name(&mut self) -> String {
        self.names += 1;
        format!("n{}", self.names)
    }

    fn knob(&mut self, ways: usize) -> String {
        self.knobs.push(ways);
        format!("k{}", self.knobs.len() - 1)
    }

    fn block(&mut self, around: Around, most: usize) {
        let lean = self.lean.len();
        let mut held: Vec<String> = Vec::new();
        let mut out: Vec<&str> = Vec::new();
        for _ in 0..1 + self.dice.below(most) {
            if self.budget == 0 {
                break;
            }
            self.budget -= 1;
            self.statement(around, &mut held, &mut out);
        }
        // Mostly tidy up by hand what has no `defer`.
        for away in held {
            if self.dice.chance(85) {
                self.line(around.depth, &away);
            }
        }
        for thing in out {
            if self.dice.chance(85) {
                self.line(around.depth, away(thing));
            }
        }
        self.lean.truncate(lean);
    }

    fn inside(&mut self, around: Around, most: usize) {
        self.block(Around { depth: around.depth + 1, its_own: false, ..around }, most);
    }

    /// Put away on its last line, and by a handler for each way it might not get that far, like a transaction.
    fn by_hand(&mut self, around: Around) {
        let name = self.name();
        let (gets, uses, last, early) = match self.dice.below(3) {
            0 => ("open(\"x\")", "read", "close", "close"),
            _ => ("db begin-transaction", "execute(\"x\")", "commit await", "rollback await"),
        };
        self.line(around.depth, &format!("let {name} = {gets}"));
        let on_its_own = self.dice.chance(60);
        let inside = if on_its_own { Around { depth: around.depth + 1, its_own: false, ..around } } else { around };
        if on_its_own {
            self.line(around.depth, "(");
        }
        let mut handlers =
            [format!("with cancel() {{ {name} {early} }}"), format!("with error(e) {{ {name} {early}; throw(e) }}")];
        if self.dice.chance(50) {
            handlers.reverse();
        }
        for handler in handlers {
            if self.dice.chance(90) {
                self.line(inside.depth, &handler);
            }
        }
        self.line(inside.depth, &format!("{name} {uses} await"));
        if self.dice.chance(40) {
            self.block(inside, 2);
        }
        self.line(inside.depth, &format!("{name} {last}"));
        if on_its_own {
            self.line(around.depth, ")");
        }
    }

    /// Something to lend, how to use it, and how to put it away.
    fn lends(&mut self, depth: usize) -> (String, String, String) {
        let name = self.name();
        let (gets, uses, away) = [
            ("open(\"x\")", "read await", "close"),
            ("db begin-transaction", "execute(\"x\") await", "rollback await"),
        ][self.dice.below(2)];
        self.line(depth, &format!("let {name} = {gets}"));
        (name.clone(), format!("{name} {uses}"), format!("{name} {away}"))
    }

    /// A child uses something, and once it's been waited for, whoever lent it puts it away.
    fn gets_back(&mut self, around: Around) {
        let Around { depth, .. } = around;
        let (_, uses, away) = self.lends(depth);
        let (reads, child, other) = (self.name(), self.name(), self.name());
        // It might want it on its way out, too.
        let uses = if self.dice.chance(50) { format!("defer {{ {uses} }}; sleep(1) await") } else { uses };
        self.line(depth, &format!("let {reads} = {{ {uses} }}"));
        let spawn = match self.dice.below(6) {
            // The child has a child too, in the same nursery, and could be gone before it.
            0 => format!("spawn {{ lend({reads}) }}"),
            1 => format!("spawn {{ spawn {{ {uses} }} }}"),
            2 | 3 => format!("lend({reads})"),
            _ => format!("spawn {{ {uses} }}"),
        };
        self.line(depth, &format!("let {child} = {spawn}"));
        // A function that spawns could go wrong before the `defer`s are reached.
        if spawn.starts_with("spawn") && self.dice.chance(40) {
            return self.waits_first(depth, &child, &away);
        }
        let waited = match self.dice.below(8) {
            // It's a different child, though it began in the same place.
            0 => {
                self.line(depth, &format!("{child} await"));
                self.line(depth, &format!("let {other} = {spawn}"));
                child
            }
            1 => {
                self.line(depth, &format!("{child} await"));
                self.line(depth, &format!("let {other} = {spawn}"));
                other
            }
            2 => {
                self.line(depth, &spawn);
                child
            }
            3 => format!("[{child}, sleep(1)] all"),
            _ => child,
        };
        self.line(depth, "(");
        match self.dice.below(10) {
            0 => {}
            1 | 2 => self.line(depth + 1, &format!("with cancel() {{ {away} }}")),
            _ => self.line(depth + 1, &format!("with cancel() {{ defer {{ {away} }}; {waited} await }}")),
        }
        if self.dice.chance(90) {
            self.line(depth + 1, &format!("with error(e) {{ {away}; throw(e) }}"));
        }
        if self.dice.chance(90) {
            self.line(depth + 1, &format!("{waited} await"));
        }
        self.line(depth + 1, &away);
        self.line(depth, ")");
    }

    /// The shortest way to wait for a child and then put away what it was lent.
    fn waits_first(&mut self, depth: usize, child: &str, away: &str) {
        self.line(depth, "(");
        self.line(depth + 1, &format!("defer {{ {away} }}"));
        if self.dice.chance(90) {
            self.line(depth + 1, &format!("defer {{ {child} await }}"));
        }
        self.line(depth + 1, "sleep(1) await");
        self.line(depth, ")");
    }

    /// Two children wait for each other, and use the same thing. One of them is told, and goes on.
    fn ring(&mut self, depth: usize) {
        let (_, uses, away) = self.lends(depth);
        let (first, other) = (self.name(), self.name());
        self.line(depth, &format!("defer {{ {away} }}"));
        self.line(depth, &format!("let mut {other} = nil"));
        self.line(depth, "nursery {");
        self.line(depth + 1, &format!("let {first} = spawn {{ {other} await; {uses} }}"));
        self.line(depth + 1, &format!("{other} = spawn {{"));
        self.line(depth + 2, &format!("( with error(e) {{ nil }}; {first} await )"));
        let then = if self.dice.chance(70) { format!("spawn {{ {uses} }}") } else { "sleep(1) await".into() };
        self.line(depth + 2, &then);
        self.line(depth + 1, "}");
        self.line(depth, "}");
    }

    fn statement(&mut self, around: Around, held: &mut Vec<String>, out: &mut Vec<&'static str>) {
        let Around { depth, .. } = around;
        let nested = depth < 5;
        match self.dice.below(52) {
            0..=3 => {
                let thing = ["tap", "fridge", "light"][self.dice.below(3)];
                self.line(
                    depth,
                    if thing == "light" {
                        "light on"
                    } else if thing == "tap" {
                        "tap open"
                    } else {
                        "fridge open"
                    },
                );
                if self.dice.chance(75) {
                    self.line(depth, &format!("defer {{ {} }}", away(thing)));
                } else {
                    out.push(thing);
                }
            }
            4 | 5 => {
                let flame = self.name();
                self.line(depth, &format!("let {flame} = matchbox strike"));
                match self.dice.below(8) {
                    0 | 1 => self.line(depth, &format!("defer {{ {flame} blow-out }}")),
                    2 => {
                        self.line(depth, &format!("ring light({flame})"));
                        self.line(depth, "defer { ring off await }");
                    }
                    3 => {
                        self.line(depth, &format!("ring light({flame})"));
                        out.push("ring");
                    }
                    4 if around.in_nursery => {
                        self.line(depth, "spawn {");
                        if self.dice.chance(80) {
                            self.line(depth + 1, &format!("defer {{ {flame} blow-out }}"));
                            self.inside(Around { depth, in_nursery: true, ..Around::default() }, 2);
                        } else {
                            self.line(depth + 1, "sleep(1) await");
                            self.line(depth + 1, &format!("{flame} blow-out"));
                        }
                        self.line(depth, "}");
                    }
                    5 if self.fns.iter().any(|(_, takes)| *takes) => {
                        let name = self.fns.iter().find(|(_, takes)| *takes).unwrap().0.clone();
                        self.line(depth, &format!("{name}({flame})"));
                    }
                    _ => held.push(format!("{flame} blow-out")),
                }
            }
            6..=8 => self.line(depth, "sleep(1) await"),
            9 => self.line(depth, "kettle fill await"),
            10 => self.line(depth, "throw(\"no\")"),
            11 | 12 if nested => {
                let knob = self.knob(2);
                self.line(depth, &format!("if {knob} == 1 {{"));
                self.inside(around, 3);
                if self.dice.chance(40) {
                    self.line(depth, "} else {");
                    self.inside(around, 3);
                }
                self.line(depth, "}");
            }
            13 if nested => {
                let (count, knob) = (self.name(), self.knob(3));
                self.line(depth, &format!("let mut {count} = 0"));
                self.line(depth, "loop {");
                self.line(depth + 1, &format!("if {count} == {knob} {{ break }}"));
                self.line(depth + 1, &format!("{count} = {count} + 1"));
                self.inside(Around { in_loop: true, ..around }, 3);
                self.line(depth, "}");
            }
            14 | 15 if nested => {
                self.line(depth, "nursery {");
                self.line(depth + 1, "fn lend(f) { spawn { f() } }");
                self.block(Around { depth: depth + 1, in_nursery: true, its_own: true, ..around }, 4);
                // The check takes it that a nursery has to wait, and that a child could go wrong.
                self.line(depth + 1, "spawn { sleep(1) await }");
                self.line(depth, "}");
            }
            16 | 17 if nested && around.in_nursery => {
                self.line(depth, "spawn {");
                self.inside(Around { depth, in_nursery: true, ..Around::default() }, 3);
                self.line(depth, "}");
            }
            18 if nested => {
                self.line(depth, "defer {");
                self.inside(Around { depth, in_nursery: around.in_nursery && !around.its_own, ..Around::default() }, 2);
                self.line(depth, "}");
            }
            19 if nested => {
                let error = self.name();
                self.line(depth, &format!("with error({error}) {{"));
                self.inside(Around { in_nursery: around.in_nursery && !around.its_own, ..around }, 2);
                if self.dice.chance(50) {
                    self.line(depth + 1, &format!("throw({error})"));
                }
                self.line(depth, "}");
            }
            20 if nested => {
                self.line(depth, "with cancel() {");
                self.inside(Around { depth, in_nursery: around.in_nursery && !around.its_own, ..Around::default() }, 2);
                self.line(depth, "}");
            }
            21 if around.in_loop => {
                let leave = if self.dice.chance(50) { "break" } else { "continue" };
                let knob = self.knob(2);
                self.line(depth, &format!("if {knob} == 1 {{ {leave} }}"));
            }
            22 if around.in_fn => {
                let knob = self.knob(2);
                self.line(depth, &format!("if {knob} == 1 {{ return }}"));
            }
            23 if !self.fns.is_empty() => {
                let which = self.dice.below(self.fns.len());
                let (name, takes) = self.fns[which].clone();
                self.line(depth, &if takes { format!("{name}(matchbox strike)") } else { format!("{name}()") });
            }
            24 if nested && around.in_nursery => {
                let name = self.name();
                self.line(depth, &format!("fn {name}() {{"));
                self.inside(Around { depth, in_nursery: true, in_fn: true, ..Around::default() }, 3);
                self.line(depth, "}");
                let call = if self.dice.chance(30) { format!("defer {{ {name}() }}") } else { format!("{name}()") };
                self.line(depth, &call);
            }
            // A function that's been through a list, a function, a group or a child, and then it's called.
            25 | 26 if nested => {
                let name = self.name();
                let (before, after, call) = match self.dice.below(if around.in_nursery { 5 } else { 4 }) {
                    0 => ("{", "}", format!("{name}()")),
                    1 => ("[{", "}].[0]", format!("{name}()")),
                    2 => ("fn() { {", "} }", format!("{name}()()")),
                    3 => ("({", "} as it)", format!("{name}()")),
                    _ => ("spawn { {", "} }", format!("let {name} = {name} await; {name}()")),
                };
                let begins = match self.dice.below(6) {
                    0 => "let mut ",
                    1 => {
                        self.line(depth, &format!("let mut {name} = nil"));
                        ""
                    }
                    _ => "let ",
                };
                self.line(depth, &format!("{begins}{name} = {before} sleep(1) await"));
                self.inside(Around { depth, in_nursery: around.in_nursery, in_fn: true, ..Around::default() }, 3);
                self.line(depth, after);
                self.line(depth, &call);
            }
            27 if nested => {
                let (name, left) = (self.name(), self.name());
                self.line(depth, &format!("fn {name}({left}) {{"));
                self.line(depth + 1, &format!("if {left} == 0 {{ return }}"));
                self.inside(Around { depth, in_nursery: around.in_nursery, in_fn: true, ..Around::default() }, 3);
                self.line(depth + 1, &format!("{name}({left} - 1)"));
                self.line(depth, "}");
                self.line(depth, &format!("{name}(2)"));
            }
            28 if nested && around.in_nursery => {
                let name = self.name();
                self.line(depth, &format!("let {name} = spawn {{"));
                self.inside(Around { depth, in_nursery: true, ..Around::default() }, 3);
                self.line(depth, "}");
                if self.dice.chance(20) {
                    self.line(depth, &format!("{name} cancel"));
                }
                let answer = self.name();
                match self.dice.below(4) {
                    0 => self.line(depth, &format!("defer {{ {name} await }}")),
                    1 => self.line(depth, &format!("let {answer} = {name} await")),
                    _ => self.line(depth, &format!("{name} await")),
                }
            }
            29 | 30 if nested => self.by_hand(around),
            31 => {
                let (name, knob) = (self.name(), self.knob(2));
                self.line(depth, &format!("let {name} = 1 / {knob}"));
            }
            32 | 33 => {
                let (socket, waiting, connection) = (self.name(), self.name(), self.name());
                self.line(depth, &format!("let {socket} = listen(\"x\")"));
                self.line(depth, &format!("defer {{ {socket} shutdown await }}"));
                match self.dice.below(6) {
                    0 => return self.line(depth, &format!("[{socket} accept].[0] await")),
                    1 => {
                        self.line(depth, &format!("let mut {waiting} = nil"));
                        self.line(depth, &format!("{waiting} = {socket} accept"));
                        return self.line(depth, &format!("{waiting} await"));
                    }
                    2 => {
                        self.line(depth, &format!("let {waiting} = {socket} accept"));
                        self.line(depth, &format!("let {connection} = {waiting} await"));
                    }
                    _ => self.line(depth, &format!("let {connection} = {socket} accept await")),
                }
                if self.dice.chance(60) {
                    self.line(depth, &format!("defer {{ {connection} close await }}"));
                } else {
                    held.push(format!("{connection} close await"));
                }
            }
            34 if nested && around.in_nursery => {
                self.line(depth, "[");
                for ms in 1..=2 {
                    self.line(depth + 1, &format!("spawn {{ sleep({ms}) await"));
                    self.inside(Around { depth: depth + 1, in_nursery: true, ..Around::default() }, 2);
                    self.line(depth + 1, "},");
                }
                let which = if self.dice.chance(60) { "race" } else { "all" };
                self.line(depth, &format!("] {which} await"));
            }
            // A child that's still using it.
            35 if around.in_nursery => {
                let file = self.name();
                self.line(depth, &format!("let {file} = open(\"x\")"));
                if self.dice.chance(60) {
                    self.line(depth, &format!("defer {{ {file} close }}"));
                } else {
                    held.push(format!("{file} close"));
                }
                self.line(depth, &format!("spawn {{ sleep(1) await; {file} read await }}"));
            }
            // A child that finishes holding something, perhaps when nobody's listening any more.
            36 if around.in_nursery => {
                let (child, got) = (self.name(), self.name());
                let (gives, away) = [
                    ("open(\"x\")", "close"),
                    ("matchbox strike", "blow-out"),
                    ("db begin-transaction", "rollback await"),
                    ("sleep(1) await; open(\"x\")", "close"),
                ][self.dice.below(4)];
                if self.dice.chance(30) {
                    let both = format!("[spawn {{ {gives} }}, sleep({})] race await", self.dice.below(3));
                    return self.line(depth, &both);
                }
                self.line(depth, &format!("let {child} = spawn {{ {gives} }}"));
                if self.dice.chance(60) {
                    self.line(depth, "sleep(2) await");
                }
                self.line(depth, &format!("let {got} = {child} await"));
                held.push(format!("{got} {away}"));
            }
            // A function that leans on something, and perhaps one that puts it away.
            37..=39 => {
                let (_, uses, away) = self.lends(depth);
                let (lean, done) = (self.name(), self.name());
                self.line(depth, &format!("let {lean} = {{ {uses} }}"));
                match self.dice.below(6) {
                    0 | 1 => held.push(away),
                    2 => {
                        self.line(depth, &format!("fn {done}() {{ {away} }}"));
                        self.line(depth, &format!("defer {{ {done}() }}"));
                    }
                    3 => {
                        self.line(depth, &format!("let {done} = {{ {away} }}"));
                        held.push(format!("{done}()"));
                        if self.dice.chance(10) {
                            self.lean.push(done);
                        }
                    }
                    _ => self.line(depth, &format!("defer {{ {away} }}")),
                }
                self.lean.push(lean);
            }
            40..=43 if !self.lean.is_empty() => {
                let which = self.dice.below(self.lean.len());
                let lean = self.lean[which].clone();
                let how = match self.dice.below(if around.in_nursery { 10 } else { 7 }) {
                    0 => format!("[1, 2] each({{ {lean}() }})"),
                    1 => format!("[1, 2] each({{ let again = {{ {lean}() }}; again() }})"),
                    2 => format!("hand-on({lean})()"),
                    3 => format!("use({lean})"),
                    4 => format!("holding({{ {lean}() }})"),
                    5 => format!("down(2, {lean})"),
                    6 => format!("{lean}()"),
                    7 => format!("lend({lean})"),
                    8 => format!("spawn {{ sleep(1) await; {lean}() }}"),
                    _ => format!("lend({lean}) await"),
                };
                self.line(depth, &how);
            }
            44 | 45 | 50 if around.in_nursery => self.gets_back(around),
            51 if nested => self.ring(depth),
            // Two at once.
            46 | 47 => {
                let two = |dice: &mut Dice| {
                    let one = ["tap close", "fridge close", "ring off", "sleep(1)"][dice.below(4)];
                    let other = ["tap close", "fridge close", "sleep(200)"][dice.below(3)];
                    let how = if dice.chance(70) { "all" } else { "race" };
                    format!("[{one}, {other}] {how} await")
                };
                let two = two(&mut self.dice);
                if self.dice.chance(70) {
                    self.line(depth, &format!("defer {{ {two} }}"));
                    self.line(depth, if self.dice.0 % 2 == 0 { "tap open" } else { "fridge open" });
                } else {
                    out.push("tap");
                    self.line(depth, "tap open");
                    self.line(depth, &two);
                }
            }
            48 => {
                let (_, uses, away) = self.lends(depth);
                let (uses, away) = (uses.replace(" await", ""), away.replace(" await", ""));
                let (one, other) = if self.dice.chance(70) { (&uses, "sleep(1)") } else { (&uses, &*uses) };
                self.line(depth, &format!("[{one}, {other}] all await"));
                if away.ends_with("back") && self.dice.chance(50) {
                    self.line(depth, &format!("[{away}, sleep(1)] all await"));
                } else {
                    held.push(if away.ends_with("back") { format!("{away} await") } else { away });
                }
            }
            // Giving up after a while, or just as it comes.
            49 => {
                let (socket, connection) = (self.name(), self.name());
                let most = format!("{} * 300", self.knob(2));
                self.line(depth, &format!("let {socket} = listen(\"x\")"));
                self.line(depth, &format!("defer {{ {socket} shutdown await }}"));
                self.line(depth, &format!("let {connection} = {socket} accept within({most}) await"));
                if self.dice.chance(60) {
                    self.line(depth, &format!("defer {{ {connection} close await }}"));
                } else {
                    held.push(format!("{connection} close await"));
                }
            }
            _ => self.line(depth, "sleep(1) await"),
        }
    }
}

fn away(thing: &str) -> &'static str {
    match thing {
        "tap" => "tap close await",
        "fridge" => "fridge close await",
        "ring" => "ring off await",
        _ => "light off",
    }
}

/// A program, and how many ways each of its choices can go.
fn make_up(seed: u64) -> (String, Vec<usize>) {
    let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x5eed);
    let budget = 3 + dice.below(12);
    let mut writer =
        Writer { dice, text: String::new(), knobs: Vec::new(), names: 0, budget, fns: Vec::new(), lean: Vec::new() };
    for _ in 0..writer.dice.below(3) {
        let name = format!("f{}", writer.fns.len());
        let takes = writer.dice.chance(40);
        writer.line(0, &format!("fn {name}({}) {{", if takes { "flame" } else { "" }));
        if takes {
            let first = [
                "defer { flame blow-out }",
                "ring light(flame)\n  defer { ring off await }",
                "flame blow-out",
                "sleep(1) await",
            ];
            let which = writer.dice.below(first.len());
            writer.line(1, first[which]);
        }
        writer.block(Around { depth: 1, in_fn: true, ..Around::default() }, 3);
        writer.line(0, "}");
        writer.fns.push((name, takes));
    }
    for borrows in [
        "fn use(f) { f() }",
        "fn hand-on(f) { f }",
        "fn down(n, f) { if n == 0 { return f() }; down(n - 1, f) }",
        "fn holding(f) { let file = open(\"x\"); defer { file close }; f(); file read await }",
    ] {
        writer.line(0, borrows);
    }
    writer.block(Around::default(), 6);
    (writer.text, writer.knobs)
}

/// Every way the choices can go, or the first few.
fn settings(knobs: &[usize]) -> Vec<Vec<usize>> {
    let mut all = vec![Vec::new()];
    for ways in knobs {
        all = all.iter().flat_map(|setting| (0..*ways).map(|way| [&setting[..], &[way]].concat())).take(64).collect();
    }
    all
}

fn with(setting: &[usize], text: &str) -> String {
    let knobs: String = setting.iter().enumerate().map(|(at, way)| format!("let k{at} = {way}\n")).collect();
    knobs + text
}

/// Tries every stop with every failure, until one leaves something out. `also` goes wrong as well, each time.
fn every_way(text: &str, also: Option<usize>, runs: &mut usize) -> Option<String> {
    let program = later::read(text).expect("it's read before");
    let mut left = |meddling: &Meddling| {
        let ran = run(&program, meddling, PATIENCE);
        *runs += 1;
        let forgotten: Vec<&str> =
            ran.world.out.keys().filter(|thing| !ran.world.broken.contains(thing)).map(|(kind, _)| *kind).collect();
        let late: Vec<&str> = ran.world.late.iter().map(|at| &*ran.world.heard[*at].1).collect();
        // Only three people ever call, so tidying that waits for a fourth is still waiting.
        let waiting = ran.quiet
            && ran.end.is_none()
            && ran.world.heard.iter().filter(|(_, said)| said == "socket accept").count() > 3;
        let bad = !late.is_empty() || !waiting && (!forgotten.is_empty() || ran.end.is_none());
        let ended = if ran.end.is_some() { "ended" } else { "never ended" };
        let trouble =
            bad.then(|| format!("{text}\n{meddling:?} left {forgotten:?}, said {late:?} too late, and it {ended}"));
        (ran.moments, ran.world.heard.len(), trouble)
    };
    let (moments, _, trouble) = left(&Meddling::default());
    if trouble.is_some() {
        return trouble;
    }
    for stop in (0..=moments).map(Some).chain([None]) {
        for broken in 0.. {
            // Going wrong early can mean more is said later, so this goes on for as long as there are words.
            let meddling =
                Meddling { stops: stop.into_iter().collect(), breaks: also.into_iter().chain([broken]).collect() };
            let (_, words, trouble) = left(&meddling);
            if trouble.is_some() {
                return trouble;
            }
            if broken >= words {
                break;
            }
        }
    }
    None
}

fn number(name: &str, otherwise: u64) -> u64 {
    std::env::var(name).ok().and_then(|given| given.parse().ok()).unwrap_or(otherwise)
}

/// `SEED=5000 PROGRAMS=100000 cargo test --test promise -- --nocapture` tries others.
#[test]
fn what_starts_leaves_nothing_out_and_what_is_refused_would_have() {
    let from = number("SEED", 0);
    let (mut started, mut refused, mut unexplained, mut runs) = (0, 0, Vec::new(), 0);
    for seed in from..from + number("PROGRAMS", 2000) {
        let (text, knobs) = make_up(seed);
        let texts: Vec<String> = settings(&knobs).iter().map(|setting| with(setting, &text)).collect();
        let program =
            later::read(&texts[0]).unwrap_or_else(|faults| panic!("{}\n{}", texts[0], faults[0].show(&texts[0])));
        let faults = later::check(&program).err().unwrap_or_default();
        let mut witness = texts.iter().find_map(|text| every_way(text, None, &mut runs));
        // A second thing can go wrong while the first is being tidied up.
        let mut again =
            || texts.iter().find_map(|text| (0..30).find_map(|also| every_way(text, Some(also), &mut runs)));
        if witness.is_none() && (!faults.is_empty() || seed % 10 == 0) {
            witness = again();
        }
        if faults.is_empty() {
            assert!(witness.is_none(), "{seed} started, and shouldn't have:\n{}", witness.unwrap());
            started += 1;
            continue;
        }
        refused += 1;
        if witness.is_none() {
            let faults: Vec<String> = faults.iter().map(|fault| fault.show(&texts[0])).collect();
            unexplained.push(format!("{seed} refused, and I can't see why:\n{}{}", texts[0], faults.join("\n")));
        }
    }
    println!("{}", unexplained.join("\n\n"));
    println!("{started} started, {refused} refused, {} for no reason I could find; {runs} runs", unexplained.len());
    // It's allowed to be a little careful: it can't see that a `+` won't overflow, or that a line is never reached.
    assert!(unexplained.len() * 50 <= refused, "that's more than one in fifty");
}

#[test]
fn a_second_stop_changes_nothing() {
    for seed in 0..200 {
        let (text, knobs) = make_up(seed);
        let text = with(&vec![0; knobs.len()], &text);
        let program = later::read(&text).expect("it reads");
        let whole = run(&program, &Meddling::default(), PATIENCE);
        for first in 0..whole.moments {
            let once = run(&program, &Meddling { stops: [first].into(), ..Meddling::default() }, PATIENCE);
            for second in first + 1..once.moments {
                let twice = run(&program, &Meddling { stops: [first, second].into(), ..Meddling::default() }, PATIENCE);
                assert_eq!(once.world.heard, twice.world.heard, "stopped at {first} and {second}:\n{text}");
            }
        }
    }
}
