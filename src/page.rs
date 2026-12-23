//! What the page calls: put text in, start it, and pass its words to whoever has the house.
//!
//! One instance reads one program, and can have it running many times over.
#![allow(unsafe_code)] // only for `no_mangle`

use std::cell::RefCell;

use crate::fault::Span;
use crate::run::{Event, Machine};
use crate::value::End;
use crate::{Fault, Program};

#[derive(Default)]
struct Page {
    /// The text going in, and the JSON coming out.
    shared: Vec<u8>,
    places: Vec<usize>,
    program: Option<Program>,
    runs: Vec<Option<Machine>>,
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::default();
}

/// Makes room for text, and says where to write it.
#[unsafe(no_mangle)]
extern "C" fn room_for(length: usize) -> *mut u8 {
    PAGE.with_borrow_mut(|page| {
        page.shared = vec![0; length];
        page.shared.as_mut_ptr()
    })
}

/// Where the last JSON is.
#[unsafe(no_mangle)]
extern "C" fn told() -> *const u8 {
    PAGE.with_borrow(|page| page.shared.as_ptr())
}

/// Reads the text, checks every way out of it, and says how long the JSON is.
#[unsafe(no_mangle)]
extern "C" fn read() -> usize {
    PAGE.with_borrow_mut(|page| {
        let text = String::from_utf8_lossy(&page.shared).into_owned();
        page.places = places(&text);
        page.runs.clear();
        let (program, faults) = match crate::read(&text) {
            Ok(program) => {
                let faults = crate::check(&program).err().unwrap_or_default();
                (Some(program), faults)
            }
            Err(faults) => (None, faults),
        };
        page.program = program;
        let faults: Vec<String> = faults.iter().map(|fault| page.fault(fault)).collect();
        let reads = page.program.is_some();
        page.tell(format!(r#"{{"reads":{reads},"faults":[{}]}}"#, faults.join(",")))
    })
}

/// Starts the program from the beginning, beside any other runs of it, and says which run it is.
#[unsafe(no_mangle)]
extern "C" fn start() -> usize {
    PAGE.with_borrow_mut(|page| {
        page.runs.push(page.program.as_ref().map(Machine::new));
        page.runs.len() - 1
    })
}

/// Goes on until everyone's waiting, and says how long the JSON about it is.
#[unsafe(no_mangle)]
extern "C" fn go(run: usize) -> usize {
    PAGE.with_borrow_mut(|page| {
        let Some(machine) = page.runs[run].as_mut() else {
            return page.tell(r#"{"events":[],"turning":false,"end":"gone"}"#.into());
        };
        let events = machine.go();
        let turning = machine.turning();
        let end = machine.end().cloned();
        let events: Vec<String> = events.iter().map(|event| page.event(event)).collect();
        let end = match end {
            None => "null".into(),
            Some(End::Done(_)) => r#"{"how":"done"}"#.into(),
            Some(End::Stopped) => r#"{"how":"stopped"}"#.into(),
            Some(End::Failed(failure)) => {
                format!(r#"{{"how":"failed","message":{},{}}}"#, quote(&failure.message), page.at(failure.span))
            }
        };
        page.tell(format!(r#"{{"events":[{}],"turning":{turning},"end":{end}}}"#, events.join(",")))
    })
}

/// What was asked has been done.
#[unsafe(no_mangle)]
extern "C" fn done(run: usize, asked: u32) {
    with(run, |machine, _| machine.answer(asked, Ok(())));
}

/// What was asked can't be done, and the text says why.
#[unsafe(no_mangle)]
extern "C" fn failed(run: usize, asked: u32) {
    with(run, |machine, why| machine.answer(asked, Err(why)));
}

#[unsafe(no_mangle)]
extern "C" fn stop(run: usize) {
    with(run, |machine, _| machine.stop());
}

#[unsafe(no_mangle)]
extern "C" fn turn(run: usize) {
    with(run, |machine, _| machine.turn());
}

/// Pulls the plug. Nothing tidies up, because there's nobody left to do it.
#[unsafe(no_mangle)]
extern "C" fn kill(run: usize) {
    PAGE.with_borrow_mut(|page| page.runs[run] = None);
}

fn with(run: usize, act: impl FnOnce(&mut Machine, String)) {
    PAGE.with_borrow_mut(|page| {
        let text = String::from_utf8_lossy(&page.shared).into_owned();
        if let Some(machine) = page.runs[run].as_mut() {
            act(machine, text);
        }
    });
}

impl Page {
    fn tell(&mut self, json: String) -> usize {
        self.shared = json.into_bytes();
        self.shared.len()
    }

    fn at(&self, span: Span) -> String {
        format!(r#""start":{},"end":{}"#, self.places[span.start], self.places[span.end])
    }

    fn fault(&self, fault: &Fault) -> String {
        let from = fault.from.map_or("null".into(), |from| format!("{{{}}}", self.at(from)));
        format!(r#"{{{},"message":{},"from":{from}}}"#, self.at(fault.span), quote(&fault.message))
    }

    fn event(&self, event: &Event) -> String {
        match event {
            Event::Say { id, to, word, args, taking } => {
                let to = to.map_or("null".into(), |to| format!(r#"{{"kind":{},"id":{}}}"#, quote(to.kind), to.id));
                let args: Vec<String> = args.iter().map(|arg| quote(arg)).collect();
                let taking = taking.map_or("null".into(), |id| id.to_string());
                let word = quote(word.name);
                format!(
                    r#"{{"is":"say","id":{id},"to":{to},"word":{word},"args":[{}],"taking":{taking}}}"#,
                    args.join(",")
                )
            }
            Event::Forget { id } => format!(r#"{{"is":"forget","id":{id}}}"#),
            Event::At { task, span } => format!(r#"{{"is":"at","task":{task},{}}}"#, self.at(*span)),
            Event::Back { task, span } => format!(r#"{{"is":"back","task":{task},{}}}"#, self.at(*span)),
            Event::Out { task, span } => format!(r#"{{"is":"out","task":{task},{}}}"#, self.at(*span)),
        }
    }
}

/// Where each byte of the text is for JavaScript, which counts in UTF-16.
fn places(text: &str) -> Vec<usize> {
    let mut places = Vec::with_capacity(text.len() + 1);
    let mut at = 0;
    for letter in text.chars() {
        places.resize(places.len() + letter.len_utf8(), at);
        at += letter.len_utf16();
    }
    places.push(at);
    places
}

fn quote(text: &str) -> String {
    let mut quoted = String::from('"');
    for letter in text.chars() {
        match letter {
            '"' | '\\' => quoted.extend(['\\', letter]),
            '\0'..='\x1f' => quoted.push_str(&format!("\\u{:04x}", letter as u32)),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}
