# later

A programming language where cleanup is not an afterthought. It's Max's, and [docs/VISION.md](docs/VISION.md) is the law: where it and the code disagree, the code is wrong, and if building something shows that the vision can't hold, tell him rather than changing it.

- `src/` is the interpreter. `read.rs` turns text into a tree and settles every name, `check.rs` proves that nothing's left out on any way out, and `run.rs` runs it: every way out of a block goes through `leave_block`. `words.rs` is what a program can say to the world, `world.rs` is a world for the terminal and the tests, with the only clock, and `page.rs` is what the page calls.
- `page/` is https://maxeonyx.com/later/. The house (`house.js`) hears words and knows nothing of the program, so a mistake in the interpreter really does leave the gas on. Keep it that way. `node page/build.js` makes one file, `page/dist/index.html`, which goes to `src/later/index.html` in [maxeonyx/website](https://github.com/maxeonyx/website). `page/kitchen/` is the picture, baked with Blender.
- `examples/` is his specification. `tests/e2e.rs` says what each should print, and an `#[ignore]` says what it's waiting for. When you build something, bring its examples to the current syntax and take their `#[ignore]`s away.
- `tests/promise.rs` makes programs up and tries every stop with every failure on each. A change to `read.rs`, `check.rs` or `run.rs` isn't done until it has passed with `PROGRAMS=50000`.

`cargo test` runs everything. `cargo run -- examples/NAME.later` runs a program, and `--every-moment` stops it at each moment it could be stopped, up to 10,000.

[docs/PLAN.md](docs/PLAN.md) says what's built, and what the running core does where the design is still open. [docs/TODO.md](docs/TODO.md) says what's next.
