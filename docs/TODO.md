# TODO

What's next, nearest first. [PLAN.md](PLAN.md) has the whole way.

1. **Max's answers** to what the running core does for now, under PLAN's "Remaining Design Questions". The transaction comes first: `with error(e)` alone leaves it open when it's stopped.
2. **Objects**, since most of the examples that wait are waiting for them.
3. **Effects of your own**: one handler syntax, then generators.
4. **Snippets still needed**: a generator, a no-alloc function beside one that allocates, `@comptime` and `@startup`, borrowing against moving, and a long postfix chain.

## Bikeshed

- **`nursery`**: Max doesn't like it. It needs a better name (`scope`? `taskgroup`? `pool`?).
- **Postfix syntax**: the snippets use prefix-style (`fn serve(addr) { ... }`). Max wants raro-style reversed syntax eventually.

## Reading behind the design

- Niko's "Must Move Types", "Move, Destruct, Forget", "Borrow checking without lifetimes", "Sized, DynSized, Unsized" and "Unwind considered harmful"
- without.boats' "Asynchronous clean-up"
- Yoshua's "Syntactic musings on fallibility"
- [koka-handlers-reference.md](koka-handlers-reference.md)
