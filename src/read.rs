//! Text to a tree. Names are settled here too, so nothing is looked up that isn't there.

use std::collections::BTreeSet;
use std::rc::Rc;

use crate::fault::{Fault, Span};
use crate::tree::{Act, Block, Catches, Does, Expr, Function, Kind, Name, Operator, Statement, With};
use crate::words::{THINGS, cannot, is_word};

/// Deeper than anyone writes by hand, and shallow enough for a browser's stack.
const DEEPEST: usize = 150;
/// Each of these in a block is around everything after it.
const MOST_AROUND: usize = 100;
const TOO_DEEP: &str = "This is nested too deep for me.";

const KEYWORDS: &[&str] = &[
    "let", "mut", "fn", "if", "else", "loop", "break", "continue", "return", "defer", "with", "nursery", "spawn",
    "await", "as", "and", "or", "not", "true", "false", "nil",
];
/// In the vision, and not in what runs yet.
const NOT_YET: &[&str] = &["effect", "match", "while", "handle", "type", "import", "export", "resume", "symbol"];
const STARTS: &[&str] =
    &["let", "fn", "defer", "with", "nursery", "spawn", "if", "loop", "break", "continue", "return"];

#[derive(Clone, Debug, PartialEq)]
enum What {
    Int(i64),
    Text(Vec<Piece>),
    Word(Name),
    Sign(&'static str),
    End,
}

#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Text(String),
    Hole(Vec<Token>),
}

#[derive(Clone, Debug, PartialEq)]
struct Token {
    what: What,
    span: Span,
    new_line: bool,
    spaced: bool,
}

/// The longest first, so `==` isn't read as `=` twice.
const SIGNS: &[&str] = &[
    "...", "==", "!=", "<=", ">=", ".[", "+", "-", "*", "/", "%", "<", ">", "=", "?", ".", ",", ";", ":", "(", ")",
    "[", "]", "{", "}",
];

/// What people's fingers write from other languages, and what it is here.
const HABITS: &[(&str, &str)] = &[
    ("//", "A comment starts with `#`."),
    ("/*", "A comment starts with `#`."),
    ("&&", "Write `and` for this."),
    ("||", "Write `or` for this."),
    ("|", "There's no `|` here. Things flow by themselves: `5 double`."),
    ("!", "Write `not` for this."),
    ("===", "Write `==` for this."),
    ("=>", "A function is `{ + 1 }`, or `fn(x) { x + 1 }`."),
    ("+=", "Write it out: `x = x + 1`."),
    ("-=", "Write it out: `x = x - 1`."),
    ("++", "Write it out: `x = x + 1`."),
    ("'", STRAIGHT),
    ("`", STRAIGHT),
    ("“", STRAIGHT),
    ("”", STRAIGHT),
    ("for", "There's no `for`. A list can go to `each`, and `loop` goes round until a `break`."),
    ("function", "Write `fn` for this."),
    ("def", "Write `fn` for this."),
    ("const", "Write `let` for this."),
    ("var", "Write `let` for this, or `let mut` if it changes."),
    ("try", "There's no `try`. `with error(e) { .. }` catches what goes wrong after it."),
    ("null", "Write `nil` for this."),
];
const SPACED: &str = "A minus sign needs a space on each side.";
const STRAIGHT: &str = "Text goes between straight quotes, like `\"this\"`.";

struct Letters<'a> {
    text: &'a str,
    at: usize,
    /// Where this text starts in all the program's text.
    base: usize,
    /// How many `{` in some text this is inside.
    deep: usize,
}

impl Letters<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn take(&mut self, wanted: impl Fn(char) -> bool) -> &str {
        let from = self.at;
        let rest = self.rest();
        self.at += rest.find(|letter| !wanted(letter)).unwrap_or(rest.len());
        &self.text[from..self.at]
    }

    fn sign(&self) -> Option<&'static str> {
        SIGNS.iter().copied().find(|sign| self.rest().starts_with(sign))
    }

    /// A sign from somewhere else, unless it's the start of one that's ours.
    fn habit(&self) -> Option<&'static (&'static str, &'static str)> {
        let ours = self.sign().map_or(0, str::len);
        HABITS.iter().find(|(sign, _)| sign.len() > ours && self.rest().starts_with(sign))
    }

    fn span(&self, from: usize) -> Span {
        Span { start: self.base + from, end: self.base + self.at }
    }

    fn comment(&mut self) -> Result<(), Fault> {
        let from = self.at;
        let hashes = self.take(|letter| letter == '#').len();
        if !self.rest().starts_with('*') {
            self.take(|letter| letter != '\n');
            return Ok(());
        }
        let mut deep = 1;
        self.at += 1;
        let (open, close) = (format!("{}*", "#".repeat(hashes)), format!("*{}", "#".repeat(hashes)));
        while deep > 0 {
            if self.rest().starts_with(&close) {
                deep -= 1;
                self.at += close.len();
            } else if self.rest().starts_with(&open) {
                deep += 1;
                self.at += open.len();
            } else {
                match self.rest().chars().next() {
                    Some(letter) => self.at += letter.len_utf8(),
                    None => return Err(Fault::new(self.span(from), "This comment never ends.")),
                }
            }
        }
        Ok(())
    }

    fn text(&mut self) -> Result<What, Fault> {
        let from = self.at;
        self.at += 1;
        if self.deep > DEEPEST {
            return Err(Fault::new(self.span(from), TOO_DEEP));
        }
        let mut pieces = Vec::new();
        let mut plain = String::new();
        loop {
            let Some(letter) = self.rest().chars().next() else {
                return Err(Fault::new(self.span(from), "This text never ends. It needs another `\"`."));
            };
            let here = self.at;
            self.at += letter.len_utf8();
            match letter {
                '"' => break,
                '\\' => {
                    let escaped = self.rest().chars().next();
                    self.at += escaped.map_or(0, char::len_utf8);
                    match escaped {
                        Some('n') => plain.push('\n'),
                        Some('t') => plain.push('\t'),
                        Some(letter @ ('"' | '\\' | '{' | '}')) => plain.push(letter),
                        _ => {
                            return Err(Fault::new(
                                self.span(here),
                                "I don't know this escape. There are \\n \\t \\\" \\\\ \\{ and \\}.",
                            ));
                        }
                    }
                }
                '{' => {
                    if !plain.is_empty() {
                        pieces.push(Piece::Text(std::mem::take(&mut plain)));
                    }
                    self.deep += 1;
                    let hole = self.tokens(true)?;
                    self.deep -= 1;
                    if let [Token { what: What::End, .. }] = hole[..] {
                        return Err(Fault::new(
                            self.span(here),
                            "There's nothing in this. To write the signs themselves, use `\\{` and `\\}`.",
                        ));
                    }
                    pieces.push(Piece::Hole(hole));
                }
                _ => plain.push(letter),
            }
        }
        if !plain.is_empty() {
            pieces.push(Piece::Text(plain));
        }
        Ok(What::Text(pieces))
    }

    /// In a hole in some text, this stops at the hole's own `}`.
    fn tokens(&mut self, hole: bool) -> Result<Vec<Token>, Fault> {
        let mut tokens = Vec::new();
        let mut deep = 0;
        loop {
            let gap = self.at;
            loop {
                // Some editors start a file with a mark that nobody can see.
                self.take(|letter| letter.is_whitespace() || letter == '\u{feff}');
                if !self.rest().starts_with('#') {
                    break;
                }
                self.comment()?;
            }
            let new_line = self.text[gap..self.at].contains('\n');
            let spaced = self.at > gap || gap == 0;
            let from = self.at;
            let Some(letter) = self.rest().chars().next() else {
                if hole {
                    return Err(Fault::new(self.span(from), "This `{` in some text never ends."));
                }
                tokens.push(Token { what: What::End, span: self.span(from), new_line, spaced });
                return Ok(tokens);
            };
            let negative = letter == '-' && self.rest()[1..].starts_with(|next: char| next.is_ascii_digit());
            let what = if letter.is_ascii_digit() || negative {
                self.at += 1;
                let from = self.at - 1;
                self.take(|letter| letter.is_ascii_digit());
                if self.rest().starts_with('.') && self.rest()[1..].starts_with(|next: char| next.is_ascii_digit()) {
                    return Err(Fault::new(self.span(from), "There are only whole numbers here."));
                }
                let digits = &self.text[from..self.at];
                let number = digits.parse();
                match number {
                    Ok(number) => What::Int(number),
                    Err(_) => return Err(Fault::new(self.span(from), "This number is too big for me.")),
                }
            } else if letter == '"' {
                self.text()?
            } else if letter.is_alphabetic() || letter == '_' {
                let mut end = 0;
                let rest = self.rest();
                for (at, letter) in rest.char_indices() {
                    let joins = letter == '-' && rest[at + 1..].starts_with(|next: char| next.is_alphanumeric());
                    if !(letter.is_alphanumeric() || letter == '_' || joins || is_mark(letter)) {
                        break;
                    }
                    end = at + letter.len_utf8();
                }
                let word = Name::from(&rest[..end]);
                self.at += end;
                What::Word(word)
            } else if let Some((habit, help)) = self.habit() {
                self.at += habit.len();
                return Err(Fault::new(self.span(from), *help));
            } else if let Some(sign) = self.sign() {
                if hole && deep == 0 && sign == "}" {
                    tokens.push(Token { what: What::End, span: self.span(from), new_line, spaced });
                    self.at += 1;
                    return Ok(tokens);
                }
                deep += i32::from(sign == "{") - i32::from(sign == "}");
                self.at += sign.len();
                What::Sign(sign)
            } else {
                self.at += letter.len_utf8();
                return Err(Fault::new(self.span(from), "I can't read this."));
            };
            tokens.push(Token { what, span: self.span(from), new_line, spaced });
        }
    }
}

/// An accent, or part of a letter that's written with more than one. `escape_debug` is all of `std` that knows.
fn is_mark(letter: char) -> bool {
    !letter.is_ascii() && !letter.is_whitespace() && letter.escape_debug().len() > 1
}

#[derive(Clone, Copy, PartialEq)]
enum Is {
    Function,
    Fixed,
    /// It wasn't started with a `let`: it's a function's parameter, or it's after an `as`.
    Given,
    Changing,
}

/// Where in the program we are, for the words that only mean something in some places.
#[derive(Clone, Copy, Default)]
struct Inside {
    function: bool,
    looped: bool,
    nursery: Nursery,
    /// `defer`, `with cancel` or `spawn`, which nothing can jump out of.
    walled: Option<&'static str>,
}

/// Where a child would go from here.
#[derive(Clone, Copy, Default, PartialEq)]
enum Nursery {
    #[default]
    None,
    /// Straight into this block, which is the nursery's own.
    Own,
    /// Into one that's open for as long as this is running.
    Around,
    /// Into one that was around when this function was written. It could be shut by the time it's called.
    Perhaps,
}

impl Inside {
    /// In an `if`, a `loop` or a `( )` here.
    fn deeper(self) -> Inside {
        Inside { nursery: if self.nursery == Nursery::Own { Nursery::Around } else { self.nursery }, ..self }
    }

    /// In a `defer` or a `with` here. A nursery's own runs once the children have gone, and it's shut.
    fn after(self) -> Inside {
        Inside { nursery: if self.nursery == Nursery::Own { Nursery::None } else { self.nursery }, ..self }
    }

    /// The same, when nothing can jump out of it.
    fn tidying(self, walled: &'static str) -> Inside {
        Inside { nursery: self.after().nursery, walled: Some(walled), ..Inside::default() }
    }

    /// In a function written here.
    fn function(self) -> Inside {
        let nursery = if self.nursery == Nursery::None { Nursery::None } else { Nursery::Perhaps };
        Inside { function: true, nursery, ..Inside::default() }
    }
}

pub struct Reader {
    tokens: Vec<Token>,
    at: usize,
    names: Vec<(Name, Is)>,
    inside: Inside,
    deep: usize,
    /// A `{` here belongs to what comes before, as in `if x { .. }`.
    taken_brace: bool,
    faults: Vec<Fault>,
    /// The functions named since this was last emptied.
    mentioned: BTreeSet<Name>,
    /// For each function being read, how many names there were outside it, and which of them it uses.
    captures: Vec<(usize, BTreeSet<Name>)>,
}

/// Reads a program whose text starts at `base`, which can already see `known`.
pub fn read(text: &str, base: usize, known: &[Name]) -> Result<Block, Vec<Fault>> {
    let tokens = Letters { text, at: 0, base, deep: 0 }.tokens(false).map_err(|fault| vec![fault])?;
    let mut reader = Reader {
        tokens,
        at: 0,
        names: known.iter().map(|name| (name.clone(), Is::Function)).collect(),
        inside: Inside::default(),
        deep: 0,
        taken_brace: false,
        faults: Vec::new(),
        mentioned: BTreeSet::new(),
        captures: Vec::new(),
    };
    let whole = Span { start: base, end: base + text.len() };
    match reader.statements("", false) {
        Ok(statements) if reader.faults.is_empty() => Ok(Block { span: whole, statements }),
        Ok(_) => Err(reader.faults),
        Err(fault) => {
            reader.faults.push(fault);
            Err(reader.faults)
        }
    }
}

type Read<T> = Result<T, Fault>;

impl Reader {
    fn peek(&self) -> &Token {
        &self.tokens[self.at]
    }

    fn next(&mut self) -> Token {
        let token = self.peek().clone();
        self.at = (self.at + 1).min(self.tokens.len() - 1);
        token
    }

    fn last(&self) -> Span {
        self.tokens[self.at.saturating_sub(1)].span
    }

    fn is_sign(&self, sign: &str) -> bool {
        matches!(self.peek().what, What::Sign(found) if found == sign)
    }

    fn is_word(&self, word: &str) -> bool {
        matches!(&self.peek().what, What::Word(found) if **found == *word)
    }

    fn skip_sign(&mut self, sign: &str) -> bool {
        let found = self.is_sign(sign);
        if found {
            self.next();
        }
        found
    }

    fn skip_word(&mut self, word: &str) -> bool {
        let found = self.is_word(word);
        if found {
            self.next();
        }
        found
    }

    fn want(&mut self, sign: &str, why: &str) -> Read<Span> {
        if self.is_sign(sign) {
            return Ok(self.next().span);
        }
        Err(Fault::new(self.peek().span, self.hint().unwrap_or_else(|| why.into())))
    }

    fn name(&mut self, why: &str) -> Read<Name> {
        let token = self.next();
        match token.what {
            What::Word(word) if !KEYWORDS.contains(&&*word) && !NOT_YET.contains(&&*word) => Ok(word),
            What::Word(word) => {
                Err(Fault::new(token.span, format!("`{word}` already means something, so it can't be a name.")))
            }
            _ => Err(Fault::new(token.span, why)),
        }
    }

    fn know(&mut self, name: &Name, is: Is) {
        if **name != *"_" {
            self.names.push((name.clone(), is));
        }
    }

    /// A name that's about to be used.
    fn using(&mut self, name: &Name) -> Option<Is> {
        self.mentioned.insert(name.clone());
        let at = self.names.iter().rposition(|(known, _)| known == name)?;
        for (outside, captures) in &mut self.captures {
            if at < *outside {
                captures.insert(name.clone());
            }
        }
        Some(self.names[at].1)
    }

    fn known(&self, name: &str) -> Option<Is> {
        self.names.iter().rev().find(|(known, _)| **known == *name).map(|(_, is)| *is)
    }

    /// Statements up to `close`, which is left for the caller. In a function's body, something flows in at the start.
    fn statements(&mut self, close: &str, flows: bool) -> Read<Vec<Statement>> {
        let (known, deep) = (self.names.len(), self.deep);
        let mut statements: Vec<Statement> = Vec::new();
        loop {
            let end = self.peek().span;
            let mut dropped = false;
            while self.skip_sign(";") {
                dropped = true;
            }
            let done = match &self.peek().what {
                What::End => true,
                What::Sign(sign) => *sign == close,
                _ => false,
            };
            if done {
                // With a `;` after it, the last value's left behind too.
                if dropped && statements.last().is_some_and(|last| matches!(last.does, Does::Expr(_))) {
                    statements
                        .push(Statement { span: end, does: Does::Expr(Rc::new(Expr { span: end, kind: Kind::Nil })) });
                }
                break;
            }
            let from = self.peek().span;
            let does = self.statement(flows && statements.is_empty())?;
            if matches!(does, Does::Defer(_) | Does::With(_)) {
                self.deeper(from)?;
                if self.deep > deep + MOST_AROUND {
                    return Err(Fault::new(
                        from,
                        format!("I can only keep {MOST_AROUND} of these for the end of one block."),
                    ));
                }
            }
            let closed = matches!(does, Does::Defer(_) | Does::With(_) | Does::Fns(_));
            statements.push(Statement { span: from.to(self.last()), does });
            let next = self.peek();
            let ends = match &next.what {
                What::End => true,
                What::Sign(sign) => next.new_line || *sign == ";" || *sign == close,
                What::Word(word) => next.new_line || STARTS.contains(&&**word),
                _ => next.new_line,
            };
            if !(ends || closed) {
                return Err(self.unexpected());
            }
        }
        self.names.truncate(known);
        self.deep = deep;
        Ok(statements)
    }

    /// Something better to say about what's here than that it's in the wrong place.
    fn hint(&self) -> Option<String> {
        let help = match (&self.peek().what, self.tokens.get(self.at + 1).map(|next| &next.what)) {
            (What::Int(..0), _) => SPACED,
            (What::Sign("["), _) => "To look inside a list, write `.[0]`.",
            (What::Sign("="), _) => "To see if two things are the same, write `==`.",
            (What::Sign("."), Some(What::Word(word))) if is_word(word) => {
                return Some(format!("Use a space here, and not a `.`: `tap open`, not `tap.{word}`."));
            }
            (What::Sign(":"), _) => "Types aren't built yet.",
            (What::Sign("."), _) => "Objects aren't built yet, so there are no fields to look in.",
            _ => return None,
        };
        Some(help.into())
    }

    fn unexpected(&self) -> Fault {
        let token = self.peek();
        let message = match &token.what {
            _ if self.hint().is_some() => self.hint().unwrap_or_default(),
            What::Sign(sign) => format!("I didn't expect `{sign}` here."),
            What::Word(word) => format!("I didn't expect `{word}` here."),
            What::End => "It stops too soon.".to_string(),
            _ => "I didn't expect this here. Things flow left to right, like `5 double`.".to_string(),
        };
        Fault::new(token.span, message)
    }

    /// `{ .. }`, with its names forgotten after.
    fn block(&mut self, inside: Inside) -> Read<Rc<Block>> {
        self.body(inside, &[], false)
    }

    fn body(&mut self, inside: Inside, params: &[Name], flows: bool) -> Read<Rc<Block>> {
        let before = self.last().end;
        let open = self.want("{", "I need a `{` here.").map_err(|fault| match self.peek().new_line {
            true => Fault { span: Span { start: before, end: before }, ..fault },
            false => fault,
        })?;
        let outside = std::mem::replace(&mut self.inside, inside);
        let taken_brace = std::mem::replace(&mut self.taken_brace, false);
        let known = self.names.len();
        for param in params {
            self.know(param, Is::Given);
        }
        self.deeper(open)?;
        let statements = self.statements("}", flows)?;
        self.deep -= 1;
        self.names.truncate(known);
        self.inside = outside;
        self.taken_brace = taken_brace;
        let close = self.want("}", "I need a `}` before this.").map_err(|fault| fault.from(open))?;
        Ok(Rc::new(Block { span: open.to(close), statements }))
    }

    fn deeper(&mut self, span: Span) -> Read<()> {
        self.deep += 1;
        if self.deep > DEEPEST { Err(Fault::new(span, TOO_DEEP)) } else { Ok(()) }
    }

    fn statement(&mut self, flows: bool) -> Read<Does> {
        let start = self.peek().clone();
        let What::Word(word) = &start.what else {
            return Ok(Does::Expr(self.expr(flows)?));
        };
        match &**word {
            "let" => {
                self.next();
                let mutable = self.skip_word("mut");
                let name = self.name("I need a name here.")?;
                self.want("=", "I need an `=` here.")?;
                let value = self.expr(false)?;
                self.know(&name, if mutable { Is::Changing } else { Is::Fixed });
                Ok(Does::Let { name, mutable, value })
            }
            "fn" if matches!(&self.tokens[self.at + 1].what, What::Word(_)) => {
                let known = self.names.len();
                let neighbours = self.neighbours().into_iter().map(|name| (name, Is::Function));
                self.names.extend(neighbours);
                let mut functions = Vec::new();
                let mut mentions = Vec::new();
                while self.names.len() > known + functions.len() {
                    let from = self.next().span;
                    let name = self.name("I need a name for this.")?;
                    if *name == *"_" {
                        return Err(Fault::new(
                            self.last(),
                            "`_` is for what you don't want, so a function can't have it for a name.",
                        ));
                    }
                    let outside = std::mem::take(&mut self.mentioned);
                    functions.push(self.function(from, Some(name))?);
                    mentions.push(std::mem::replace(&mut self.mentioned, outside));
                }
                for (at, function) in functions.iter_mut().enumerate() {
                    function.goes_round = reaches_itself(at, &self.names[known..], &mentions);
                }
                self.mentioned.extend(mentions.into_iter().flatten());
                Ok(Does::Fns(Rc::new(functions.into_iter().map(Rc::new).collect())))
            }
            "defer" => {
                self.next();
                Ok(Does::Defer(self.block(self.inside.tidying("a `defer`"))?))
            }
            "with" => {
                self.next();
                let effect = self.name("I need `error(e)` or `cancel()` here.")?;
                self.want("(", "I need a `(` here.")?;
                let (catches, inside) = match &*effect {
                    "error" => {
                        let name = self.name("I need a name for what went wrong, like `error(e)`.")?;
                        (Catches::Error(name), self.inside.after())
                    }
                    "cancel" => (Catches::Cancel, self.inside.tidying("a `with cancel()`")),
                    _ => {
                        return Err(Fault::new(
                            start.span.to(self.last()),
                            "Only `error(e)` and `cancel()` can be caught yet.",
                        ));
                    }
                };
                self.want(")", "I need a `)` here.")?;
                let caught: &[Name] = match &catches {
                    Catches::Error(name) => std::slice::from_ref(name),
                    Catches::Cancel => &[],
                };
                let body = self.body(inside, caught, false)?;
                Ok(Does::With(Rc::new(With { catches, body })))
            }
            _ if matches!(self.tokens[(self.at + 1).min(self.tokens.len() - 1)].what, What::Sign("=")) => {
                let name = self.name("I can't change this.")?;
                let help = match self.known(&name) {
                    Some(Is::Changing) => None,
                    Some(Is::Fixed) => {
                        Some(format!("`{name}` can't change. It would need to start as `let mut {name}`."))
                    }
                    Some(Is::Given) => {
                        Some(format!("`{name}` can't change. `let mut {name} = {name}` makes one that can."))
                    }
                    Some(Is::Function) => Some(format!("`{name}` is a function, and it can't change.")),
                    None if is_word(&name) || THINGS.contains(&&*name) => {
                        Some(format!("`{name}` is always there, and it can't change."))
                    }
                    None => Some(format!("There's no `{name}` yet. It would need to start as `let mut {name}`.")),
                };
                self.faults.extend(help.map(|help| Fault::new(start.span, help)));
                self.next();
                Ok(Does::Set { name, value: self.expr(false)? })
            }
            _ => Ok(Does::Expr(self.expr(flows)?)),
        }
    }

    /// The names of the functions that start here, one after another.
    fn neighbours(&self) -> Vec<Name> {
        let mut names = Vec::new();
        let mut at = self.at;
        while let [Token { what: What::Word(keyword), .. }, Token { what: What::Word(name), .. }, ..] =
            &self.tokens[at..]
            && **keyword == *"fn"
        {
            names.push(name.clone());
            at += 2;
            let mut deep = 0;
            loop {
                let token = &self.tokens[at];
                match token.what {
                    What::End => return names,
                    What::Sign("(" | "[" | ".[" | "{") => deep += 1,
                    What::Sign(")" | "]" | "}") => deep -= 1,
                    _ => {}
                }
                at += 1;
                let next = &self.tokens[at];
                let starts = matches!(&next.what, What::Word(word) if **word == *"fn");
                if deep <= 0 && (next.new_line || starts && matches!(token.what, What::Sign("}"))) {
                    break;
                }
            }
        }
        names
    }

    /// After `fn`, and a name if it has one: `(a, b) { .. }`, or `(a, b) a + b`.
    fn function(&mut self, from: Span, name: Option<Name>) -> Read<Function> {
        let mut params = Vec::new();
        if self.skip_sign("(") {
            while !self.is_sign(")") {
                params.push(self.name("I need a name here.")?);
                if !self.skip_sign(",") {
                    break;
                }
            }
            self.want(")", "I need a `)` here.")?;
        }
        let inside = self.inside.function();
        self.captures.push((self.names.len(), BTreeSet::new()));
        let body = if self.is_sign("{") {
            self.body(inside, &params, true)?
        } else {
            let known = self.names.len();
            for param in &params {
                self.know(param, Is::Given);
            }
            let value = self.expr(true)?;
            self.names.truncate(known);
            Rc::new(Block {
                span: value.span,
                statements: vec![Statement { span: value.span, does: Does::Expr(value) }],
            })
        };
        let span = from.to(body.span);
        let captures = self.captures.pop().map(|(_, captures)| captures).unwrap_or_default();
        Ok(Function { name, params, body, span, goes_round: false, captures })
    }

    /// One line's worth: something, and then everything it flows into.
    fn expr(&mut self, flows: bool) -> Read<Rc<Expr>> {
        let deep = self.deep;
        self.deeper(self.peek().span)?;
        let mut left = self.head(flows)?;
        loop {
            // Each thing it flows into is around everything so far.
            self.deeper(self.peek().span)?;
            let mut token = self.peek().clone();
            // What flows into a function has no text of its own, so what it meets starts the line.
            token.new_line &= !matches!(left.kind, Kind::Flow);
            let from = left.span;
            left = match &token.what {
                What::Sign("?") => {
                    self.next();
                    self.act(from, Act::Try, vec![left])
                }
                What::Sign(".[") => {
                    self.next();
                    let taken_brace = std::mem::replace(&mut self.taken_brace, false);
                    let at = self.expr(false)?;
                    self.taken_brace = taken_brace;
                    self.want("]", "I need a `]` here.")?;
                    let found = self.act(from, Act::Index, vec![left, at]);
                    self.calls(from, found)?
                }
                What::Sign("{") if !self.taken_brace && !token.new_line => {
                    let function = self.anonymous()?;
                    self.act(from, Act::Call { flows: true }, vec![function, left])
                }
                What::Word(word) if (&**word == "and" || &**word == "or") => {
                    self.next();
                    let right = self.operand()?;
                    let both = &**word == "and";
                    let right_span = right.span;
                    let known = Rc::new(Expr { span: token.span, kind: Kind::Bool(!both) });
                    let (right, known) = (only(right), only(known));
                    let (then, otherwise) = if both { (right, known) } else { (known, right) };
                    Rc::new(Expr {
                        span: from.to(right_span),
                        kind: Kind::If { cond: left, then, otherwise: Some(otherwise) },
                    })
                }
                What::Word(word) if &**word == "await" && !token.new_line => {
                    self.next();
                    self.act(from, Act::Await, vec![left])
                }
                What::Word(word) if &**word == "as" && !token.new_line => {
                    self.next();
                    let name = self.name("I need a name here.")?;
                    self.know(&name, Is::Given);
                    self.act(from, Act::As(name), vec![left])
                }
                What::Word(word) if !KEYWORDS.contains(&&**word) && !token.new_line => {
                    self.next();
                    if NOT_YET.contains(&&**word) {
                        return Err(not_yet(token.span, word));
                    }
                    let to = self.called(token.span, word, &left)?;
                    let mut parts = vec![to, left];
                    self.arguments(&mut parts)?;
                    self.act(from, Act::Call { flows: true }, parts)
                }
                // At the start of a line `-x` is a value, as `-1` is, and `- x` goes on from the line before.
                What::Sign("-") if token.new_line && !self.tokens[self.at + 1].spaced => break,
                What::Sign(sign) => match operator(sign) {
                    Some(operator) => {
                        self.next();
                        let right = self.operand()?;
                        self.act(from, Act::Operate(operator), vec![left, right])
                    }
                    None => break,
                },
                _ => break,
            };
        }
        self.deep = deep;
        Ok(left)
    }

    fn act(&self, from: Span, act: Act, parts: Vec<Rc<Expr>>) -> Rc<Expr> {
        Rc::new(Expr { span: from.to(self.last()), kind: Kind::Act(act, parts) })
    }

    /// Something to be called: one of the program's names, or a word.
    fn called(&mut self, span: Span, name: &Name, left: &Expr) -> Read<Rc<Expr>> {
        let kind = if self.using(name).is_some() && !(is_word(name) && THINGS.contains(&&**name)) {
            Kind::Name(name.clone())
        } else if is_word(name) {
            Kind::Word(name.clone())
        } else if THINGS.contains(&&**name) {
            return Err(Fault::new(
                span,
                format!("The {name} goes first, and then what to do with it, like `tap open`."),
            ));
        } else if let Kind::Thing(thing) = &left.kind {
            return Err(Fault::new(span, cannot(name, thing, thing)));
        } else {
            self.unknown(span, name)?
        };
        Ok(Rc::new(Expr { span, kind }))
    }

    /// `(a, b)`, straight after a name.
    fn arguments(&mut self, parts: &mut Vec<Rc<Expr>>) -> Read<bool> {
        if !self.is_sign("(") || self.peek().spaced {
            return Ok(false);
        }
        let open = self.next().span;
        let taken_brace = std::mem::replace(&mut self.taken_brace, false);
        while !self.is_sign(")") {
            parts.push(self.expr(false)?);
            if !self.skip_sign(",") {
                break;
            }
        }
        self.taken_brace = taken_brace;
        self.want(")", "I need a `)` before this.").map_err(|fault| fault.from(open))?;
        Ok(true)
    }

    /// What starts a line. In a function that's started with an operator or a function's name, its argument does.
    fn head(&mut self, flows: bool) -> Read<Rc<Expr>> {
        let token = self.peek().clone();
        let acts = match &token.what {
            What::Sign("-") => self.tokens[self.at + 1].spaced,
            What::Sign(sign) => operator(sign).is_some() || matches!(*sign, "?" | ".["),
            What::Word(word) => matches!(&**word, "as" | "await" | "and" | "or"),
            _ => false,
        };
        let start = Span { start: token.span.start, end: token.span.start };
        if acts && flows {
            return Ok(Rc::new(Expr { span: start, kind: Kind::Flow }));
        }
        if acts {
            let help = match &token.what {
                What::Word(word) if **word == *"await" => {
                    "`await` goes after what it waits for, like `kettle fill await`."
                }
                _ => "Nothing flows into this from its left.",
            };
            return Err(Fault::new(token.span, help));
        }
        let What::Word(word) = &token.what else {
            return self.operand();
        };
        let bare = !matches!(self.tokens[self.at + 1], Token { what: What::Sign("("), spaced: false, .. });
        let function = match self.known(word) {
            Some(is) => is == Is::Function,
            None => is_word(word) && !THINGS.contains(&&**word),
        };
        if flows && bare && function {
            return Ok(Rc::new(Expr { span: start, kind: Kind::Flow }));
        }
        self.operand()
    }

    /// One thing: a number, some text, a name, something in brackets.
    fn operand(&mut self) -> Read<Rc<Expr>> {
        let token = self.peek().clone();
        let from = token.span;
        let plain = |kind| Ok(Rc::new(Expr { span: from, kind }));
        match token.what {
            What::Int(number) => {
                self.next();
                plain(Kind::Int(number))
            }
            What::Text(pieces) => {
                self.next();
                self.text(from, pieces)
            }
            What::Sign("(") => {
                self.next();
                self.deeper(from)?;
                let inside = self.inside.deeper();
                let outside = std::mem::replace(&mut self.inside, inside);
                let taken_brace = std::mem::replace(&mut self.taken_brace, false);
                let statements = self.statements(")", false)?;
                self.taken_brace = taken_brace;
                self.inside = outside;
                self.deep -= 1;
                let close = self.want(")", "I need a `)` before this.").map_err(|fault| fault.from(from))?;
                let span = from.to(close);
                self.calls(from, Rc::new(Expr { span, kind: Kind::Group(Rc::new(Block { span, statements })) }))
            }
            What::Sign("[") => {
                self.next();
                let taken_brace = std::mem::replace(&mut self.taken_brace, false);
                let (mut spread, mut items) = (Vec::new(), Vec::new());
                while !self.is_sign("]") {
                    spread.push(self.skip_sign("..."));
                    items.push(self.expr(false)?);
                    if !self.skip_sign(",") {
                        break;
                    }
                }
                self.taken_brace = taken_brace;
                self.want("]", "I need a `]` or a `,` before this.").map_err(|fault| fault.from(from))?;
                Ok(self.act(from, Act::List(spread), items))
            }
            What::Sign("{") if !self.taken_brace => self.anonymous(),
            What::Sign("-") => {
                self.next();
                self.deeper(from)?;
                let value = self.operand()?;
                self.deep -= 1;
                Ok(self.act(from, Act::Negate, vec![value]))
            }
            What::Word(word) => self.word(token.span, &word),
            _ => Err(self.unexpected()),
        }
    }

    fn word(&mut self, from: Span, word: &Name) -> Read<Rc<Expr>> {
        self.next();
        let plain = |kind| Ok(Rc::new(Expr { span: from, kind }));
        match &**word {
            "nil" => plain(Kind::Nil),
            "true" => plain(Kind::Bool(true)),
            "false" => plain(Kind::Bool(false)),
            "not" => {
                self.deeper(from)?;
                let value = self.operand()?;
                self.deep -= 1;
                Ok(self.act(from, Act::Not, vec![value]))
            }
            "fn" => {
                let function = self.function(from, None)?;
                Ok(Rc::new(Expr { span: function.span, kind: Kind::Function(Rc::new(function)) }))
            }
            "if" => {
                let taken_brace = std::mem::replace(&mut self.taken_brace, true);
                let cond = self.expr(false)?;
                self.taken_brace = taken_brace;
                let then = self.block(self.inside.deeper())?;
                let otherwise = if self.skip_word("else") {
                    if self.is_word("if") {
                        let next = self.next().span;
                        self.deeper(next)?;
                        let chained = self.word_again(next)?;
                        self.deep -= 1;
                        Some(only(chained))
                    } else {
                        Some(self.block(self.inside.deeper())?)
                    }
                } else {
                    None
                };
                Ok(Rc::new(Expr { span: from.to(self.last()), kind: Kind::If { cond, then, otherwise } }))
            }
            "loop" => {
                let body = self.block(Inside { looped: true, ..self.inside.deeper() })?;
                Ok(Rc::new(Expr { span: from.to(body.span), kind: Kind::Loop(body) }))
            }
            "nursery" => {
                let body = self.block(Inside { nursery: Nursery::Own, ..self.inside })?;
                Ok(Rc::new(Expr { span: from.to(body.span), kind: Kind::Nursery(body) }))
            }
            "spawn" => {
                if self.inside.nursery == Nursery::None {
                    self.faults
                        .push(Fault::new(from, "There's no nursery open here. `spawn` goes inside a `nursery { }`."));
                }
                let sure = self.inside.nursery != Nursery::Perhaps;
                let inside = Inside { nursery: Nursery::Around, walled: Some("a `spawn`"), ..Inside::default() };
                let body = self.block(inside)?;
                Ok(Rc::new(Expr { span: from.to(body.span), kind: Kind::Spawn { body, sure } }))
            }
            "break" | "continue" | "return" => {
                let allowed = if &**word == "return" { self.inside.function } else { self.inside.looped };
                if !allowed {
                    let place = self.inside.walled.unwrap_or(if &**word == "return" {
                        "anything but a function"
                    } else {
                        "anything but a loop"
                    });
                    self.faults.push(Fault::new(from, format!("You can't `{word}` out of {place}.")));
                }
                if &**word == "continue" {
                    return plain(Kind::Continue);
                }
                let next = self.peek();
                let bare = next.new_line || matches!(next.what, What::End | What::Sign("}" | ")" | ";" | "]" | ","));
                let value = if bare { Rc::new(Expr { span: from, kind: Kind::Nil }) } else { self.expr(false)? };
                Ok(self.act(from, if &**word == "break" { Act::Break } else { Act::Return }, vec![value]))
            }
            "_" => Err(Fault::new(from, "`_` is for what you don't want, so there's nothing in it.")),
            _ if KEYWORDS.contains(&&**word) => Err(Fault::new(from, format!("I didn't expect `{word}` here."))),
            _ if NOT_YET.contains(&&**word) => Err(not_yet(from, word)),
            _ => self.named(from, word),
        }
    }

    fn word_again(&mut self, from: Span) -> Read<Rc<Expr>> {
        self.at -= 1;
        self.word(from, &Name::from("if"))
    }

    fn named(&mut self, from: Span, word: &Name) -> Read<Rc<Expr>> {
        let kind = if self.using(word).is_some() {
            Kind::Name(word.clone())
        } else if THINGS.contains(&&**word) {
            Kind::Thing(word.clone())
        } else if is_word(word) {
            Kind::Word(word.clone())
        } else {
            self.unknown(from, word)?
        };
        self.calls(from, Rc::new(Expr { span: from, kind }))
    }

    /// This, or what it comes to when it's called straight away, as in `f(1)(2)`, `(f)(1)` and `handlers.[0](1)`.
    fn calls(&mut self, from: Span, called: Rc<Expr>) -> Read<Rc<Expr>> {
        let mut parts = vec![called];
        let deep = self.deep;
        while self.arguments(&mut parts)? {
            self.deeper(from)?;
            parts = vec![self.act(from, Act::Call { flows: false }, parts)];
        }
        self.deep = deep;
        Ok(parts.remove(0))
    }

    /// Nobody knows this name. Unless it's a habit from somewhere else, there might be more like it further on.
    fn unknown(&mut self, span: Span, name: &str) -> Read<Kind> {
        if let Some((_, help)) = HABITS.iter().find(|(habit, _)| *habit == name) {
            return Err(Fault::new(span, *help));
        }
        if name.split_once('-').is_some_and(|(left, right)| self.known(left).and(self.known(right)).is_some()) {
            return Err(Fault::new(span, SPACED));
        }
        let names: BTreeSet<&str> =
            self.names.iter().map(|(known, _)| &**known).chain(THINGS.iter().copied()).collect();
        let near =
            names.into_iter().filter(|known| far(known, name) <= name.len() / 3).min_by_key(|known| far(known, name));
        let help = near.map(|known| format!(" Did you mean `{known}`?")).unwrap_or_default();
        self.faults.push(Fault::new(span, format!("I don't know `{name}`.{help}")));
        Ok(Kind::Nil)
    }

    fn anonymous(&mut self) -> Read<Rc<Expr>> {
        let object = matches!(
            &self.tokens[self.at + 1..],
            [Token { what: What::Sign("}" | "..."), .. }, ..]
                | [Token { what: What::Word(_) | What::Text(_), .. }, Token { what: What::Sign(":" | ","), .. }, ..]
        );
        if object {
            return Err(Fault::new(self.peek().span, "This looks like an object, and they aren't built yet."));
        }
        let inside = self.inside.function();
        self.captures.push((self.names.len(), BTreeSet::new()));
        let body = self.body(inside, &[], true)?;
        let captures = self.captures.pop().map(|(_, captures)| captures).unwrap_or_default();
        let span = body.span;
        let function = Rc::new(Function { name: None, params: Vec::new(), body, span, goes_round: false, captures });
        Ok(Rc::new(Expr { span, kind: Kind::Function(function) }))
    }

    fn text(&mut self, span: Span, pieces: Vec<Piece>) -> Read<Rc<Expr>> {
        let mut parts = Vec::new();
        for piece in pieces {
            parts.push(match piece {
                Piece::Text(text) => Rc::new(Expr { span, kind: Kind::Text(text.into()) }),
                Piece::Hole(tokens) => {
                    let (outer, at) = (std::mem::replace(&mut self.tokens, tokens), std::mem::replace(&mut self.at, 0));
                    let value = self.expr(false)?;
                    if self.peek().what != What::End {
                        return Err(self.unexpected());
                    }
                    (self.tokens, self.at) = (outer, at);
                    value
                }
            });
        }
        let kind = match &parts[..] {
            [] => Kind::Text("".into()),
            [only] if matches!(only.kind, Kind::Text(_)) => return Ok(parts.remove(0)),
            _ => Kind::Act(Act::Join, parts),
        };
        Ok(Rc::new(Expr { span, kind }))
    }
}

/// Does a function get back to itself, through what its neighbours mention?
fn reaches_itself(start: usize, neighbours: &[(Name, Is)], mentions: &[BTreeSet<Name>]) -> bool {
    let mut seen = BTreeSet::new();
    let mut next = vec![start];
    while let Some(at) = next.pop() {
        for (to, (name, _)) in neighbours.iter().enumerate() {
            if mentions[at].contains(name) && seen.insert(to) {
                next.push(to);
            }
        }
    }
    seen.contains(&start)
}

/// A block that's just this.
fn only(value: Rc<Expr>) -> Rc<Block> {
    Rc::new(Block { span: value.span, statements: vec![Statement { span: value.span, does: Does::Expr(value) }] })
}

fn not_yet(span: Span, word: &str) -> Fault {
    Fault::new(span, format!("`{word}` isn't built yet."))
}

fn operator(sign: &str) -> Option<Operator> {
    Some(match sign {
        "+" => Operator::Add,
        "-" => Operator::Subtract,
        "*" => Operator::Multiply,
        "/" => Operator::Divide,
        "%" => Operator::Remainder,
        "==" => Operator::Equal,
        "!=" => Operator::Unequal,
        "<" => Operator::Less,
        ">" => Operator::More,
        "<=" => Operator::AtMost,
        ">=" => Operator::AtLeast,
        _ => return None,
    })
}

/// How many letters would have to change to turn one word into the other.
fn far(one: &str, other: &str) -> usize {
    let other: Vec<char> = other.chars().collect();
    let mut row: Vec<usize> = (0..=other.len()).collect();
    for (down, letter) in one.chars().enumerate() {
        let mut corner = std::mem::replace(&mut row[0], down + 1);
        for (across, wanted) in other.iter().enumerate() {
            let above = row[across + 1];
            row[across + 1] = (corner + usize::from(letter != *wanted)).min(above + 1).min(row[across] + 1);
            corner = above;
        }
    }
    row[other.len()]
}
