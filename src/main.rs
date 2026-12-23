//! `later <file>` runs a program. `later <file> --every-moment` stops it at every moment it could be stopped.

use std::io::{self, Write};
use std::process::ExitCode;

use later::value::{End, Value};
use later::world::{Meddling, World, left, run, watch};

const PATIENCE: usize = 10_000_000;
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
    let (mut shown, mut heard) = (0, true);
    let ran = watch(&program, &meddling, PATIENCE, |world| {
        heard = heard && show_from(world, shown).is_ok();
        shown = world.heard.len();
        heard
    });
    if !heard {
        return Ok(()); // Whoever was reading this has gone.
    }
    let mut trouble = left(&ran.world);
    if ran.quiet {
        trouble.push("everyone was waiting for something that never came, so I stopped it".into());
    }
    match ran.end {
        Some(End::Done(Value::Nil | Value::Task(_) | Value::Missing(_)) | End::Stopped) => {}
        Some(End::Done(value)) => drop(writeln!(io::stdout(), "{value}")),
        Some(End::Failed(failure)) => trouble.insert(0, failure.show(&text)),
        None => trouble.push("it's still going, and I've stopped watching".into()),
    }
    if trouble.is_empty() { Ok(()) } else { Err(trouble.join("\n")) }
}

/// What a program prints is on its own, so that it can go to a file. Everything else that's said goes beside it.
fn show_from(world: &World, first: usize) -> io::Result<()> {
    for (at, (time, said)) in world.heard.iter().enumerate().skip(first) {
        if world.printed.contains(&at) {
            writeln!(io::stdout(), "{said}")?;
        } else {
            writeln!(io::stderr(), "{:6.1}s  {said}", *time as f64 / 1e6)?;
        }
    }
    Ok(())
}

fn every_moment(program: &later::Program) -> Result<(), String> {
    const MOST: usize = 10_000;
    let whole = run(program, &Meddling::default(), MOST);
    let mut trouble = Vec::new();
    if whole.end.is_some() {
        trouble.extend(left(&whole.world).iter().map(|left| format!("not stopped: {left}")));
    }
    for moment in 0..whole.moments {
        let ran = run(program, &Meddling { stops: [moment].into(), ..Meddling::default() }, MOST * 2);
        let mut found = left(&ran.world);
        if ran.end.is_none() {
            found.push("it never ended".into());
        }
        trouble.extend(found.iter().map(|found| format!("stopped at moment {moment}: {found}")));
    }
    if !trouble.is_empty() {
        return Err(trouble.join("\n"));
    }
    match (whole.end, whole.moments) {
        (None, tried) => {
            println!("Stopped at the first {tried} moments it could be, and nothing was left out. There are more.")
        }
        (Some(_), tried) => {
            println!("Stopped at every moment it could be ({tried}), and left to finish, and nothing was left out.")
        }
    }
    Ok(())
}
