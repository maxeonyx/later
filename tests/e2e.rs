// Black-box E2E tests for the Later language
//
// These tests run the `later` binary as a subprocess and verify output.
// This is the primary test strategy - testing the language as users would use it.

use std::path::{Path, PathBuf};
use std::process::Command;

use later::value::End;
use later::world::{Meddling, run};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples")
}

/// Run a .later file and return (exit_code, stdout, stderr)
fn run_later_file(filename: &str) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_later"))
        .arg(examples().join(filename))
        .output()
        .expect("Failed to execute later binary");

    let exit_code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    (exit_code, stdout, stderr)
}

/// Run a .later file and expect it to succeed with given output
fn expect_output(filename: &str, expected: &str) {
    let (exit_code, stdout, stderr) = run_later_file(filename);

    assert_eq!(exit_code, 0, "Program {filename} failed with exit code {exit_code}.\nstderr: {stderr}");

    assert_eq!(stdout.trim(), expected.trim(), "Output mismatch for {filename}.\nExpected: {expected}\nGot: {stdout}");
}

/// Run a .later file and expect it to fail with error message containing the given string
fn expect_error(filename: &str, expected_error: &str) {
    let (exit_code, _stdout, stderr) = run_later_file(filename);

    assert_ne!(exit_code, 0, "Program {filename} should have failed but succeeded");

    assert!(
        stderr.contains(expected_error),
        "Error message for {filename} should contain '{expected_error}'.\nGot: {stderr}"
    );
}

/// Every example that's safe to start is stopped at every moment there is, and has every word go wrong.
#[test]
fn nothing_is_left_out_whenever_an_example_stops() {
    const PATIENCE: usize = 3_000_000;
    let (mut programs, mut stops, mut failures) = (0, 0, 0);
    for example in std::fs::read_dir(examples()).expect("the examples are there") {
        let path = example.expect("an example can be found").path();
        let text = std::fs::read_to_string(&path).expect("an example can be read");
        let Ok(program) = later::read(&text) else { continue };
        if later::check(&program).is_err() {
            continue;
        }
        let try_it = |meddling: Meddling| {
            let ran = run(&program, &meddling, PATIENCE);
            assert!(ran.end.is_some(), "{} never ended with {meddling:?}", path.display());
            let mut out = ran.world.out.keys().filter(|thing| !ran.world.broken.contains(thing));
            assert_eq!(out.next(), None, "{} left this out with {meddling:?}", path.display());
            assert_eq!(ran.world.late, [0; 0], "{} said this too late with {meddling:?}", path.display());
            ran
        };
        let whole = try_it(Meddling::default());
        // One that goes round a million times is stopped here and there instead.
        let step = (whole.moments * whole.moments / 4_000_000).max(1);
        for moment in (0..whole.moments).step_by(step) {
            try_it(Meddling { stops: [moment].into(), ..Meddling::default() });
            stops += 1;
        }
        for word in 0..whole.world.heard.len() {
            try_it(Meddling { breaks: [word].into(), ..Meddling::default() });
            failures += 1;
        }
        programs += 1;
    }
    println!("{programs} examples, stopped at {stops} moments, and {failures} words went wrong");
}

/// A function that comes back round by way of a value gets as deep as it can, holding something at each step.
#[test]
fn what_was_put_off_at_the_deepest_is_still_done() {
    let program =
        later::read("let down = { as me; let file = open(\"x\"); defer { file close }; me me; nil }\ndown down")
            .expect("it reads");
    assert_eq!(later::check(&program), Ok(()));
    let ran = run(&program, &Meddling::default(), 10);
    assert!(matches!(&ran.end, Some(End::Failed(failure)) if failure.message == "This goes too deep."));
    assert_eq!(ran.world.out, Default::default());
}

/// It doesn't matter which line goes wrong, or whether it was putting something away. Each says what's heard when a word does.
#[test]
fn no_way_out_is_special() {
    let transfer = std::fs::read_to_string(examples().join("transfer.later")).expect("it's there");
    let all = [
        ("with error(e) { print(\"caught\") }\nmilk find await", "milk find", vec!["milk find", "caught"]),
        (
            "nursery {\nspawn {\ndefer { print(\"told\") }\nloop { sleep(100) await }\n}\nkettle fill await\n}",
            "kettle fill",
            vec!["kettle fill", "sleep(100)", "told"],
        ),
        (&transfer, "transaction commit", vec!["transaction commit", "transaction rollback"]),
        (
            "let file = open(\"x\")\nloop {\nwith error(e) { continue }\nfile close\nbreak\n}",
            "file close",
            vec!["file close", "file close"],
        ),
    ];
    for (text, wrong, then) in all {
        let program = later::read(text).expect("it reads");
        assert_eq!(later::check(&program), Ok(()), "{text}");
        let heard = |breaks| -> Vec<String> {
            let ran = run(&program, &Meddling { breaks, ..Meddling::default() }, 1000);
            ran.world.heard.into_iter().map(|(_, said)| said).collect()
        };
        let first = heard([].into()).iter().position(|said| said == wrong).expect("it's said");
        assert_eq!(heard([first].into())[first..], then, "{text}");
    }
}

/// What's wrong, what it says, and what they'd have if they did as it says.
#[test]
fn a_message_says_what_to_write() {
    let all = [
        ("// tea", "A comment starts with `#`.", "# tea"),
        ("print(true && not false)", "Write `and` for this.", "print(true and not false)"),
        ("print(“hello”)", "Text goes between straight quotes, like `\"this\"`.", "print(\"hello\")"),
        ("let mut n = 1\nn += 1", "Write it out: `x = x + 1`.", "let mut n = 1\nn = n + 1"),
        ("sleep(1.5) await", "There are only whole numbers here.", "sleep(1) await"),
        ("let a = 2\nprint(a-a)", "A minus sign needs a space on each side.", "let a = 2\nprint(a - a)"),
        ("print([1][0])", "To look inside a list, write `.[0]`.", "print([1].[0])"),
        ("if 1 = 1 { print(1) }", "To see if two things are the same, write `==`.", "if 1 == 1 { print(1) }"),
        (
            "for x in [1] { print(x) }",
            "There's no `for`. A list can go to `each`, and `loop` goes round until a `break`.",
            "[1] each({ print })",
        ),
        ("kettle.fill await", "Use a space here, and not a `.`: `tap open`, not `tap.fill`.", "kettle fill await"),
        ("fill kettle", "The kettle goes first, and then what to do with it, like `tap open`.", "kettle fill await"),
        ("await kettle fill", "`await` goes after what it waits for, like `kettle fill await`.", "kettle fill await"),
        ("kettle boil", "I can't `boil` the kettle. There's `kettle fill`.", "kettle fill await"),
        ("kettle fill", "This takes a moment, and nobody's waiting for it. It needs an `await`.", "kettle fill await"),
        (
            "fn more(n) { n = n + 1 }",
            "`n` can't change. `let mut n = n` makes one that can.",
            "fn more(n) { let mut n = n; n = n + 1 }",
        ),
        ("n = 1", "There's no `n` yet. It would need to start as `let mut n`.", "let mut n = 1"),
        ("let match = 1", "`match` already means something, so it can't be a name.", "let the-match = 1"),
        (
            "tap open\ndefer { tap close }",
            "This takes a moment, and nobody's waiting for it. It needs an `await`.",
            "tap open\ndefer { tap close await }",
        ),
        ("light on\nprint(1)", "Nobody ever says `light off`.", "light on\ndefer { light off }\nprint(1)"),
        ("fn _ { 1 }", "`_` is for what you don't want, so a function can't have it for a name.", "fn one { 1 }"),
        (
            "print(\"{}\")",
            "There's nothing in this. To write the signs themselves, use `\\{` and `\\}`.",
            "print(\"\\{\\}\")",
        ),
        (
            "let flame = matchbox strike\nlet lights = [{ ring light(flame) }]",
            "This needs `flame`, so I can't lose sight of it in here.",
            "let flame = matchbox strike\nlet put-out = { flame blow-out }\nput-out()",
        ),
        (
            "print(1) print(2)",
            "`print` needs 1, not 2: what's before it on this line flows in too.",
            "print(1); print(2)",
        ),
        (
            "let file = open(\"x\")\ndefer { file close }\nfile close",
            "A `defer` deals with `file` at the end, so it can't be dealt with here.",
            "let file = open(\"x\")\ndefer { file close }",
        ),
        (
            "let file = open(\"x\")\nnursery {\nspawn { file read await }\nfile close\n}",
            "A child might still be using `file` here. Give the child a name, with `let child = spawn { .. }`. Write `defer { file close }` and then `defer { child await }`.",
            "let file = open(\"x\")\nnursery {\nlet child = spawn { file read await }\n(\ndefer { file close }\ndefer { child await }\nnil\n)\n}",
        ),
        (
            "let file = open(\"x\")\nnursery {\nlet reads = [1, 2] map({ spawn { file read await } })\nreads all await\nfile close\n}",
            "A child might still be using `file` here. I can't see anything that waits for it first. Put whatever started it in a `nursery { }` of its own, which waits for its children.",
            "let file = open(\"x\")\n(\ndefer { file close }\nnursery {\nlet reads = [1, 2] map({ spawn { file read await } })\nreads all await\n}\n)",
        ),
        (
            "let tx = db begin-transaction\ndefer { tx rollback await }\nnursery {\nlet child = spawn { tx execute(1) await }\ntx execute(2) await\n}",
            "`child` might still be using `tx` here. Wait for it first, with `child await`.",
            "let tx = db begin-transaction\ndefer { tx rollback await }\nnursery {\nlet child = spawn { tx execute(1) await }\nchild await\ntx execute(2) await\n}",
        ),
        (
            "let file = open(\"x\")\nnursery {\nlet child = spawn { file read await }\nspawn { child await; file close }\n}",
            "This child only borrowed `file`, so it can't `close` it.",
            "let file = open(\"x\")\nnursery {\nspawn { defer { file close }; file read await }\n}",
        ),
        (
            "let file = open(\"x\")\n(\nwith error(e) { print(e) }\nfile close\n)\nfile close",
            "`file` has already been dealt with.",
            "let file = open(\"x\")\n(\nwith error(e) { print(e) }\nfile close\n)",
        ),
        (
            "let tx = db begin-transaction\ntx execute((tx commit await; \"late\")) await",
            "`tx` has already been dealt with.",
            "let tx = db begin-transaction\ntx commit await",
        ),
        (
            "let sock = listen(\"x\")\ndefer { sock shutdown await }\n[sock accept, sleep(1000)] race await",
            "If this loses, nobody has the connection. To give up after a while, write `sock accept within(1000) await`.",
            "let sock = listen(\"x\")\ndefer { sock shutdown await }\nlet call = sock accept within(1000) await\ndefer { call close await }",
        ),
        (
            "let tx = db begin-transaction\nwith cancel() { tx rollback await }\nwith error(e) { tx rollback await; throw(e) }\ntx commit await\nsleep(1) await",
            "If this goes wrong, it's too late for `tx rollback`: `tx commit` has already dealt with it. Put the `with` and what it's for in `( )` that end straight after that.",
            "let tx = db begin-transaction\n(\nwith cancel() { tx rollback await }\nwith error(e) { tx rollback await; throw(e) }\ntx commit await\n)\nsleep(1) await",
        ),
    ];
    for (wrong, says, right) in all {
        let said = faults(wrong);
        assert!(said.iter().any(|fault| fault.message == says), "{wrong}\nsays {said:?}");
        assert_eq!(faults(right), [], "{right}");
    }
}

fn faults(text: &str) -> Vec<later::Fault> {
    later::read(text).and_then(|program| later::check(&program)).err().unwrap_or_default()
}

/// Whatever comes to a function can be called straight away, if there's no space before the `(`.
#[test]
fn anything_can_be_called() {
    let add = "let adds = [{ + 1 }, fn(a, b) { a + b }]\n";
    for (call, comes_to) in [("(adds.[0])(4)", "5"), ("adds.[1](2, 3)", "5"), ("({ { 5 } })()()", "5")] {
        let text = format!("{add}print({call})");
        let program = later::read(&text).expect("it reads");
        assert_eq!(later::check(&program), Ok(()), "{text}");
        assert_eq!(run(&program, &Meddling::default(), 100).world.heard[0].1, comes_to, "{text}");
    }
    assert_eq!(faults(&format!("{add}adds.[0] (4)"))[0].message, "I didn't expect `(` here.");
}

/// It never says to write what's been written, and it says what's true of this program. Doing as it says is enough.
#[test]
fn a_message_can_be_followed() {
    let reading = |waits: &str| {
        format!(
            "let file = open(\"x\")\nfn wait(c) {{ c await }}\nnursery {{\nlet a = spawn {{ file read await }}\nlet b = spawn {{ file read await }}\n(\n{waits}\nnil\n)\n}}"
        )
    };
    let after_this = "`defer`s run last to first, so `defer { a await }` goes after `defer { file close }`.";
    let both = "`a` and `b` might still be using `file` here. `defer`s run last to first, so `defer { a await }` and `defer { b await }` go after `defer { file close }`.";
    let round = "The child from the last time round might still be using `tx` here. Put whatever started it in a `nursery { }` of its own, which waits for its children.";
    let all = [
        (reading("defer { file close }\ndefer { [a, b] all await }"), both.to_string()),
        (reading("defer { a await }\ndefer { b await }\ndefer { file close }"), both.into()),
        (reading("defer { file close }\ndefer { b await }"), format!("`a` might still be using `file` here. {after_this}")),
        (
            reading("defer { file close }\ndefer { b await }\ndefer { wait(a) }"),
            format!("`a` might still be using `file` here. {after_this}"),
        ),
        (
            reading("defer { file close }\ndefer { b await }\ndefer { a await }").replace("let a = spawn", "let mut a = nil\na = spawn"),
            format!("A child might still be using `file` here. `a` can change, so I can't tell that it's this child. Use a `let` without the `mut`. {after_this}"),
        ),
        // There's no `defer` on this file: it's all in one, and so is what goes wrong.
        (
            "defer {\nlet file = open(\"a\")\n(\nwith error(e) { file close; throw(e) }\nfile close\nsleep(1) await\n)\n}".into(),
            "If this goes wrong, it's too late for `file close`: `file close` has already dealt with it. Put the `with` and what it's for in `( )` that end straight after that.".into(),
        ),
        (
            "let tx = db begin-transaction\nwith cancel() { tx rollback await }\nwith error(e) { tx rollback await; throw(e) }\nnursery {\nspawn { sleep(1) await }\ntx commit await\n}".into(),
            "If a child goes wrong here, it's too late for `tx rollback`: `tx commit` has already dealt with it. Wait until the `nursery` is over, and then `tx commit`.".into(),
        ),
        (
            "nursery {\nlet a = spawn { sleep(1) await }\nwith error(e) {\nlet log = open(\"y\")\nnursery {\nlet b = spawn { log read await }\nlog close\n}\n}\nsleep(1) await\n}".into(),
            "`b` might still be using `log` here. Write `defer { log close }` and then `defer { b await }`.".into(),
        ),
        (
            "let file = open(\"x\")\ndefer { file read await }\ndefer { file close }".into(),
            "`defer`s run last to first, so `file close` comes before this. Put this one after it.".into(),
        ),
        (
            "let file = open(\"x\")\ndefer { file close }\ndefer { file close }".into(),
            "Another `defer` has already dealt with `file`.".into(),
        ),
        (
            "let tx = db begin-transaction\ndefer { tx rollback await }\nnursery { [1, 2] each({ spawn { tx execute(1) await } }) }".into(),
            round.into(),
        ),
        (
            "let sock = listen(\"x\")\nsock close".into(),
            "`sock` is a socket, and I can't `close` that. There's `sock accept` and `sock shutdown`.".into(),
        ),
    ];
    for (text, says) in all {
        let said = faults(&text);
        assert!(said.iter().any(|fault| fault.message == says), "{text}\nsays {said:?}");
    }
    let followed = [
        reading("defer { file close }\ndefer { a await }\ndefer { b await }"),
        "let tx = db begin-transaction\n(\nwith cancel() { tx rollback await }\nwith error(e) { tx rollback await; throw(e) }\nnursery {\nspawn { sleep(1) await }\n}\ntx commit await\n)".into(),
        "let tx = db begin-transaction\ndefer { tx rollback await }\n[1, 2] each({ nursery { spawn { tx execute(1) await } } })".into(),
        "let tx = db begin-transaction\nnursery {\nlet a = spawn { tx execute(1) await }\n(\nwith cancel() { defer { tx rollback await }; defer { a await } }\nwith error(e) { defer { tx rollback await }; defer { a await }; throw(e) }\na await\ntx commit await\n)\n}".into(),
    ];
    for text in followed {
        assert_eq!(faults(&text), [], "{text}");
    }
}

/// In a nursery, it's the first line where it would happen, and its `}` is where it waits for the children.
#[test]
fn a_message_is_about_the_right_line() {
    let all = [
        (
            "nursery {\ntap open\nprint(1)\nkettle fill await\ntap close await\n}",
            "line 4: If it's stopped here, nobody says `tap close`. (from line 2)",
        ),
        (
            "light on\nnursery {\nspawn { milk find await }\nkettle fill await\n}\nlight off",
            "line 4: If it's stopped here, nobody says `light off`. (from line 1)",
        ),
        (
            "light on\nnursery {\nspawn { milk find await }\n}\nlight off",
            "line 4: If it's stopped here, nobody says `light off`. (from line 1)",
        ),
        (
            "light on\nnursery {\nwith cancel() { light off }\nspawn { milk find await }\nkettle fill await\n}\nlight off",
            "line 5: If this goes wrong, nobody says `light off`. (from line 1)",
        ),
        (
            "light on\nnursery {\nwith cancel() { light off }\nspawn { throw(1) }\n}\nlight off",
            "line 5: If a child goes wrong here, nobody says `light off`. (from line 1)",
        ),
        (
            "fn down(n) { if n == 0 { return }; down(n - 1) }\nlight on\nwith error(e) { light off; throw(e) }\ndown(3)\nlight off",
            "line 1: If it's stopped here, nobody says `light off`. (from line 2)",
        ),
        (
            "fn down() { down() }\nlight on\nwith cancel() { light off }\ndown()\nlight off",
            "line 1: If this goes wrong, nobody says `light off`. (from line 2)",
        ),
        (
            "nursery {\nlet child = spawn { sleep(1) await }\nlight on\nwith error(e) { light off; throw(e) }\nchild await\nlight off\n}",
            "line 5: If it's stopped here, nobody says `light off`. (from line 3)",
        ),
        (
            "nursery {\nlet child = spawn { sleep(1) await }\nlight on\nwith cancel() { light off }\nchild await\nlight off\n}",
            "line 5: If this goes wrong, nobody says `light off`. (from line 3)",
        ),
        // A child that's been stopped gives nothing, and the `let` is the first to use that.
        (
            "nursery {\nlet child = spawn { sleep(1) await }\nlight on\nwith cancel() { light off }\nlet x = (with error(e) { nil }; child await)\nlight off\n}",
            "line 5: If this goes wrong, nobody says `light off`. (from line 3)",
        ),
        // A child in an `all` can go wrong, or a stop can come, when everything else in it is done.
        (
            "nursery {\nlet child = spawn { sleep(1) await }\nlight on\nwith cancel() { light off }\n[child, tap close] all await\nlight off\n}",
            "line 5: If this goes wrong, nobody says `light off`. (from line 3)",
        ),
        (
            "nursery {\nlet child = spawn { sleep(1) await }\nlight on\nwith error(e) { light off; throw(e) }\n[child, tap close] all await\nlight off\n}",
            "line 5: If it's stopped here, nobody says `light off`. (from line 3)",
        ),
        // It's the `race` that could get to the handler too soon, and not the `cancel`, which can't go wrong.
        (
            "let file = open(\"a\")\nnursery {\nlet reading = spawn { file read await }\n(\nwith cancel() { defer { file close }; reading await }\nwith error(e) { file close; throw(e) }\n[reading, sleep(9)] race await\nreading cancel\nreading await\nfile close\n)\n}",
            "line 7: If this goes wrong, it's too soon for `file close`: `reading` might still be using it. Write `defer { file close }` and then `defer { reading await }`. (from line 3)",
        ),
        // It's between the two handlers, and the last line is innocent.
        (
            "let file = open(\"a\")\nnursery {\nlet a = spawn { file read await }\n(\nwith cancel() { defer { file close }; a await }\nwith error(e) { defer { file close }; a await; throw(e) }\nsleep(1) await\na await\nfile close\n)\n}",
            "line 6: If it's stopped here, it's too late for `file close`: a `defer` deals with `file` first. (from line 5)\nline 7: If this goes wrong, it's too soon for `file close`: `a` might still be using it. `defer`s run last to first, so `defer { a await }` goes after `defer { file close }`. (from line 3)",
        ),
        (
            "let a = open(\"a\")\ndefer { a close }\nlet b = a\nb read await\nb close",
            "line 2: `a` has already been moved to `b`. (from line 3)",
        ),
        (
            "let a = open(\"a\")\ndefer { a close }\nnursery {\nspawn {\nlet file = a\ndefer { file close }\nfile read await\n}\n}",
            "line 2: `a` has already been moved to `file`. (from line 5)",
        ),
        // Handed over, it's the child's to put away on every way out, and lending it to another isn't that.
        (
            "let file = open(\"a\")\nlet k = 1\nnursery {\nspawn {\nif k == 1 { spawn { file read await } } else { file close }\n}\n}",
            "line 1: It can get to the end, and nobody's said `file close`.",
        ),
        // On the way out by a `break`, a nursery still waits.
        (
            "loop {\nlight on\nwith error(e) { light off; throw(e) }\nnursery {\nspawn { sleep(1) await }\nbreak\n}\n}\nlight off",
            "line 7: If it's stopped here, nobody says `light off`. (from line 2)",
        ),
        (
            "loop {\nlight on\nwith cancel() { light off }\nnursery {\nspawn { sleep(1) await }\nbreak\n}\n}\nlight off",
            "line 7: If a child goes wrong here, nobody says `light off`. (from line 2)",
        ),
    ];
    for (text, says) in all {
        let said: Vec<String> = faults(text).iter().map(|fault| fault.show(text)).collect();
        assert_eq!(said.join("\n"), says, "{text}");
    }
}

/// Whoever marks somebody as stopped, everyone that reaches is told there and then, however long they'd have been.
#[test]
fn a_stop_reaches_everyone_at_once() {
    let long = "spawn { sleep(100000) await }";
    let all = [
        format!("nursery {{\n{long}\nkettle fill await\n}}"),
        format!("nursery {{\n{long}\nthrow(1)\n}}"),
        format!("nursery {{\n{long}\nspawn {{ throw(1) }}\n}}"),
        // Whoever it is stops themselves, and then somebody they belong to.
        format!("let mut me = nil\nnursery {{ me = spawn {{ nursery {{ {long}; sleep(1) await; me cancel }} }} }}"),
        format!(
            "let mut up = nil\nnursery {{ up = spawn {{ nursery {{ spawn {{ nursery {{ {long}; sleep(1) await; up cancel }} }} }} }} }}"
        ),
        format!("nursery {{ [spawn {{ nursery {{ {long} }} }}, sleep(1)] race await }}"),
    ];
    for text in all {
        let program = later::read(&text).expect("it reads");
        assert_eq!(later::check(&program), Ok(()), "{text}");
        let wrong = if text.contains("kettle") { Some(0) } else { None };
        let ran = run(&program, &Meddling { breaks: wrong.into_iter().collect(), ..Meddling::default() }, 1000);
        assert!(ran.end.is_some() && ran.world.now < 10_000, "it took {}:\n{text}", ran.world.now);
    }
}

/// When everyone's waiting for each other, whoever's told is in the ring, and isn't waiting for a child of their own.
#[test]
fn only_one_in_the_ring_is_told() {
    let told = |name: &str| format!("with error(e) {{ print(\"{name} told\") }}");
    let all = [
        (
            format!(
                "let mut c = nil\nnursery {{\nlet mine = spawn {{\nsleep(1) await\nnursery {{ spawn {{ {}; c await }} }}\n}}\nc = mine\n[mine] all await\nprint(\"fine\")\n}}",
                told("d")
            ),
            ["d told", "fine"].to_vec(),
        ),
        (
            format!(
                "let mut b = nil\nnursery {{\nlet a = spawn {{ b await }}\nspawn {{ {}; a await }}\nb = spawn {{ {}; a await }}\n}}",
                told("bystander"),
                told("b")
            ),
            ["b told"].to_vec(),
        ),
    ];
    for (text, says) in all {
        let program = later::read(&text).expect("it reads");
        assert_eq!(later::check(&program), Ok(()), "{text}");
        let ran = run(&program, &Meddling::default(), 1000);
        let printed: Vec<&str> = ran.world.printed.iter().map(|at| &*ran.world.heard[*at].1).collect();
        assert_eq!(printed, says, "{text}");
        assert!(matches!(ran.end, Some(End::Done(_))), "{text}");
    }
}

/// What's lent can be used, and comes back. Each of these is nearly right, and would leave something out, or use what's gone.
#[test]
fn what_is_lent_comes_back() {
    let opened = "let file = open(\"x\")\nnursery {\nlet one = spawn { file read await }\n";
    let early = |handler: &str, waits: &str| {
        format!(
            "{opened}(\nwith cancel() {{ {handler} }}\nwith error(e) {{ file close; throw(e) }}\n{waits}\nfile close\n)\n}}"
        )
    };
    let waited = "defer { file close }; one await";
    let still = "still be using";
    let both = "let tx = db begin-transaction\ndefer { tx rollback await }\nnursery {\n";
    let sharing = "might still be using `tx` here.";
    let says = |text: &str, wanted: &str| {
        let said = faults(text);
        assert!(said.iter().any(|fault| fault.message.contains(wanted)), "{text}\nsays {said:?}");
    };
    let refused = [
        // Stopped while it waits, it doesn't know that the child's done.
        (early("file close", "one await"), still),
        (early(waited, "nil"), still),
        (early(waited, "[one, sleep(10)] race await"), still),
        // One that began at the same place is a different child.
        (early(waited, "one await\nlet two = spawn { file read await }\none await"), still),
        (
            early(waited, "one await\nlet two = reads(file)\none await").replace(
                "let one = spawn { file read await }",
                "fn reads(f) { spawn { f read await } }\nlet one = reads(file)",
            ),
            still,
        ),
        // If `sleep` goes wrong, nobody's waiting for the child any more.
        (early(waited, "[one, sleep(10)] all await"), still),
        // A function doesn't know which child it's waiting for.
        (early(waited, "let wait = { one await }\nwait()"), still),
        (format!("{both}spawn {{ tx execute(1) await }}\nspawn {{ tx execute(2) await }}\n}}"), sharing),
        (format!("{both}spawn {{ tx execute(1) await }}\ntx execute(2) await\n}}"), sharing),
        // A child's own child can be there when it's gone, however it was spawned.
        (format!("{both}let a = spawn {{ spawn {{ tx execute(1) await }} }}\na await\ntx execute(2) await\n}}"), sharing),
        (
            format!("{both}fn lend(f) {{ spawn {{ f() }} }}\nlet a = spawn {{ spawn {{ lend({{ tx execute(1) await }}) }} }}\n[a] all await\ntx execute(2) await\n}}"),
            sharing,
        ),
        (
            "nursery {\nlet file = open(\"x\")\nlet a = spawn { spawn { sleep(1) await; file read await } }\n(\ndefer { file close }\ndefer { a await }\nnil\n)\n}".into(),
            still,
        ),
        // Told that everyone's waiting for each other, it doesn't know that the child's done.
        (
            "let tx = db begin-transaction\ndefer { tx rollback await }\nlet mut other = nil\nnursery {\nlet first = spawn { other await; tx execute(1) await }\nother = spawn {\n( with error(e) { nil }; first await )\nspawn { tx execute(2) await }\n}\n}".into(),
            sharing,
        ),
        // `old` remembers a child that's gone, and `new` began in the same place.
        (
            format!("{both}fn go(f) {{ spawn {{ f() }} }}\nlet old = ( let t = go({{ nil }}); {{ t await; tx execute(1) await }} )\nlet new = go({{ tx execute(2) await }})\nold()\n}}"),
            sharing,
        ),
        // It's lent by naming a function that uses it, and by writing one down.
        (
            "let tx = db begin-transaction\ndefer { tx rollback await }\nlet g = { tx execute(1) await }\nnursery {\nlet a = spawn { g() }\na await\nspawn { g() }\ntx execute(2) await\n}".into(),
            sharing,
        ),
        (
            "let tx = db begin-transaction\ndefer { tx rollback await }\nlet file = open(\"x\")\ndefer { file close }\nfn go(f) { f() }\nnursery {\nfn uses() { let look = { file read await }; spawn { go({ tx execute(1) await }) } }\nlet a = uses()\na await\nspawn { file read await }\nuses()\ntx execute(2) await\n}".into(),
            sharing,
        ),
        (
            "let tx = db begin-transaction\ndefer { [tx execute(1), tx rollback] all await }".into(),
            "Something else here might still be using `tx`.",
        ),
        (
            "let tx = db begin-transaction\n[1, 2] each({ tx rollback await })".into(),
            "This needs `tx`, which has already been dealt with.",
        ),
        (
            "let a = listen(\"a\")\ndefer { a shutdown await }\n[a accept, a accept] all await".into(),
            "If another of these goes wrong, nobody has the connection that this gives.",
        ),
        (
            "nursery {\nlet one = spawn { open(\"x\") }\nlet file = one await\nfile close\n}".into(),
            "A child can't leave the file behind when it goes.",
        ),
        ("tap open\ndefer { tap close within(10) await }".into(), "What's being put away can't be given up on."),
        (
            "defer { [tap close, light off] all }\ntap open".into(),
            "This takes a moment, and nobody's waiting for it. It needs an `await`.",
        ),
    ];
    for (text, wanted) in refused {
        says(&text, wanted);
    }
    // Whatever goes wrong, these wait for both of them, so it can only be too soon on the way to the end.
    let two = |children: &str, waits: &str| {
        let handlers = "with cancel() { defer { file close }; defer { one await }; two await }\nwith error(e) { defer { file close }; defer { one await }; defer { two await }; throw(e) }";
        format!("let file = open(\"x\")\nnursery {{\n{children}\n(\n{handlers}\n{waits}\nfile close\n)\n}}")
    };
    let reads = "fn reads(f) { spawn { f read await } }\nlet one = reads(file)\nlet two = reads(file)";
    for text in [
        two(reads, "one await"),
        two(reads, "two await"),
        two(reads, "one await\none await"),
        two(reads, "[one, two] race await"),
        two(reads, "one await\nlet wait = { two await }\nwait()"),
        // `one` is used once the child it remembers has gone, and `two` has begun in the same place.
        two(
"fn kept(use, how) { let child = spawn { use() }; how(child) }\nlet one = kept({ nil }, { as child; { child await } })\nlet two = kept({ file read await }, { as child; child })",
            "one()",
        )
        .replace("one await", "one()"),
        // These have been followed before, with everything as it was.
        two(
            "fn uses(f) { spawn { [1] each({ f read await }) } }\nlet one = uses(file)\none await\nlet two = uses(file)",
            "nil",
        ),
        two(
            "let look = { file read await }\nfn uses(f) { spawn { f() } }\nlet one = uses(look)\none await\nlet two = uses(look)",
            "nil",
        ),
    ] {
        says(&text, still);
    }
    let apart = "let one = spawn { file read await }\nlet two = spawn { file read await }";
    let tidy = |waits: &str| {
        format!(
            "let file = open(\"x\")\nnursery {{\n{apart}\n(\ndefer {{ file close }}\ndefer {{ one await }}\ndefer {{ two await }}\n{waits}\n)\n}}"
        )
    };
    let start = [
        tidy("[one, two, sleep(9)] race await\none cancel\none await"),
        // With a nursery of its own, a child can't go before its children do.
        format!("{both}let a = spawn {{ nursery {{ spawn {{ tx execute(1) await }} }} }}\na await\ntx execute(2) await\n}}"),
        "nursery {\n( defer { spawn { sleep(1) await } }; nil )\n}".into(),
        format!("nursery {{\n{}nil{}\n}}", "spawn { nil }; spawn { ".repeat(18), " }".repeat(18)),
        two(apart, "one await\ntwo await"),
        two(apart, "[one, two] all await"),
        "let file = open(\"x\")\ndefer { file close }\nnursery {\nlet mut n = 0\nloop {\nif n == 3 { break }\nn = n + 1\nspawn { file read await }\n}\n}".into(),
        "light on\ndefer { light off }\nnursery {\nfn go(n) { spawn { sleep(1) await }; if n > 0 { go(n - 1) } }\ngo(3)\n}".into(),
        early(waited, "one await"),
        early(waited, "[one, sleep(10)] all await")
            .replace("{ file close; throw(e) }", "{ defer { file close }; defer { one await }; throw(e) }"),
        early(waited, "one await\nlet two = spawn { 1 }\ntwo await"),
        format!("{both}let one = spawn {{ tx execute(1) await }}\none await\ntx execute(2) await\n}}"),
    ];
    for text in start {
        assert_eq!(faults(&text), [], "{text}");
    }
}

/// Each of these once went on for ever, or was too much for the stack.
#[test]
fn what_is_too_much_is_refused() {
    let twice = "fn f(n, g) { if n == 0 { g() } else { f(n - 1, { g() }); f(n - 1, { g() }) } }\nf(1, { 1 })";
    let refused = [
        (twice.into(), "There are too many ways through this for me to follow."),
        ("defer { nil }\n".repeat(3000), "I can only keep 100 of these for the end of one block."),
        ("\"{".repeat(100_000), "This is nested too deep for me."),
        (format!("print{}", "()".repeat(3000)), "This is nested too deep for me."),
    ];
    for (text, says) in refused {
        assert_eq!(faults(&text).first().map(|fault| &*fault.message), Some(says));
    }
}

// =============================================================================
// PHASE 1: Basic Expressions
// =============================================================================

#[test]
fn test_integer_literal() {
    // A program that is just an integer literal should evaluate to that integer
    expect_output("int_literal.later", "42");
}

#[test]
fn test_negative_integer() {
    expect_output("int_negative.later", "-17");
}

#[test]
fn test_addition() {
    expect_output("add.later", "5");
}

#[test]
fn test_subtraction() {
    expect_output("sub.later", "3");
}

#[test]
fn test_multiplication() {
    expect_output("mul.later", "12");
}

#[test]
fn test_division() {
    expect_output("div.later", "4");
}

#[test]
fn test_arithmetic_precedence() {
    // Following Raro's "running arithmetic" style,
    // 1 + 2 * 3 = (1 + 2) * 3 = 9, NOT 1 + (2 * 3) = 7
    expect_output("precedence.later", "9");
}

#[test]
fn test_parentheses_override_precedence() {
    // Parentheses should allow traditional precedence when needed
    expect_output("parens.later", "7");
}

// =============================================================================
// PHASE 1: Let Bindings
// =============================================================================

#[test]
fn test_let_binding() {
    expect_output("let_simple.later", "42");
}

#[test]
fn test_let_binding_used_in_expression() {
    expect_output("let_use.later", "10");
}

#[test]
fn test_inline_binding_with_as() {
    // Raro-style inline binding: `1 + 2 as x`
    expect_output("as_binding.later", "6");
}

#[test]
fn test_kebab_case_identifier() {
    expect_output("kebab_case.later", "42");
}

#[test]
fn test_kebab_case_not_subtraction() {
    // `a-b` is one identifier, `a - b` is subtraction
    expect_output("kebab_vs_sub.later", "3");
}

// =============================================================================
// PHASE 1: Functions
// =============================================================================

#[test]
fn test_fn_definition_and_call() {
    expect_output("fn_simple.later", "5");
}

#[test]
fn test_fn_with_params() {
    expect_output("fn_params.later", "7");
}

#[test]
fn test_fn_implicit_return() {
    // Last expression is returned implicitly
    expect_output("fn_implicit_return.later", "10");
}

#[test]
fn test_anonymous_fn() {
    expect_output("fn_anon.later", "9");
}

#[test]
fn test_fn_single_expression() {
    // fn add(a, b) a + b  (no braces)
    expect_output("fn_expr.later", "8");
}

// =============================================================================
// PHASE 1: Objects and Lists
// =============================================================================

#[test]
#[ignore = "Waits for objects"]
fn test_object_literal() {
    expect_output("object.later", "5");
}

#[test]
#[ignore = "Waits for objects"]
fn test_object_access() {
    expect_output("object_access.later", "42");
}

#[test]
fn test_list_literal() {
    expect_output("list.later", "[1, 2, 3]");
}

#[test]
fn test_list_index() {
    expect_output("list_index.later", "2");
}

#[test]
#[ignore = "Waits for objects"]
fn test_object_spread() {
    expect_output("object_spread.later", "{ a: 1, b: 2, c: 3 }");
}

#[test]
fn test_list_spread() {
    expect_output("list_spread.later", "[1, 2, 3, 4, 5]");
}

// =============================================================================
// PHASE 2: Linear Types - Errors
// =============================================================================

#[test]
fn test_linear_unused_value_error() {
    // A linear value that is never consumed should be a compile error
    expect_error("linear_unused.later", "Nobody ever says `file close`");
}

#[test]
fn test_linear_use_after_consume_error() {
    // Using a linear value after it's been consumed should error
    expect_error("linear_use_after_consume.later", "`file` has already been dealt with");
}

#[test]
fn test_linear_consumed_ok() {
    // Properly consuming a linear value should work
    expect_output("linear_ok.later", "done");
}

#[test]
fn test_linear_conditional_consume_error() {
    // Linear value consumed in only one branch should error
    expect_error("linear_conditional.later", "It can get to the end, and nobody's said `file close`");
}

#[test]
fn test_linear_both_branches_ok() {
    // Linear value consumed in both branches should work
    expect_output("linear_both_branches.later", "done");
}

// =============================================================================
// PHASE 2: Borrowing
// =============================================================================

#[test]
#[ignore = "Waits for objects"]
fn test_borrow_read() {
    // Borrowing should allow read access without consuming
    expect_output("borrow_read.later", "42");
}

#[test]
fn test_borrow_then_consume() {
    // After borrow ends, owner can still consume
    expect_output("borrow_then_consume.later", "done");
}

#[test]
fn test_borrow_while_borrowed_error() {
    // Can't consume while borrowed
    expect_error(
        "borrow_consume_while_borrowed.later",
        "`borrowed` needs `resource`, which has already been dealt with.",
    );
}

// =============================================================================
// PHASE 3: Effects
// =============================================================================

#[test]
#[ignore = "Waits for effects"]
fn test_effect_send_handle() {
    expect_output("effect_simple.later", "Hello, World!");
}

#[test]
#[ignore = "Waits for effects"]
fn test_effect_continue_with() {
    expect_output("effect_continue.later", "100");
}

#[test]
#[ignore = "Waits for effects"]
fn test_effect_propagates() {
    // Unhandled effects propagate up
    expect_error("effect_unhandled.later", "effect 'ask' is not handled");
}

#[test]
#[ignore = "Waits for effects"]
fn test_effect_generator() {
    // Yield effect for generators
    expect_output("generator.later", "[0, 1, 2, 3, 4]");
}

// =============================================================================
// PHASE 4: Cancellation
// =============================================================================

#[test]
fn test_cancel_cleanup_runs() {
    // When cancelled, cleanup for linear values must run
    expect_output("cancel_cleanup.later", "cleanup ran");
}

#[test]
fn test_cancel_nested_cleanup() {
    // Nested scopes clean up in reverse order
    expect_output("cancel_nested.later", "inner cleanup\nouter cleanup");
}

#[test]
fn test_cancel_propagates_to_children() {
    // Cancelling a parent cancels children
    expect_output("cancel_children.later", "child cancelled\nparent cancelled");
}

// =============================================================================
// PHASE 5: Structured Concurrency
// =============================================================================

#[test]
fn test_spawn_and_await() {
    expect_output("spawn_await.later", "42");
}

#[test]
fn test_all_combinator() {
    expect_output("all.later", "[1, 2, 3]");
}

#[test]
fn test_race_combinator() {
    // First to complete wins, others cancelled
    expect_output("race.later", "slow cancelled\nslower cancelled\nfirst");
}

#[test]
fn test_all_one_fails_cancels_others() {
    expect_output("all_fail.later", "error: task 2 failed\ncleanup: task 1\ncleanup: task 3");
}

// =============================================================================
// PHASE 6: Fallible Cleanup
// =============================================================================

#[test]
fn test_cleanup_can_fail() {
    expect_output("cleanup_fail.later", "cleanup failed: disk error\nresource abandoned");
}

#[test]
fn test_cleanup_retry() {
    expect_output("cleanup_retry.later", "retry 1\nretry 2\ncleanup succeeded");
}

// =============================================================================
// PHASE 7: Multistage
// =============================================================================

#[test]
#[ignore = "Waits for stages"]
fn test_comptime_evaluation() {
    // Expression marked as comptime should be evaluated at build
    expect_output("comptime.later", "120"); // 5! computed at compile time
}

#[test]
#[ignore = "Waits for stages"]
fn test_startup_config() {
    // Startup stage ingests config
    expect_output("startup.later", "configured: production");
}

// =============================================================================
// PHASE 1: Control Flow
// =============================================================================

#[test]
fn test_if_true() {
    expect_output("if_true.later", "yes");
}

#[test]
fn test_if_false() {
    expect_output("if_false.later", "no");
}

#[test]
fn test_if_else_if() {
    expect_output("if_else_if.later", "middle");
}

#[test]
fn test_if_expression_value() {
    // if/else is an expression that returns a value
    expect_output("if_expr.later", "10");
}

#[test]
fn test_loop_basic() {
    expect_output("loop_basic.later", "5");
}

#[test]
fn test_loop_break_with_value() {
    expect_output("loop_break_value.later", "42");
}

#[test]
fn test_loop_continue() {
    expect_output("loop_continue.later", "[1, 3, 5, 7, 9]");
}

// =============================================================================
// PHASE 1: Pattern Matching
// =============================================================================

#[test]
#[ignore = "Waits for taking things apart by shape"]
fn test_let_destructure_list() {
    expect_output("pattern_list.later", "6");
}

#[test]
#[ignore = "Waits for taking things apart by shape"]
fn test_let_destructure_object() {
    expect_output("pattern_object.later", "30");
}

#[test]
#[ignore = "Waits for taking things apart by shape"]
fn test_let_destructure_nested() {
    expect_output("pattern_nested.later", "42");
}

#[test]
#[ignore = "Waits for taking things apart by shape"]
fn test_let_destructure_spread_list() {
    expect_output("pattern_spread_list.later", "[2, 3, 4]");
}

#[test]
#[ignore = "Waits for taking things apart by shape"]
fn test_let_destructure_spread_object() {
    expect_output("pattern_spread_object.later", "{ b: 2, c: 3 }");
}

#[test]
#[ignore = "Waits for taking things apart by shape"]
fn test_fn_param_destructure() {
    expect_output("pattern_fn_param.later", "15");
}

#[test]
#[ignore = "Waits for taking things apart by shape"]
fn test_pattern_wildcard() {
    // _ discards a value (important for linear types!)
    expect_output("pattern_wildcard.later", "kept");
}

// =============================================================================
// PHASE 1: Mutability
// =============================================================================

#[test]
fn test_mut_variable() {
    expect_output("mut_basic.later", "10");
}

#[test]
fn test_mut_reassign() {
    expect_output("mut_reassign.later", "20");
}

#[test]
fn test_immutable_reassign_error() {
    expect_error("immutable_reassign.later", "`x` can't change");
}

#[test]
fn test_mut_in_loop() {
    expect_output("mut_loop.later", "55");
}

// =============================================================================
// PHASE 1: Comments and Edge Cases
// =============================================================================

#[test]
fn test_empty_file() {
    // Empty file should produce no output (or unit value)
    expect_output("empty.later", "");
}

#[test]
fn test_comments_ignored() {
    expect_output("comments.later", "42");
}

#[test]
fn test_trailing_comma_list() {
    expect_output("trailing_comma_list.later", "[1, 2, 3]");
}

#[test]
#[ignore = "Waits for objects"]
fn test_trailing_comma_object() {
    expect_output("trailing_comma_object.later", "{ a: 1, b: 2 }");
}

#[test]
fn test_trailing_comma_fn_params() {
    expect_output("trailing_comma_fn.later", "6");
}

#[test]
fn test_multiline_expression() {
    expect_output("multiline.later", "10");
}

// =============================================================================
// PHASE 1: Booleans and Comparisons
// =============================================================================

#[test]
fn test_boolean_true() {
    expect_output("bool_true.later", "true");
}

#[test]
fn test_boolean_false() {
    expect_output("bool_false.later", "false");
}

#[test]
fn test_boolean_and() {
    expect_output("bool_and.later", "false");
}

#[test]
fn test_boolean_or() {
    expect_output("bool_or.later", "true");
}

#[test]
fn test_boolean_not() {
    expect_output("bool_not.later", "true");
}

#[test]
fn test_comparison_eq() {
    expect_output("cmp_eq.later", "true");
}

#[test]
fn test_comparison_neq() {
    expect_output("cmp_neq.later", "true");
}

#[test]
fn test_comparison_lt() {
    expect_output("cmp_lt.later", "true");
}

#[test]
fn test_comparison_lte() {
    expect_output("cmp_lte.later", "true");
}

#[test]
fn test_comparison_gt() {
    expect_output("cmp_gt.later", "true");
}

#[test]
fn test_comparison_gte() {
    expect_output("cmp_gte.later", "true");
}

// =============================================================================
// PHASE 1: Pipe Operator
// =============================================================================

#[test]
fn test_pipe_basic() {
    expect_output("pipe_basic.later", "5");
}

#[test]
fn test_pipe_chain() {
    expect_output("pipe_chain.later", "20");
}

// =============================================================================
// PHASE 2: Linear Types - Advanced
// =============================================================================

#[test]
#[ignore = "Waits for owned values inside objects, lists and a `mut`"]
fn test_linear_in_struct() {
    // Linear values in structs must all be consumed
    expect_output("linear_struct.later", "done");
}

#[test]
#[ignore = "Waits for owned values inside objects, lists and a `mut`"]
fn test_linear_struct_partial_consume_error() {
    expect_error("linear_struct_partial.later", "linear value `resources.b` was never consumed");
}

#[test]
#[ignore = "Waits for owned values inside objects, lists and a `mut`"]
fn test_linear_in_list() {
    // Linear values in lists must all be consumed
    expect_output("linear_list.later", "done");
}

#[test]
fn test_linear_loop_consume() {
    // Linear value created in loop must be consumed each iteration
    expect_output("linear_loop.later", "3 resources closed");
}

#[test]
fn test_linear_passed_to_fn() {
    // Passing linear value to function transfers ownership
    expect_output("linear_fn_transfer.later", "consumed in function");
}

#[test]
fn test_linear_returned_from_fn() {
    // Function can return linear value, caller must consume
    expect_output("linear_fn_return.later", "done");
}

#[test]
fn test_linear_fn_return_not_consumed_error() {
    expect_error("linear_fn_return_unused.later", "Nobody ever says `file close`");
}

// =============================================================================
// PHASE 3: Closures
// =============================================================================

#[test]
fn test_closure_capture() {
    expect_output("closure_capture.later", "15");
}

#[test]
fn test_closure_capture_mut() {
    expect_output("closure_capture_mut.later", "3");
}

#[test]
#[ignore = "closure_linear says a function can't mention a file, and closure_borrow and the callbacks say it can"]
fn test_closure_linear_capture_error() {
    // Can't capture linear value in closure (would allow multiple use)
    expect_error("closure_linear.later", "cannot capture linear value");
}

#[test]
#[ignore = "Waits for objects"]
fn test_closure_borrow_capture() {
    // Can capture borrow in closure
    expect_output("closure_borrow.later", "42");
}

// =============================================================================
// PHASE 4: Recursion
// =============================================================================

#[test]
fn test_recursive_factorial() {
    expect_output("factorial.later", "120");
}

#[test]
fn test_recursive_fibonacci() {
    expect_output("fibonacci.later", "55");
}

#[test]
fn test_mutual_recursion() {
    expect_output("mutual_recursion.later", "true");
}

// =============================================================================
// PHASE 5: Effect System - Advanced
// =============================================================================

#[test]
#[ignore = "Waits for effects"]
fn test_effect_multiple_handlers() {
    expect_output("effect_multi_handler.later", "a: 1, b: 2");
}

#[test]
#[ignore = "Waits for effects"]
fn test_effect_nested_handlers() {
    expect_output("effect_nested_handler.later", "inner handled");
}

#[test]
#[ignore = "Waits for effects"]
fn test_effect_rethrow() {
    expect_output("effect_rethrow.later", "outer caught: inner error");
}

#[test]
#[ignore = "Waits for effects"]
fn test_effect_finally() {
    // Cleanup runs even when effect propagates
    expect_output("effect_finally.later", "cleanup ran\nerror: boom");
}

// =============================================================================
// PHASE 5: Structured Concurrency - Advanced
// =============================================================================

#[test]
fn test_timeout() {
    expect_output("timeout.later", "timed out");
}

#[test]
fn test_nested_spawn() {
    expect_output("spawn_nested.later", "inner: 1\nouter: 2");
}

#[test]
fn test_spawn_with_linear_resource() {
    // Spawned task can own linear resources
    expect_output("spawn_linear.later", "resource cleaned up");
}

#[test]
fn test_task_cancel_during_cleanup() {
    // Cancellation during cleanup should complete cleanup
    expect_output("cancel_during_cleanup.later", "cleanup complete");
}

// =============================================================================
// PHASE 8: Memory Size Tracking
// =============================================================================

#[test]
#[ignore = "Waits for sizes"]
fn test_size_annotation() {
    expect_output("size_annotate.later", "size: 16");
}

#[test]
#[ignore = "Waits for sizes"]
fn test_size_propagates() {
    // Size of struct is sum of field sizes (plus alignment)
    expect_output("size_struct.later", "size: 24");
}

#[test]
#[ignore = "Waits for sizes"]
fn test_size_bounded_list() {
    // List with max size annotation
    expect_output("size_bounded_list.later", "max size: 100");
}

// =============================================================================
// PHASE 1: Strings
// =============================================================================

#[test]
fn test_string_literal() {
    expect_output("string_literal.later", "hello world");
}

#[test]
fn test_string_escape() {
    expect_output("string_escape.later", "line1\nline2");
}

#[test]
fn test_string_concat() {
    expect_output("string_concat.later", "hello world");
}

#[test]
fn test_string_interpolation() {
    expect_output("string_interp.later", "value is 42");
}

#[test]
fn test_string_length() {
    expect_output("string_length.later", "5");
}

#[test]
fn test_string_index() {
    expect_output("string_index.later", "e");
}

// =============================================================================
// Error Messages - Quality
// =============================================================================

#[test]
fn test_error_undefined_variable() {
    expect_error("error_undefined.later", "I don't know `foo`");
}

#[test]
fn test_error_type_mismatch() {
    expect_error("error_type_mismatch.later", "Only text adds to text");
}

#[test]
fn test_error_wrong_arg_count() {
    expect_error("error_arg_count.later", "add needs 2 in the brackets, not 4");
}

#[test]
fn test_error_line_number() {
    // Error message should include line number
    expect_error("error_line_number.later", "line 5");
}

#[test]
fn test_error_syntax_unexpected_token() {
    expect_error("error_syntax.later", "Nothing flows into this from its left");
}

#[test]
fn test_error_unclosed_brace() {
    expect_error("error_unclosed_brace.later", "I need a `}` before this. (from line 2)");
}

#[test]
fn test_error_unclosed_bracket() {
    expect_error("error_unclosed_bracket.later", "I need a `]` or a `,` before this. (from line 2)");
}

#[test]
fn test_error_unclosed_paren() {
    expect_error("error_unclosed_paren.later", "I need a `)` before this. (from line 2)");
}

// =============================================================================
// Pattern Matching - Edge Cases
// =============================================================================

#[test]
#[ignore = "Waits for taking things apart by shape"]
fn test_pattern_list_length_mismatch() {
    expect_error("pattern_list_mismatch.later", "expected 3 elements, got 2");
}

#[test]
#[ignore = "Waits for taking things apart by shape"]
fn test_pattern_object_missing_key() {
    expect_error("pattern_object_missing.later", "missing key `z`");
}

#[test]
#[ignore = "Waits for taking things apart by shape"]
fn test_pattern_nested_failure() {
    expect_error("pattern_nested_fail.later", "pattern match failed");
}

// =============================================================================
// Negative Indices
// =============================================================================

#[test]
fn test_list_negative_index() {
    // Python-style negative indexing
    expect_output("list_negative_index.later", "3");
}

#[test]
fn test_string_negative_index() {
    expect_output("string_negative_index.later", "o");
}

// =============================================================================
// Edge Cases
// =============================================================================

#[test]
fn test_deeply_nested_structure() {
    expect_output("nested_deep.later", "100");
}

#[test]
fn test_many_params() {
    // Function with many parameters
    expect_output("many_params.later", "55");
}

#[test]
#[ignore = "Waits for objects"]
fn test_empty_object() {
    expect_output("empty_object.later", "{}");
}

#[test]
fn test_empty_list() {
    expect_output("empty_list.later", "[]");
}

#[test]
#[ignore = "Waits for objects"]
fn test_object_shorthand() {
    // { x, y } as shorthand for { x: x, y: y }
    expect_output("object_shorthand.later", "{ x: 10, y: 20 }");
}

#[test]
#[ignore = "Waits for objects"]
fn test_keyword_as_object_key() {
    // Keywords can be used as object keys
    expect_output("keyword_key.later", "1");
}

#[test]
#[ignore = "Waits for objects"]
fn test_chained_property_access() {
    expect_output("chained_access.later", "42");
}

#[test]
fn test_chained_index_access() {
    expect_output("chained_index.later", "5");
}

// =============================================================================
// Division and Modulo
// =============================================================================

#[test]
fn test_integer_division() {
    expect_output("int_div.later", "3");
}

#[test]
fn test_modulo() {
    expect_output("modulo.later", "2");
}

#[test]
fn test_division_by_zero() {
    expect_error("div_zero.later", "I can't divide by 0");
}

// =============================================================================
// Nil/Unit Value
// =============================================================================

#[test]
fn test_nil_literal() {
    expect_output("nil.later", "nil");
}

#[test]
fn test_fn_no_return() {
    // Function without explicit return gives nil
    expect_output("fn_no_return.later", "nil");
}

// =============================================================================
// Defer/Cleanup Syntax
// =============================================================================

#[test]
fn test_defer_basic() {
    expect_output("defer_basic.later", "first\nsecond\ndeferred");
}

#[test]
fn test_defer_order() {
    // Multiple defers run in reverse order
    expect_output("defer_order.later", "3\n2\n1");
}

#[test]
#[ignore = "many_defers needs a `defer` that sees variables, not copies"]
fn test_defer_with_value() {
    // Defer captures value at defer time, not run time
    expect_output("defer_capture.later", "x was 1");
}

#[test]
fn test_defer_on_error() {
    // Defer runs even when error propagates
    expect_output("defer_on_error.later", "deferred\nerror: boom");
}

// =============================================================================
// Type Annotations (Optional)
// =============================================================================

#[test]
#[ignore = "Waits for types"]
fn test_type_annotation_let() {
    expect_output("type_annotation.later", "42");
}

#[test]
#[ignore = "Waits for types"]
fn test_type_annotation_fn_param() {
    expect_output("type_annotation_fn.later", "10");
}

#[test]
#[ignore = "Waits for types"]
fn test_type_annotation_fn_return() {
    expect_output("type_annotation_return.later", "15");
}

#[test]
#[ignore = "Waits for types"]
fn test_type_mismatch_annotation() {
    expect_error("type_annotation_error.later", "expected Int, got String");
}

// =============================================================================
// Cancellation - Core Feature Tests
// =============================================================================

#[test]
fn test_cancel_simple_task() {
    expect_output("cancel_simple.later", "cancelled");
}

#[test]
fn test_cancel_flag_check() {
    // Demonstrates that cancellation points exist and are checked
    expect_output("cancel_flag.later", "iterations: 1000\ncancelled");
}

#[test]
fn test_cancel_in_loop() {
    // Loop should check cancellation and exit cleanly
    expect_output("cancel_loop.later", "loop cancelled\ncleanup done");
}

#[test]
fn test_cancel_blocks_in_cleanup() {
    // While in cleanup, further cancellation should be blocked
    expect_output("cancel_in_cleanup.later", "cleanup completed fully");
}

#[test]
fn test_cancel_effect_catchable() {
    // Cancellation is an effect that can be caught
    expect_output("cancel_catch.later", "caught cancellation");
}

// =============================================================================
// Linear Types - Comprehensive
// =============================================================================

#[test]
fn test_linear_must_use() {
    // Linear type returned from function must be used
    expect_error("linear_must_use.later", "Nobody ever says `tx commit` or `tx rollback`");
}

#[test]
fn test_linear_move_semantics() {
    // After move, original binding is invalid
    expect_error("linear_move.later", "`f` has already been moved to `g`");
}

#[test]
#[ignore = "Waits for owned values inside objects, lists and a `mut`"]
fn test_linear_split() {
    // Can split a linear aggregate and consume pieces separately
    expect_output("linear_split.later", "both consumed");
}

#[test]
#[ignore = "Waits for types"]
fn test_linear_drop_explicit() {
    // Explicit drop for when you can't use a value
    expect_output("linear_drop.later", "dropped");
}

#[test]
#[ignore = "Waits for match"]
fn test_linear_in_match() {
    // Pattern match on linear must consume in all branches
    expect_output("linear_match.later", "consumed");
}

#[test]
fn test_linear_in_match_error() {
    // Pattern match on linear with unconsumed branch
    expect_error("linear_match_error.later", "It can get to the end, and nobody's said `file close`");
}

// =============================================================================
// Structured Concurrency - Comprehensive
// =============================================================================

#[test]
fn test_nursery_basic() {
    // Alternative name for spawn scope
    expect_output("nursery.later", "task 1\ntask 2\ntask 3\nall done");
}

#[test]
fn test_child_outlives_parent_error() {
    // Child cannot escape parent scope
    expect_error("child_escape.later", "There's no nursery open here");
}

#[test]
#[ignore = "many_spawns needs tasks that can change what they share"]
fn test_concurrent_mutation() {
    // Concurrent tasks cannot mutate shared state (borrow checker)
    expect_error("concurrent_mut.later", "cannot mutably borrow while task holds reference");
}

#[test]
#[ignore = "Waits for channels"]
fn test_channel_send_receive() {
    expect_output("channel.later", "received: hello");
}

#[test]
#[ignore = "Waits for channels"]
fn test_channel_bounded() {
    expect_output("channel_bounded.later", "sent 3 messages");
}

// =============================================================================
// Effects - Comprehensive
// =============================================================================

#[test]
#[ignore = "Waits for effects"]
fn test_effect_as_capability() {
    // Effect types act as capabilities
    expect_output("effect_capability.later", "io performed");
}

#[test]
#[ignore = "Waits for effects"]
fn test_effect_composition() {
    // Multiple effects compose
    expect_output("effect_compose.later", "yielded: 1\nlogged: step 1");
}

#[test]
#[ignore = "Waits for effects"]
fn test_effect_shallow_handler() {
    // Shallow handler only handles once
    expect_output("effect_shallow.later", "handled once");
}

#[test]
#[ignore = "Waits for effects"]
fn test_effect_deep_handler() {
    // Deep handler handles all occurrences
    expect_output("effect_deep.later", "handled: 1\nhandled: 2\nhandled: 3");
}

#[test]
#[ignore = "Waits for effects"]
fn test_effect_state() {
    // State effect pattern
    expect_output("effect_state.later", "final: 10");
}

// =============================================================================
// Multistage - Comprehensive
// =============================================================================

#[test]
#[ignore = "Waits for stages"]
fn test_comptime_type_check() {
    // Type error at comptime is a compile error
    expect_error("comptime_type_error.later", "comptime error: type mismatch");
}

#[test]
#[ignore = "Waits for stages"]
fn test_comptime_io_error() {
    // IO at comptime is an error (IO requires runtime)
    expect_error("comptime_io.later", "cannot perform IO at compile time");
}

#[test]
#[ignore = "Waits for stages"]
fn test_startup_io_ok() {
    // IO at startup is OK
    expect_output("startup_io.later", "read config successfully");
}

#[test]
#[ignore = "Waits for stages"]
fn test_stage_residual() {
    // Show that comptime produces smaller residual
    expect_output("stage_residual.later", "120"); // 5! computed at compile time
}

#[test]
#[ignore = "Waits for stages"]
fn test_runtime_value_at_comptime_error() {
    // Can't use runtime value at comptime
    expect_error("comptime_runtime.later", "runtime value used in comptime expression");
}

// =============================================================================
// Memory/Size Tracking - Comprehensive
// =============================================================================

#[test]
#[ignore = "Waits for sizes"]
fn test_size_known_at_comptime() {
    expect_output("size_comptime.later", "size known: 64");
}

#[test]
#[ignore = "Waits for sizes"]
fn test_size_known_at_startup() {
    expect_output("size_startup.later", "size determined by config");
}

#[test]
#[ignore = "Waits for sizes"]
fn test_size_overflow_error() {
    expect_error("size_overflow.later", "exceeds maximum size");
}

#[test]
#[ignore = "Waits for sizes"]
fn test_bounded_buffer() {
    expect_output("bounded_buffer.later", "buffer full");
}

// =============================================================================
// Pipe Operator - Advanced
// =============================================================================

#[test]
fn test_pipe_with_partial() {
    // Pipe with partial application: x | add(5) means add(x, 5)
    expect_output("pipe_partial.later", "15");
}

#[test]
fn test_pipe_to_method() {
    // Method-style: x | .len()
    expect_output("pipe_method.later", "5");
}

#[test]
fn test_pipe_anonymous() {
    // Pipe into anonymous function
    expect_output("pipe_anon.later", "100");
}

// =============================================================================
// Import/Export
// =============================================================================

#[test]
#[ignore = "Waits for modules"]
fn test_import_basic() {
    expect_output("import_basic.later", "42");
}

#[test]
#[ignore = "Waits for modules"]
fn test_import_destructure() {
    expect_output("import_destructure.later", "3");
}

#[test]
#[ignore = "Waits for modules"]
fn test_export_object() {
    // A file's last expression is its export
    expect_output("export_test.later", "imported: 10");
}

// =============================================================================
// Real-World Patterns
// =============================================================================

#[test]
fn test_serve() {
    // The last connection's gone before the socket is
    expect_error(
        "serve.later",
        "2.2s  connection close\n   2.3s  socket shutdown\neveryone was waiting for something that never came",
    );
}

#[test]
fn test_transfer() {
    expect_output("transfer.later", "transferred");
}

#[test]
fn test_graceful_shutdown() {
    expect_output("graceful_shutdown.later", "shutdown complete\nall resources released");
}

#[test]
fn test_retry_with_backoff() {
    expect_output("retry_backoff.later", "succeeded after 3 attempts");
}

#[test]
#[ignore = "Waits for owned values inside objects, lists and a `mut`"]
fn test_resource_pool() {
    expect_output("resource_pool.later", "acquired\nused\nreleased back to pool");
}

#[test]
fn test_timeout_with_cleanup() {
    expect_output("timeout_cleanup.later", "timed out\nresource cleaned up");
}

#[test]
fn test_parallel_map() {
    expect_output("parallel_map.later", "[2, 4, 6, 8, 10]");
}

// =============================================================================
// Floats and Numbers
// =============================================================================

#[test]
#[ignore = "Waits for floats"]
fn test_float_literal() {
    expect_output("float.later", "3.14");
}

#[test]
#[ignore = "Waits for floats"]
fn test_float_arithmetic() {
    expect_output("float_arith.later", "7.5");
}

#[test]
#[ignore = "Waits for floats"]
fn test_int_to_float() {
    expect_output("int_to_float.later", "5.0");
}

#[test]
#[ignore = "Waits for floats"]
fn test_float_comparison() {
    expect_output("float_cmp.later", "true");
}

// =============================================================================
// Unary Operators
// =============================================================================

#[test]
fn test_unary_minus() {
    expect_output("unary_minus.later", "-5");
}

#[test]
fn test_unary_not() {
    expect_output("unary_not.later", "false");
}

// =============================================================================
// Index Bounds
// =============================================================================

#[test]
fn test_list_out_of_bounds() {
    expect_error("list_oob.later", "There's no 10 in a list of 3");
}

#[test]
fn test_string_out_of_bounds() {
    expect_error("string_oob.later", "There's no 10 in some text of 5");
}

// =============================================================================
// Object Operations
// =============================================================================

#[test]
#[ignore = "Waits for objects"]
fn test_object_has_key() {
    expect_output("object_has_key.later", "true");
}

#[test]
#[ignore = "Waits for objects"]
fn test_object_keys() {
    expect_output("object_keys.later", "[\"a\", \"b\", \"c\"]");
}

#[test]
#[ignore = "Waits for objects"]
fn test_object_values() {
    expect_output("object_values.later", "[1, 2, 3]");
}

#[test]
#[ignore = "Waits for objects"]
fn test_object_missing_key_error() {
    expect_error("object_missing_key.later", "key `z` not found");
}

// =============================================================================
// List Operations
// =============================================================================

#[test]
fn test_list_push() {
    expect_output("list_push.later", "[1, 2, 3, 4]");
}

#[test]
#[ignore = "Waits for `pop`"]
fn test_list_pop() {
    expect_output("list_pop.later", "[1, 2]");
}

#[test]
fn test_list_length() {
    expect_output("list_len.later", "5");
}

#[test]
fn test_list_map() {
    expect_output("list_map.later", "[2, 4, 6]");
}

#[test]
fn test_list_filter() {
    expect_output("list_filter.later", "[2, 4]");
}

#[test]
fn test_list_reduce() {
    expect_output("list_reduce.later", "15");
}

// =============================================================================
// Higher-Order Functions
// =============================================================================

#[test]
fn test_fn_as_value() {
    expect_output("fn_value.later", "10");
}

#[test]
fn test_fn_return_fn() {
    expect_output("fn_return_fn.later", "15");
}

#[test]
fn test_currying() {
    expect_output("curry.later", "12");
}

// =============================================================================
// Scope and Shadowing
// =============================================================================

#[test]
fn test_shadowing() {
    expect_output("shadowbinding.later", "20");
}

#[test]
fn test_scope_block() {
    expect_output("scope_block.later", "outer");
}

#[test]
fn test_scope_fn() {
    expect_output("scope_fn.later", "10");
}

// =============================================================================
// While Loop (if we support it as sugar)
// =============================================================================

#[test]
#[ignore = "Waits for `while`"]
fn test_while_loop() {
    expect_output("while.later", "5");
}

// =============================================================================
// Assert / Debug
// =============================================================================

#[test]
fn test_assert_pass() {
    expect_output("assert_pass.later", "ok");
}

#[test]
fn test_assert_fail() {
    expect_error("assert_fail.later", "assertion failed");
}

#[test]
fn test_debug_print() {
    expect_output("debug.later", "debug: 42\n42");
}

// =============================================================================
// Numeric Edge Cases
// =============================================================================

#[test]
fn test_integer_overflow() {
    // Integer overflow should be a runtime error, not silent wraparound
    expect_error("int_overflow.later", "The number got too big for me");
}

#[test]
fn test_integer_underflow() {
    expect_error("int_underflow.later", "The number got too big for me");
}

#[test]
#[ignore = "Waits for floats"]
fn test_float_nan_comparison() {
    // NaN comparisons should be false (IEEE 754)
    expect_output("float_nan_cmp.later", "false");
}

#[test]
#[ignore = "Waits for floats"]
fn test_float_infinity() {
    expect_output("float_infinity.later", "inf");
}

#[test]
#[ignore = "Waits for floats"]
fn test_float_neg_infinity() {
    expect_output("float_neg_infinity.later", "-inf");
}

#[test]
fn test_modulo_zero() {
    expect_error("mod_zero.later", "I can't divide by 0");
}

// =============================================================================
// Linear Type Edge Cases (Critical)
// =============================================================================

#[test]
fn test_linear_conditional_both_branches_consume() {
    // Both branches of if must consume a linear value exactly once
    expect_output("linear_if_consume.later", "done");
}

#[test]
fn test_linear_conditional_only_one_branch_error() {
    // If only one branch consumes, that's an error
    expect_error("linear_if_partial.later", "It can get to the end, and nobody's said `file close`");
}

#[test]
fn test_linear_loop_consume_error() {
    // Can't consume a linear value inside a loop (might run 0 or N times)
    expect_error("linear_loop_consume.later", "`file` has already been dealt with");
}

#[test]
fn test_linear_return_without_consume() {
    // Early return must not leak linear values
    expect_error("linear_early_return.later", "This leaves, and nobody's said `file close`");
}

#[test]
fn test_linear_break_without_consume() {
    // Break must not leak linear values from enclosing scope
    expect_error("linear_break_leak.later", "This leaves, and nobody's said `file close`");
}

#[test]
fn test_linear_panic_cleanup() {
    // Panic should still run cleanup for linear values
    expect_output("linear_panic_cleanup.later", "cleanup ran");
}

#[test]
#[ignore = "Waits for owned values inside objects, lists and a `mut`"]
fn test_linear_field_partial_move() {
    // Can't move a field out of a struct without consuming the whole struct
    expect_error("linear_field_move.later", "cannot move field out of linear value");
}

#[test]
#[ignore = "Waits for owned values inside objects, lists and a `mut`"]
fn test_linear_list_element_move() {
    // Can't move an element out of a linear list
    expect_error("linear_list_move.later", "cannot move element out of linear list");
}

// =============================================================================
// Cancellation Edge Cases (Critical)
// =============================================================================

#[test]
fn test_cancel_during_cleanup() {
    // Cancellation during cleanup should be deferred until cleanup completes
    expect_output("cancel_during_cleanup.later", "cleanup complete");
}

#[test]
fn test_double_cancel() {
    // Cancelling an already-cancelled task is a no-op
    expect_output("double_cancel.later", "ok");
}

#[test]
fn test_cancel_after_complete() {
    // Cancelling a completed task is a no-op
    expect_output("cancel_after_complete.later", "result: 42");
}

#[test]
fn test_cancel_propagation_hierarchy() {
    // Parent cancel must cancel all children
    expect_output("cancel_propagates.later", "child cancelled");
}

#[test]
fn test_cancel_cleanup_order() {
    // Cleanup runs in reverse acquisition order even under cancellation
    expect_output("cancel_cleanup_order.later", "c\nb\na");
}

#[test]
fn test_cancel_check_frequency() {
    // CPU-bound loops must check cancellation (at loop head)
    expect_output("cancel_cpu_bound.later", "cancelled after iterations");
}

// =============================================================================
// Effect Edge Cases
// =============================================================================

#[test]
#[ignore = "Waits for effects"]
fn test_effect_handler_scope() {
    // Effect handler only active within its scope
    expect_error("effect_handler_scope.later", "unhandled effect: ask");
}

#[test]
#[ignore = "Waits for effects"]
fn test_effect_shadowing() {
    // Inner handler shadows outer handler for same effect
    expect_output("effect_nested.later", "inner");
}

#[test]
#[ignore = "Waits for effects"]
fn test_effect_resume_multiple_times() {
    // Generator-style: handler can resume multiple times
    expect_output("effect_multi_resume.later", "true, true\ntrue, false\nfalse, true\nfalse, false");
}

#[test]
#[ignore = "Waits for effects"]
fn test_effect_resume_with_value() {
    // Handler can provide a value when resuming
    expect_output("effect_resume_value.later", "got: hello");
}

#[test]
#[ignore = "Waits for effects"]
fn test_effect_linear_across_boundary() {
    // Linear values can't escape through effect boundaries
    expect_error("effect_linear_escape.later", "linear value cannot escape effect handler");
}

// =============================================================================
// Concurrency Edge Cases
// =============================================================================

#[test]
#[ignore = "Waits for channels"]
fn test_spawn_return_linear() {
    // Spawned task can return linear values through proper channels
    expect_output("spawn_return_linear.later", "resource consumed");
}

#[test]
#[ignore = "Waits for channels"]
fn test_channel_closed() {
    // Sending to closed channel is an error
    expect_error("channel_closed.later", "channel closed");
}

#[test]
#[ignore = "Waits for channels"]
fn test_channel_receive_cancelled() {
    // Blocking receive respects cancellation
    expect_output("channel_receive_cancel.later", "cancelled");
}

#[test]
fn test_nursery_error_cancels_siblings() {
    // One child error cancels all siblings
    expect_output("nursery_error_cancel.later", "sibling cancelled");
}

#[test]
#[ignore = "Waits for channels"]
fn test_deadlock_detection() {
    // Obvious deadlock should be detected
    expect_error("deadlock.later", "deadlock detected");
}

// =============================================================================
// Scope Edge Cases
// =============================================================================

#[test]
fn test_use_before_define() {
    expect_error("use_before_define.later", "I don't know `x`");
}

#[test]
fn test_mutate_immutable() {
    expect_error("mutate_immutable.later", "`x` can't change");
}

#[test]
fn test_shadow_in_same_scope() {
    // Shadowing in same scope is allowed (like Rust)
    expect_output("shadow_same_scope.later", "20");
}

#[test]
#[ignore = "fn_return_fn needs a function that keeps what it captured"]
fn test_closure_outlives_variable() {
    // Closure can't capture variable that goes out of scope
    expect_error("closure_escape.later", "captured variable `x` does not live long enough");
}

// =============================================================================
// Pattern Matching Edge Cases
// =============================================================================

#[test]
#[ignore = "Waits for match"]
fn test_pattern_exhaustive_check() {
    // Non-exhaustive patterns should error
    expect_error("pattern_nonexhaustive.later", "non-exhaustive pattern match");
}

#[test]
#[ignore = "Waits for taking things apart by shape"]
fn test_pattern_duplicate_binding() {
    // Same variable bound twice in pattern
    expect_error("pattern_duplicate.later", "variable `x` bound multiple times");
}

#[test]
#[ignore = "Waits for match"]
fn test_pattern_or() {
    // Or patterns
    expect_output("pattern_or.later", "matched");
}

#[test]
#[ignore = "Waits for match"]
fn test_pattern_guard() {
    // Pattern with guard clause
    expect_output("pattern_guard.later", "positive");
}

// =============================================================================
// Type System Edge Cases
// =============================================================================

#[test]
#[ignore = "Waits for types"]
fn test_type_recursive() {
    // Recursive type definition
    expect_output("type_recursive.later", "node: 1");
}

#[test]
#[ignore = "Waits for types"]
fn test_type_infinite_recursion() {
    // Infinite type should be an error
    expect_error("type_infinite.later", "infinite type");
}

#[test]
#[ignore = "Waits for types"]
fn test_generic_instantiation() {
    // Generic function instantiation
    expect_output("generic_fn.later", "42");
}

#[test]
#[ignore = "Waits for types"]
fn test_generic_constraint_violation() {
    expect_error("generic_constraint.later", "type does not satisfy constraint");
}

// =============================================================================
// Identifier Edge Cases
// =============================================================================

#[test]
fn test_kebab_case_variable() {
    // Kebab-case identifiers are valid
    expect_output("kebab_ident.later", "42");
}

#[test]
fn test_kebab_minus_disambiguation() {
    // `a-b` could be identifier or subtraction - context determines
    expect_output("kebab_minus.later", "10");
}

#[test]
fn test_underscore_identifier() {
    // Underscore alone is a wildcard, can't be used as variable
    expect_error("underscore_ident.later", "`_` is for what you don't want");
}

#[test]
#[ignore = "Waits for objects"]
fn test_keyword_as_field() {
    // Keywords can be field names
    expect_output("keyword_field.later", "42");
}

// =============================================================================
// String Edge Cases
// =============================================================================

#[test]
fn test_string_empty() {
    expect_output("string_empty.later", "");
}

#[test]
fn test_string_unicode() {
    expect_output("string_unicode.later", "hello 世界 🌍");
}

#[test]
fn test_string_multiline() {
    // Strings can span multiple lines
    expect_output("string_multiline.later", "line1\nline2");
}

#[test]
fn test_string_interpolation_nested() {
    // Interpolation can contain expressions
    expect_output("string_interp_nested.later", "result: 15");
}

#[test]
fn test_string_interpolation_escape() {
    // Escaped braces in interpolated strings
    expect_output("string_interp_escape.later", "literal {brace}");
}

// =============================================================================
// Operator Precedence
// =============================================================================

#[test]
fn test_precedence_mul_add() {
    // Left-to-right precedence (no BODMAS) like Raro?
    expect_output("prec_mul_add.later", "20");
}

#[test]
fn test_precedence_comparison_chain() {
    // Chained comparisons: 1 < 2 < 3
    expect_error("prec_chain.later", "I can't do this with true and a number");
}

#[test]
fn test_precedence_pipe_vs_call() {
    // Pipe has low precedence
    expect_output("prec_pipe.later", "15");
}

#[test]
fn test_precedence_and_or() {
    // Left-to-right, no special binding
    expect_output("prec_and_or.later", "false");
}

// =============================================================================
// Function Edge Cases
// =============================================================================

#[test]
fn test_fn_no_params() {
    expect_output("fn_no_params.later", "42");
}

#[test]
fn test_fn_single_expr_body() {
    // Single expression function without braces
    expect_output("fn_single_expr.later", "10");
}

#[test]
#[ignore = "Waits for rest, default and named parameters"]
fn test_fn_rest_params() {
    // Rest parameter: fn f(a, ...rest) { }
    expect_output("fn_rest.later", "[2, 3, 4]");
}

#[test]
#[ignore = "Waits for rest, default and named parameters"]
fn test_fn_default_params() {
    // Default parameter values
    expect_output("fn_default.later", "42");
}

#[test]
#[ignore = "Waits for rest, default and named parameters"]
fn test_fn_named_args() {
    // Named arguments: f(x: 1, y: 2)
    expect_output("fn_named_args.later", "3");
}

#[test]
fn test_fn_recursive_tail() {
    // Tail recursive function should not overflow stack
    expect_output("fn_tail_rec.later", "1000000");
}

// =============================================================================
// Defer Edge Cases
// =============================================================================

#[test]
fn test_defer_order_nested() {
    // Nested defers in nested blocks
    expect_output("defer_nested.later", "inner\nouter");
}

#[test]
fn test_defer_in_loop() {
    // Defer in loop runs each iteration
    expect_output("defer_loop.later", "1\n2\n3");
}

#[test]
#[ignore = "many_defers needs a `defer` that sees variables, not copies"]
fn test_defer_captures_current_value() {
    // Defer captures value at defer time, not cleanup time
    expect_output("defer_capture.later", "1");
}

#[test]
fn test_defer_return_value() {
    // Return inside defer block should be an error
    expect_error("defer_return.later", "You can't `return` out of a `defer`");
}

#[test]
fn test_defer_break() {
    // Break inside defer should be an error
    expect_error("defer_break.later", "You can't `break` out of a `defer`");
}

// =============================================================================
// Block Expression Edge Cases
// =============================================================================

#[test]
fn test_block_value() {
    // Block evaluates to last expression
    expect_output("block_value.later", "3");
}

#[test]
fn test_block_empty() {
    // Empty block evaluates to nil
    expect_output("block_empty.later", "nil");
}

#[test]
fn test_block_trailing_semicolon() {
    // Trailing semicolon means nil
    expect_output("block_trailing_semi.later", "nil");
}

// =============================================================================
// Integration: Linear Types + Concurrency
// =============================================================================

#[test]
fn test_linear_concurrent_access() {
    // Two tasks cannot both hold the same linear resource
    expect_error("linear_concurrent.later", "`file` has already been dealt with");
}

#[test]
#[ignore = "Waits for channels"]
fn test_linear_channel_transfer() {
    // Linear values can be safely transferred via channels
    expect_output("linear_channel.later", "file closed in receiver");
}

#[test]
fn test_linear_nursery_scope() {
    // Linear values can't escape nursery scope
    expect_error("linear_nursery_escape.later", "If it's stopped here, nobody says `file close`");
}

// =============================================================================
// Integration: Effects + Linear Types
// =============================================================================

#[test]
#[ignore = "Waits for effects"]
fn test_effect_linear_cleanup_on_resume() {
    // Handler that resumes: linear values stay valid
    expect_output("effect_linear_resume.later", "file closed");
}

#[test]
#[ignore = "Waits for effects"]
fn test_effect_linear_cleanup_on_abort() {
    // Handler that aborts: linear values must be cleaned up
    expect_output("effect_linear_abort.later", "cleanup ran\ncaught: reason");
}

// =============================================================================
// Integration: Cancellation + Linear Types
// =============================================================================

#[test]
#[ignore = "Waits for channels"]
fn test_cancel_linear_transfer_race() {
    // Race between cancel and linear value transfer
    expect_output("cancel_linear_race.later", "resource properly handled");
}

// =============================================================================
// Integration: Defer + Effects
// =============================================================================

#[test]
#[ignore = "Waits for effects"]
fn test_defer_can_send_effect() {
    // Defer block can send effects
    expect_output("defer_effect.later", "cleanup effect handled");
}

#[test]
#[ignore = "Waits for effects"]
fn test_defer_effect_unhandled() {
    // Unhandled effect in defer is an error
    expect_error("defer_effect_unhandled.later", "unhandled effect in defer");
}

// =============================================================================
// Integration: Multistage + Linear Types
// =============================================================================

#[test]
#[ignore = "Waits for stages"]
fn test_comptime_linear_error() {
    // Can't have linear types at compile time (no cleanup at compile time)
    expect_error("comptime_linear.later", "linear types not allowed at compile time");
}

#[test]
#[ignore = "Waits for stages"]
fn test_startup_linear_ok() {
    // Startup can use linear types (has runtime cleanup)
    expect_output("startup_linear.later", "startup resource cleaned");
}

// =============================================================================
// Error Recovery Patterns
// =============================================================================

#[test]
fn test_error_with_cleanup() {
    // Error propagates but cleanup still runs
    expect_output("error_cleanup.later", "cleanup ran\nerror: oops");
}

#[test]
fn test_error_in_cleanup() {
    // Error during cleanup - first error wins, cleanup error logged
    expect_output("error_in_cleanup.later", "original error");
}

#[test]
fn test_multiple_errors_cleanup() {
    // Multiple cleanup errors - all are logged
    expect_error(
        "multi_error_cleanup.later",
        "original\nand line 5: cleanup 3\nand line 4: cleanup 2\nand line 3: cleanup 1",
    );
}

// =============================================================================
// Stress Tests (for implementation robustness)
// =============================================================================

#[test]
fn test_deeply_nested_blocks() {
    // 100 nested blocks
    expect_output("nested_deep.later", "100");
}

#[test]
fn test_many_defers() {
    // 100 defers in sequence
    expect_output("many_defers.later", "100 cleanups ran");
}

#[test]
fn test_many_spawns() {
    // Spawn 100 concurrent tasks
    expect_output("many_spawns.later", "100 tasks completed");
}

#[test]
fn test_long_pipe_chain() {
    // Long pipe chain
    expect_output("long_pipe.later", "42");
}

#[test]
fn test_recursive_data_structure() {
    // Deeply nested data structure
    expect_output("recursive_data.later", "depth: 100");
}

// =============================================================================
// Error Message Quality
// =============================================================================

#[test]
#[ignore = "Waits for richer error messages"]
fn test_error_column_number() {
    // Error messages should include column number
    expect_error("error_column.later", "column 10");
}

#[test]
#[ignore = "Waits for richer error messages"]
fn test_error_context_snippet() {
    // Error messages should show the offending code
    expect_error("error_context.later", "let x = ???");
}

#[test]
#[ignore = "Waits for richer error messages"]
fn test_error_suggestion() {
    // Error messages should suggest fixes when possible
    expect_error("error_suggestion.later", "did you mean");
}

#[test]
fn test_error_multiple() {
    // Multiple errors should all be reported
    expect_error("error_multi.later", "line 2: I don't know `nowhere`.\nline 3: I don't know `nobody`.");
}

#[test]
#[ignore = "Waits for richer error messages"]
fn test_error_recovery() {
    // Parser should recover and find more errors
    expect_error("error_recovery.later", "error 1");
}

// =============================================================================
// Borrowing Rules
// =============================================================================

#[test]
fn test_borrow_read_read() {
    // Multiple read borrows are allowed
    expect_output("borrow_read_read.later", "both accessed");
}

#[test]
#[ignore = "needs an `&`: without one, `ref` is only a copy of 42. Is there a mark, and can a plain value be lent?"]
fn test_borrow_read_write_error() {
    // Can't write while borrowed for reading
    expect_error("borrow_read_write.later", "cannot mutate while borrowed");
}

#[test]
#[ignore = "needs an `&`: without one, `ref` is only a copy of 42. Is there a mark, and can a plain value be lent?"]
fn test_borrow_write_read_error() {
    // Can't read while borrowed for writing
    expect_error("borrow_write_read.later", "cannot access while mutably borrowed");
}

#[test]
#[ignore = "needs an `&`: without one, `ref` is only a copy of 42. Is there a mark, and can a plain value be lent?"]
fn test_borrow_write_write_error() {
    // Can't have two mutable borrows
    expect_error("borrow_write_write.later", "cannot borrow mutably twice");
}

#[test]
fn test_borrow_outlives_error() {
    // Borrow cannot outlive the borrowed value
    expect_error("borrow_outlives.later", "This needs `file`, which is gone by the time anyone can use this.");
}

#[test]
fn test_borrow_through_function() {
    // Function can borrow and return
    expect_output("borrow_fn.later", "42");
}

// =============================================================================
// Move Semantics
// =============================================================================

#[test]
fn test_move_after_move() {
    // Can't use a value after moving it
    expect_error("move_double.later", "`file` has already been moved to `file2`");
}

#[test]
fn test_move_after_borrow() {
    // Can't move while borrowed
    expect_error("move_borrowed.later", "`ref` needs `file`, which has already been moved to `file2`.");
}

#[test]
fn test_move_in_condition() {
    // Move in condition body creates uncertainty
    expect_error("move_condition.later", "`file` has already been dealt with");
}

#[test]
fn test_move_in_loop_error() {
    // Move in loop is an error (unless rebinding)
    expect_error("move_loop.later", "`file` has already been dealt with");
}

#[test]
#[ignore = "Waits for owned values inside objects, lists and a `mut`"]
fn test_move_rebind_ok() {
    // Moving then rebinding is OK
    expect_output("move_rebind.later", "42");
}

// =============================================================================
// Miscellaneous Edge Cases
// =============================================================================

#[test]
#[ignore = "Waits for floats"]
fn test_zero_divide_float() {
    // Float division by zero produces infinity, not error
    expect_output("float_div_zero.later", "inf");
}

#[test]
#[ignore = "Waits for sizes"]
fn test_negative_array_size() {
    // Negative array size is an error
    expect_error("neg_array_size.later", "array size cannot be negative");
}

#[test]
#[ignore = "Waits for match"]
fn test_empty_match() {
    // Match with no arms is an error
    expect_error("empty_match.later", "match requires at least one arm");
}

#[test]
#[ignore = "Waits for modules"]
fn test_cyclic_import() {
    // Cyclic imports are detected
    expect_error("cyclic_import.later", "cyclic import detected");
}

#[test]
fn test_self_reference() {
    // Self-referential value
    expect_error("self_ref.later", "I don't know `x`");
}

// =============================================================================
// Symbols
// =============================================================================

#[test]
#[ignore = "Waits for symbols"]
fn test_symbol_create() {
    // Create a unique symbol
    expect_output("symbol_create.later", "symbol");
}

#[test]
#[ignore = "Waits for symbols"]
fn test_symbol_unique() {
    // Two symbol() calls produce different symbols
    expect_output("symbol_unique.later", "false");
}

#[test]
#[ignore = "Waits for symbols"]
fn test_symbol_as_key() {
    // Symbols can be object keys
    expect_output("symbol_key.later", "secret value");
}

#[test]
#[ignore = "Waits for symbols"]
fn test_symbol_not_stringable() {
    // Symbols can't be converted to strings (opaque)
    expect_error("symbol_to_string.later", "cannot convert symbol to string");
}

#[test]
#[ignore = "Waits for symbols"]
fn test_symbol_equality() {
    // Same symbol equals itself
    expect_output("symbol_eq.later", "true");
}

#[test]
#[ignore = "Waits for types"]
fn test_symbol_drop() {
    // The built-in drop symbol for auto-cleanup
    expect_output("symbol_drop.later", "dropped");
}

// =============================================================================
// Lending
// =============================================================================

#[test]
fn test_lend_to_callback() {
    expect_output("lend_to_callback.later", "3 rows");
}

#[test]
fn test_lend_and_get_back() {
    expect_output("lend_and_get_back.later", "reading\nclosed");
}

#[test]
fn test_lend_nested() {
    expect_output("lend_nested.later", "new.txt closed\nold.txt closed");
}

#[test]
fn test_defer_two_at_once() {
    expect_output("defer_two_at_once.later", "tidy");
}

#[test]
fn test_accept_within() {
    expect_output("accept_within.later", "This took longer than 1000.");
}

// =============================================================================
// Programs that tried to catch it out
// =============================================================================

#[test]
fn test_leak_through_sum() {
    expect_error("leak_through_sum.later", "If this goes wrong, nobody says `light off`.");
}

#[test]
fn test_leak_through_wait() {
    expect_error("leak_through_wait.later", "I'd lose sight of `sock accept` in here.");
}

#[test]
fn test_leak_through_set() {
    expect_error("leak_through_set.later", "Nobody ever says `tap close`.");
}

#[test]
fn test_race_loser() {
    expect_output("race_loser.later", "before\nafter");
}

#[test]
fn test_stopped_child() {
    expect_error("stopped_child.later", "This child was stopped, so there's nothing for it to give.");
}

#[test]
fn test_leak_through_child() {
    expect_error("leak_through_child.later", "Nobody ever says `tap close`.");
}

#[test]
fn test_leak_through_function() {
    expect_error("leak_through_function.later", "Nobody ever says `tap close`.");
}

#[test]
fn test_leak_through_list() {
    expect_error("leak_through_list.later", "I'd lose sight of the tap in here.");
}

#[test]
fn test_waiting_for_each_other() {
    expect_error("waiting_for_each_other.later", "Everyone here is waiting for each other.");
}

#[test]
fn test_told_in_turn() {
    expect_error("told_in_turn.later", "Everyone here is waiting for each other.");
}

#[test]
fn test_recursion_gives_function() {
    expect_output("recursion_gives_function.later", "the bottom");
}

#[test]
fn test_many_ways() {
    expect_output("many_ways.later", "done");
}

#[test]
fn test_too_big() {
    expect_error("too_big.later", "This got too big for me.");
}

#[test]
fn test_too_deep() {
    expect_error("too_deep.later", "This got too big for me.");
}

#[test]
fn test_sleep_backwards() {
    expect_error("sleep_backwards.later", "I can't sleep for -1.");
}
