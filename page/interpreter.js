/** Reads a program and says what's wrong with it, or runs it. */
export async function interpreter(bytes) {
  const module = await WebAssembly.compile(bytes)
  /** A new instance for each text, so if something goes wrong in one it can't reach the next. */
  return text => {
    const wasm = new WebAssembly.Instance(module, {}).exports
    const put = text => {
      const bytes = new TextEncoder().encode(text)
      const at = wasm.room_for(bytes.length) // which can move the memory, so it comes first
      new Uint8Array(wasm.memory.buffer, at, bytes.length).set(bytes)
    }
    const hear = length => JSON.parse(new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, wasm.told(), length)))
    let reads = false, faults
    try {
      put(text)
      ;({ reads, faults } = hear(wasm.read()))
    } catch (error) {
      console.error(error)
      faults = [{ message: 'This is more than I can read.', start: 0, end: 0 }]
    }
    const start = () => {
      const run = wasm.start()
      return {
        go: () => hear(wasm.go(run)),
        done: asked => wasm.done(run, asked),
        failed: (asked, why) => { put(why); wasm.failed(run, asked) },
        turn: () => wasm.turn(run),
        stop: () => wasm.stop(run),
        kill: () => wasm.kill(run),
      }
    }
    return { reads, faults, start }
  }
}
