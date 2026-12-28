Edit the code and press **Run** or **Ctrl / ⌘ + Enter**. Choose an example from the menu or try [drawing with Santa](../examples/#art). The drawing examples display their strings as plain text so you can see the artwork. Use **Run tests** for puzzle files. Your edits to each example or link stay in this browser tab until you close it. **Reset** discards them and restores all files in the selected example or shared project.

[Try a two-file program](#project=imports) or choose **Add file** and enter a path such as `lib/math.santa`. Use `import "./lib/math.santa"` in `main.santa` to get its final value. Select a file to edit, format or copy it. Run, Run tests, Check and Bytecode always start at `main.santa`.

**Bytecode** displays Dancer’s instructions for scripts without puzzle sections. [Inspect the registers used by double](../inside/dancer/execution/) alongside the instructions.

**Check** or **Ctrl / ⌘ + Shift + Enter** shows diagnostics and inferred types without running your code. Select a location to jump to the source, including in an imported file. A failed run links to its error in the same way. A clean check still leaves runtime behaviour and puzzle answers to **Run** and **Run tests**.

**Format** or **Shift + Alt + F** runs [Tinsel](../tinsel/) locally. Undo a format until your next edit, even after viewing another file. If the source cannot be parsed, the editor keeps your text and shows the line and column.

The Rust VM runs locally in a Web Worker with 256 MiB of linear memory and an eight-second time limit, which starts once the VM has loaded. The page shows the start and end of very long output. Files over 10,000 characters appear without colours. `read` returns `nil`. **Copy link** includes every file in the URL fragment. Only share public inputs.
