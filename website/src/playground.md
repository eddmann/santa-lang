**Run** the program with **Ctrl / ⌘ + Enter**. Use **Run tests** for [puzzles](../advent-of-code/). Each draft stays in this tab until you close it. **Reset** restores the selected example or project. **Copy link** includes every file in the URL. Share only public inputs.

## Edit a Santa project

[Open two files](#project=imports) or use **Add file** to create `lib/math.santa`. In `main.santa`, use `import "./lib/math.santa"` to get that file’s final value. **Run**, **Run tests**, **Check**, **Wasm** and **Bytecode** start at `main.santa`.

- **Check** or **Ctrl / ⌘ + Shift + Enter** shows diagnostics and inferred types. Select a location to jump to the source.
- **Format** or **Shift + Alt + F** runs [Tinsel](../tinsel/) on the selected file. Undo the format until your next edit.

## Try Sleigh

Santa and [Sleigh](../learn/sleigh/) keep separate drafts. **Translate a copy** creates a new one. Translation expands macros, drops comments and changes layout. Only translate trusted code. Copies are limited to 68,000 characters.

**Expanded Sleigh** and **Generated Santa** show the compiler’s output. Reader errors point into your draft. Runtime errors refer to generated Santa. Sleigh and translation work with one file.

## Inspect the output

**Bytecode** shows [Dancer’s register instructions](../inside/dancer/#execution) for scripts without puzzle sections.

**Wasm** compiles a Santa project with [Dasher](../inside/dasher/). Expand **Inside the module** to see linked files, host services and calls in `$run_entry`, including branches that might never run. **Run module** executes the same bytes as **Download main.wasm**. The download includes your linked source and the standard library.

To run a trusted module locally, use `node implementations/dasher/host/cli.cjs main.wasm` with Node 24 in a [built checkout](../learn/#run-locally). The desktop host can read files and URLs. In the browser, `read` returns `nil`.

## Browser limits

Dasher runs Santa and Dancer runs Sleigh. Each run gets a fresh worker and eight seconds after loading. Dasher needs WebAssembly GC, exceptions and tail calls. The browser caps nested calls and large allocations, shortens long output and skips highlighting above 10,000 characters.
