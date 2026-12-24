//! The words a program can say to the world, and what each one leaves to be dealt with.
//!
//! The world answers them; nothing here says how. The check only needs to know which words
//! put something out, which put it away, and which take a moment.

/// What a word means for whoever has to tidy up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaves {
    /// Nothing changes hands.
    Nothing,
    /// The thing is out now, until a word puts it away.
    Out,
    /// The thing has been dealt with.
    Away,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Word {
    pub on: &'static str,
    pub name: &'static str,
    pub leaves: Leaves,
    /// A kind of thing this uses up, given in brackets.
    pub takes: Option<&'static str>,
    /// How many plain values go in the brackets.
    pub plain: usize,
    /// A new thing, which whoever asked now has to deal with.
    pub gives: Option<&'static str>,
    /// It takes a moment, so it needs an `await`.
    pub waits: bool,
    /// Two of these can't be going on at once with the same thing.
    pub alone: bool,
}

const fn word(on: &'static str, name: &'static str) -> Word {
    Word { on, name, leaves: Leaves::Nothing, takes: None, plain: 0, gives: None, waits: false, alone: false }
}

impl Word {
    const fn out(self) -> Word {
        Word { leaves: Leaves::Out, ..self }
    }
    const fn away(self) -> Word {
        Word { leaves: Leaves::Away, ..self }
    }
    const fn takes(self, kind: &'static str) -> Word {
        Word { takes: Some(kind), ..self }
    }
    const fn plain(self, count: usize) -> Word {
        Word { plain: count, ..self }
    }
    const fn gives(self, kind: &'static str) -> Word {
        Word { gives: Some(kind), ..self }
    }
    const fn waits(self) -> Word {
        Word { waits: true, ..self }
    }
    const fn alone(self) -> Word {
        Word { alone: true, ..self }
    }
}

/// `on` is empty for a word that needs nothing in the world.
pub const WORDS: &[Word] = &[
    word("", "print").plain(1),
    word("", "sleep").plain(1).waits(),
    // A kitchen.
    word("light", "on").out(),
    word("light", "off").away(),
    word("tap", "open").out(),
    word("tap", "close").away().waits(),
    word("fridge", "open").out(),
    word("fridge", "close").away().waits(),
    word("ring", "light").takes("flame").out(),
    word("ring", "off").away().waits(),
    word("matchbox", "strike").gives("flame"),
    word("flame", "blow-out").away(),
    word("kettle", "fill").waits(),
    word("soup", "warm").waits(),
    word("milk", "find").waits(),
    // A server.
    word("", "listen").plain(1).gives("socket"),
    word("socket", "accept").gives("connection").waits(),
    word("socket", "shutdown").away().waits(),
    word("connection", "handle-request").waits().alone(),
    word("connection", "close").away().waits(),
    // A database.
    word("db", "begin-transaction").gives("transaction"),
    word("transaction", "execute").plain(1).waits().alone(),
    word("transaction", "commit").away().waits(),
    word("transaction", "rollback").away().waits(),
    // A file.
    word("", "open").plain(1).gives("file"),
    word("file", "read").waits(),
    word("file", "close").away(),
];

/// The things that are simply there. The rest are given by a word.
pub const THINGS: &[&str] = &["light", "tap", "fridge", "ring", "matchbox", "kettle", "soup", "milk", "db"];

/// The language's own words.
pub const BUILT_IN: &[&str] = &["len", "append", "join", "to-string", "throw", "cancel", "all", "race", "within"];

pub fn find(on: &str, name: &str) -> Option<&'static Word> {
    WORDS.iter().find(|word| word.on == on && word.name == name)
}

pub fn is_word(name: &str) -> bool {
    BUILT_IN.contains(&name) || WORDS.iter().any(|word| word.name == name)
}

impl Word {
    /// As you'd write it, for a thing of this kind with this name.
    pub fn shown(&self, kind: &str, called: &str) -> String {
        let name = |on: &'static str| if on == kind { called.to_string() } else { on.to_string() };
        let takes = self.takes.map(|kind| format!("({})", name(kind))).unwrap_or_default();
        format!("{} {}{takes}", name(self.on), self.name)
    }

    /// Can't this and `other` be going on at once with the same thing?
    pub fn clashes(&self, other: &Word) -> bool {
        self.leaves == Leaves::Away || other.leaves == Leaves::Away || self.alone && other.alone
    }

    /// It's been given this many plain values, and that's not how many it needs.
    pub fn needs(&self, given: usize, flows: bool) -> String {
        let Word { name, plain, .. } = self;
        match flows {
            true => format!("`{name}` needs {plain}, not {given}: what's before it on this line flows in too."),
            false => format!("`{name}` needs {plain} in the brackets, not {given}."),
        }
    }
}

/// Every word that's `wanted` for a thing of this kind, as you'd write it.
fn shown(kind: &str, called: &str, wanted: impl Fn(&Word) -> bool, between: &str) -> String {
    let words = WORDS.iter().filter(|word| wanted(word));
    words.map(|word| format!("`{}`", word.shown(kind, called))).collect::<Vec<_>>().join(between)
}

/// How to put this away, as you'd write it.
pub fn how_to_put_away(kind: &str, called: &str) -> String {
    shown(kind, called, |word| word.on == kind && word.leaves == Leaves::Away || word.takes == Some(kind), " or ")
}

/// It's no use saying `wrong` to this, so here's what is.
pub fn cannot(wrong: &str, kind: &str, called: &str) -> String {
    let it = if called == kind {
        format!("I can't `{wrong}` the {kind}.")
    } else {
        format!("`{called}` is a {kind}, and I can't `{wrong}` that.")
    };
    format!("{it} There's {}.", shown(kind, called, |word| word.on == kind, " and "))
}
