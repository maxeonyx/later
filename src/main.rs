//! `later <file>` runs a program. `later <file> --every-moment` stops it everywhere it can be stopped.

use std::process::ExitCode;

use later::value::{End, Value};
use later::world::{Meddling, Ran, left, run};

const PATIENCE: usize = 50_000_000;
const USAGE: &str = "later <file.later> [--every-moment] [--stop <moment>] [--anyway]";

fn main() -> ExitCode {
    match later() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn later() -> Result<(), String> {
    let mut path = None;
    let (mut every, mut anyway) = (false, false);
    let mut meddling = Meddling::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match &*arg {
            "--every-moment" => every = true,
            "--anyway" => anyway = true,
            "--stop" => {
                let moment = args.next().and_then(|moment| moment.parse().ok());
                meddling.stops.insert(moment.ok_or("--stop needs a moment: a number, from 0")?);
            }
            _ if path.is_none() && !arg.starts_with('-') => path = Some(arg),
            _ => return Err(USAGE.into()),
        }
    }
    let path = path.ok_or(USAGE)?;
    let text = std::fs::read_to_string(&path).map_err(|error| format!("I can't read {path}: {error}"))?;
    let show = |faults: Vec<later::Fault>| faults.iter().map(|fault| fault.show(&text)).collect::<Vec<_>>().join("\n");
    let program = later::read(&text).map_err(show)?;
    if !anyway {
        later::check(&program).map_err(show)?;
    }
    if every {
        return every_moment(&program);
    }
    let ran = run(&program, &meddling, PATIENCE);
    for (at, (time, said)) in ran.world.heard.iter().enumerate() {
        if ran.world.printed.contains(&at) {
            println!("{said}");
        } else {
            eprintln!("{:6.1}s  {said}", *time as f64 / 1e6);
        }
    }
    let mut trouble = left(&ran.world);
    if ran.quiet {
        trouble.push("everyone was waiting for something that never came, so I stopped it".into());
    }
    match ran.end {
        Some(End::Done(Value::Nil | Value::Task(_)) | End::Stopped) => {}
        Some(End::Done(value)) => println!("{value}"),
        Some(End::Failed(failure)) => trouble.insert(0, failure.show(&text)),
        None => trouble.push("it's still going, and I've stopped watching".into()),
    }
    if trouble.is_empty() { Ok(()) } else { Err(trouble.join("\n")) }
}

fn every_moment(program: &later::Program) -> Result<(), String> {
    const MOST: usize = 10_000;
    let whole = run(program, &Meddling::default(), MOST);
    let mut trouble = Vec::new();
    for moment in 0..whole.moments {
        let Ran { world, end, .. } = run(program, &Meddling { stops: [moment].into(), ..Meddling::default() }, MOST * 2);
        let mut found = left(&world);
        if end.is_none() {
            found.push("it never stopped".into());
        }
        if !found.is_empty() {
            trouble.push(format!("stopped at moment {moment}: {}", found.join(", ")));
        }
    }
    if trouble.is_empty() {
        println!("stopped at each of its {} moments, and nothing was ever left out", whole.moments);
        Ok(())
    } else {
        Err(trouble.join("\n"))
    }
}
