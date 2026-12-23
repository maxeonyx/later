# Later: Implementation Plan

This document tracks the implementation plan. It is updated as work progresses.

## Current Status

The core runs: left to right with the implicit argument, blocks and `fn`, plain values and lists, `if` and `loop`, `await`, `defer`, `with error(e)` and `with cancel()`, `nursery` and `spawn`, `all` and `race`, and stopping. Before a program starts, it's checked that everything it puts out is put away on every way out of it. The page at https://maxeonyx.com/later/ runs it in WebAssembly.

`examples/` is the specification. `cargo test` runs those the core covers, and stops each at every moment; the rest say what they're waiting for in `tests/e2e.rs`.

See `docs/DESIGN-REVIEW.md` for the contradictions found and resolved in February 2026.

## Design Decisions Log

Decisions made during design:

1. **Cancellation mechanism**: Thread-local flag checking. Clean, portable, works on WASM.

2. **Linear by default**: Unlike Rust's affine types (can drop implicitly), Later's linear types require explicit consumption. But copyable types (Int, Bool, String) are freely copyable — linearity is for resources.

3. **File extension**: `.later`

4. **Operator precedence**: Raro's "running arithmetic" — left-to-right, no BODMAS. Parentheses override.

5. **Test strategy**: Black-box E2E tests are primary. Run the binary, check stdout/stderr.

6. **Comments**: `#` for line comments, `##` for doc comments, `#*...*#` for block comments. NOT `//`.

7. **Boolean keywords**: `true`, `false`, `and`, `or`, `not` (word-style like Python/Raro)

8. **Cleanup syntax**: `defer { }` blocks for cleanup (like Go).

9. **Function application**: Postfix juxtaposition. `x f` = `f(x)`. `x f(y)` = `f(x, y)`. Functions have an implicit first argument; explicit params are for non-pipeline args. From raro.

10. **Object vs block**: `{}` is always an object literal. Keyword-introduced blocks (`if`, `fn`, `loop`, etc.) use `{}` with the keyword as disambiguator. Standalone multi-statement expressions use `()`. Smart disambiguation attempted first.

11. **Pipeline arg = runtime data**: The implicit first arg is the runtime data flowing through. Explicit params can often be lifted to earlier stages (comptime/startup).

12. **Allocation as effect**: Heap allocation requires the `alloc` effect. Stack allocation of known-size values is effect-free. The compiler tracks sizes to determine what needs alloc.

13. **Effect invocation**: Effects are called like functions (not `send X with Y`). `fail("boom")` not `send fail with "boom"`.

14. **Effect declaration**: Simple return-type style: `effect ask(): Int`. Not the verbose `effect ask(): resume(Int)`.

## Remaining Design Questions

### What the running core does for now

Each of these is the smallest answer that kept the vision's principles. They're Max's to change.

**Stopping**

- **Where can a stop land?** Only at an `await`, at each turn of a `loop`, each time a function comes back round to itself, and where a `nursery` waits for its children.
- **What if a stop lands between `tap open` and its `defer`?** It can't. Words that put something out don't wait, so there's nowhere for it to land.
- **What if a child's stopped before it's begun?** It still runs to its first wait, so whatever it was handed gets dealt with.
- **What does a second stop do?** Nothing.
- **Can tidying be stopped?** No, so a `defer` that never ends is the one thing that can't be. A stop waits for a `defer` or a `with cancel()` to finish, and so does an `await` on a word that puts something away, wherever it is.
- **Can `with cancel()` refuse a stop?** No. Its body runs on the way out, and then the stop goes on.
- **What if everyone's waiting for something that will never come?** If it's each other, that's something that went wrong, and they're each told, so even a `defer` gets to its end. If it's the world, whoever runs the program notices and stops it.

**Children**

- **Which goes first, a nursery's own `defer`s or its children?** The children. So what a nursery puts out stays out for as long as they might need it.
- **What if a child fails?** Its siblings are stopped, and the nursery fails with what went wrong once they've all gone.
- **What can a child do with its parent's things?** It takes over what it deals with, and the parent can't touch that again. It can use the rest, which the parent can't put away until the nursery's done. What a child puts out, it puts away itself.
- **What does a stopped child give?** Nothing. Waiting for it is fine, as `cancel_catch` and `cancel_loop` do, and using what it gave goes wrong: "This child was stopped, so there's nothing for it to give."
- **What does a `race` stop?** The children that are in it. In `[[a] all, sleep(10)] race` that's only the waiting for `a`, so `a` goes on after it's lost.
- **Whose light is it?** Nobody's. The check knows that the light's on, and not who put it on. So two children can both say `light on`, and the first to finish leaves the other in the dark.
- **Can a child be sent to a nursery that's shut?** Not from a handler of the nursery's own, which is refused. A function that spawns might be called too late, so there it's something that can go wrong.

**When things go wrong**

- **What if putting away fails?** Everything else is still put away. The first failure wins, the others are listed with it, and the parent's told.
- **And is it gone, if it wouldn't be put away?** It's been tried. It can be put away again, and needn't be. So a `transfer` that won't commit is rolled back, and a tidy-up can try again until it works.
- **When is an error thrown?** As soon as anything touches it: `?`, a `let`, a sum, or the next line. A block hands on its last value as it is, until that would leave a `nursery` or go past a `with error(e)`, and then it's thrown. So the last line is like any other: the children are stopped, and the handler hears.
- **What can go wrong?** The check takes it that any word can, any sum that could overflow or be handed the wrong thing, any text that could get too big, any child, and any call to a function that comes back round to itself, which could go too deep. (One that calls something out of a list or a `let mut` might.)

**What must be dealt with**

- **What counts?** What a word puts out (`tap open`) until a word puts it away, and what a word gives (`matchbox strike`, `listen`) until something uses it up.
- **Where can it go?** Into a name, a function's arguments, its result, or a child. Not into a list, a `let mut`, or a function that remembers it, where the check would lose sight of it. What's always there, like `tap`, is only looked after by name, so that can't go into a list or a `let mut` either. That's the price of having no borrowing, which [comes next](#next-borrowing).
- **Do files close themselves?** Not yet. The vision's File has `drop`, and the core has none, so it asks for `defer { file close }`.
- **Can a file be closed before the `defer` that closes it?** No. The `defer` has said it will.
- **Defer capture semantics**: a `defer` sees variables as they are when it runs. `defer_capture` says so and `many_defers` says otherwise.

**Reading**

- **`f(x, y)` and `x f(y)`**: the same. With as many values as names, each has its name; with one more, the first is the one that flows in.
- **`as` for naming the implicit argument**: yes, `fn process { as x; x + 1 }`.
- **Index**: `.[n]`, and a negative `n` counts from the end.
- **`{ x }`**: a function, as in `[1, 2] map({ * 2 })`. `{ x: 1 }` reads as an object, and says they aren't built yet.
- **Do functions need an `await`?** No. Only a word that takes a moment does, and it starts when it's awaited.
- **Do neighbouring functions see each other?** Yes, all of them that are written together.

### Still open

- **`with cancel()` and `with error(e)` with the same body**: a transaction needs both, or being stopped leaves it neither committed nor rolled back. So the vision's `transfer`, which has only `with error(e)`, is refused. They can go in either order, and `examples/transfer.later` has both. Should one handler cover every early way out?
- **Handler syntax for effects of your own**: `examples/` shows six or more forms.
- **Linear struct field access**: should `.field` borrow or move? Destructuring moves, dot access borrows?
- **Linear list indexing**: random index access on linear lists: borrow or error? Need special iteration/destructuring.
- **Chained comparisons**: `1 < 2 < 3` expands to `(1 < 2) and (2 < 3)`: special syntax?

## Phases

### Next: borrowing

The unticked lines of Phases 2 and 3: `&`, how long a borrow lasts, and capturing one. Until a callback, a list or a `race` can borrow a linear value, the core has to refuse it there, so honest programs don't start:

- `rows each({ as row; tx execute(row) await })`: a callback that uses the transaction
- `[sock accept, sleep(1000)] race await`: a connection, or giving up
- `[tap close, fridge close] all await` in a `defer`: tidying two things at once
- `file close` after the child that read the file has been awaited, and before the nursery ends
- copying from one file to another through a function that opens each and hands it to a callback

### Phase 1: Basic Parsing & Interpretation
- [x] Numbers, text with `{}` in it, identifiers (kebab-case), operators
- [x] Comments (`#`, `##`, `#*...*#`)
- [x] Postfix function application (juxtaposition), and the implicit first argument
- [x] Booleans and comparisons
- [x] `let` bindings with `mut`, and `as` inline bindings
- [x] `fn` definitions (implicit first arg, explicit extra params)
- [x] List literals `[a, b, c]`, index `.[n]`, spread `...`
- [x] Control flow (`if`/`else`, `loop`, `break`, `continue`)
- [x] `()` for multi-statement expressions
- [ ] Floats
- [ ] Object literals `{ key: value }`, and postfix field access `.field`
- [ ] Pattern matching in `let` and function params

### Phase 2: Linear Type Checking
- [x] Track ownership of values
- [ ] Linearity hierarchy (linear, affine+drop, copyable)
- [x] Error on unused linear values
- [x] Error on use-after-consume
- [x] Conditional consumption (must consume in all branches)
- [ ] Linear values in structs — dot access borrows, destructuring moves
- [x] Linear values through functions (transfer, return)
- [ ] Wildcard pattern `_` for discarding
- [ ] Borrowing syntax (`&`) and semantics
- [ ] Borrow lifetime tracking

### Phase 3: Closures
- [x] Variable capture
- [x] Mutable capture
- [x] Linear capture restriction
- [ ] Borrow capture

### Phase 4: Recursion
- [x] Self-recursion
- [x] Mutual recursion (forward references)

### Phase 5: Cancellation Infrastructure
- [ ] Thread-local cancellation flag
- [ ] Cancellation point insertion
- [ ] Cancellation effect type
- [x] Cleanup on cancellation (`defer`)
- [x] Cleanup ordering (reverse acquisition)

### Phase 6: Effect System
- [ ] `symbol()` built-in
- [ ] Effect declarations (`effect name(): Type`)
- [ ] Effect invocation (function-call style)
- [ ] `handle` expression
- [ ] `resume` for resumption
- [x] `?` postfix error propagation
- [ ] Effect propagation (unhandled effects = compile error)
- [ ] Multiple handlers
- [ ] Nested handlers (shadowing)
- [ ] Built-in effects: panic, error, cancel, alloc

### Phase 7: Structured Concurrency
- [x] `spawn` expression
- [x] Task hierarchy tracking
- [x] `await` (postfix)
- [x] `all` combinator (postfix)
- [x] `race` combinator (postfix)
- [x] Timeout pattern
- [x] Cancellation propagation to children
- [x] Task owns linear resources

### Phase 8: Fallible Cleanup
- [x] Cleanup can raise effects
- [x] Cleanup failure handling
- [x] Cleanup retry pattern
- [x] Cleanup during cancellation completes

### Phase 9: Memory & Allocation
- [ ] `alloc` effect
- [ ] Size annotations on types
- [ ] Upward size propagation
- [ ] Bounded collections (MaxSize)
- [ ] Static size computation
- [ ] Stack vs heap determination

### Phase 10: Multistage Execution
- [ ] `@comptime` annotation
- [ ] `@startup` annotation
- [ ] Residual program generation
- [ ] Config ingestion at startup stage

### Phase 11: Compilation
- [ ] Bytecode or IR design
- [ ] Native code generation
- [ ] WASM target
- [ ] Cancellation point code generation
