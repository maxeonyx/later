# later

A programming language where cleanup is not an afterthought. Anything can be stopped, what's stopped tidies up, and a parent never leaves before its children.

There's a switch at **https://maxeonyx.com/later/**.

```later
light on
defer { light off }

nursery {
    spawn {
        tap open
        defer { tap close await }
        kettle fill await
    }
    spawn {
        fridge open
        defer { fridge close await }
        milk find await
    }
}
```

Everything reads from left to right, sums included: `2 + 3 * 4` is 20, and `5 double` is `double(5)`.

Take out one of those `defer`s and it won't start:

```
$ later kitchen.later
line 7: If it's stopped here, nobody says `tap close`. (from line 6)
```

It knows that before anything runs. It follows every way out of the program: every place a stop can land, everything that can go wrong, and every `break` and `return`.

## Running it

```bash
cargo run -- examples/serve.later                  # runs it, in a world with its own clock
cargo run -- examples/serve.later --every-moment   # stops it at each moment it could be (up to 10,000), and says what was left out
cargo test
```

`node page/build.js` builds the page into `page/dist/index.html`. It needs the `wasm32-unknown-unknown` target.

## Where it is

The core runs. Effects of your own, objects, types, borrowing, sizes and stages are still ahead. [docs/VISION.md](docs/VISION.md) is where it's going, and [docs/PLAN.md](docs/PLAN.md) is how far it's got.
