Edit the code and press **Run** or **Ctrl / ⌘ + Enter**. Choose an example from the menu or try [drawing with Santa](../examples/#art). The drawing examples display their strings as plain text so you can see the artwork. Use **Run tests** for puzzle files. Your edits to each example or link stay in this browser tab until you close it. **Reset** discards them and restores all files in the selected example or shared project.

Switch between **Santa** and [**Sleigh**](../learn/sleigh/) to keep a separate draft of each. **Translate a copy** opens a new draft in the other dialect. Translation drops comments, changes layout and expands macros. Only expand code you trust. The original stays in the example menu. Copies are limited to 68,000 characters.

In Sleigh, **Expanded Sleigh** and **Generated Santa** compile without running the result. **Run** and **Run tests** compile and execute. Reader errors point into your draft. Runtime errors refer to the generated Santa. Sleigh and translation currently work with one file. Tinsel, Wasm, Bytecode and multi-file projects are available in Santa.

[Try a two-file program](#project=imports) or choose **Add file** and enter a path such as `lib/math.santa`. Use `import "./lib/math.santa"` in `main.santa` to get its final value. Select a file to edit, format or copy it. Run, Run tests, Check, Wasm and Bytecode always start at `main.santa`.

**Wasm** compiles your Santa project with Dasher without running it. Open **Inside the module** to see which files were linked, how large the entry function is and which services the host supplies. Select a call in `$run_entry` to see what its helper does. The list follows the instructions in the file, so it includes calls a branch might skip. **Run module** starts a fresh instance of the compiled bytes. **Download main.wasm** saves those same bytes, including your linked source and the standard library. Only share public inputs.

To run a trusted download locally, put it in a built Santa checkout and run `node implementations/dasher/host/cli.cjs main.wasm` with Node 24. The desktop host can read files and URLs. The browser host returns `nil` for `read`.

**Bytecode** displays Dancer’s instructions for scripts without puzzle sections. [Inspect the registers used by double](../inside/dancer/execution/) alongside the instructions.

**Check** or **Ctrl / ⌘ + Shift + Enter** shows diagnostics and inferred types without running your code. Select a location to jump to the source, including in an imported file. A failed run links to its error in the same way. A clean check still leaves runtime behaviour and puzzle answers to **Run** and **Run tests**.

**Format** or **Shift + Alt + F** runs [Tinsel](../tinsel/) locally. Undo a format until your next edit, even after viewing another file. If the source cannot be parsed, the editor keeps your text and shows the line and column.

**Run** and **Run tests** use Dasher for Santa and Dancer for Sleigh. Both run locally in a fresh Web Worker with an eight-second time limit after loading. Dasher requires a browser with WebAssembly GC, exceptions and tail calls. The playground limits nested calls and large allocations. The page shows the start and end of very long output. Files over 10,000 characters appear without colours. **Copy link** includes every file in the URL fragment. Only share public inputs.
