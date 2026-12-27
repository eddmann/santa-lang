# Draw with Santa

Run a file with Dancer, for example `santa examples/ascii/tree.santa`. The
CLI prints the returned string with escapes. To see the drawing in a terminal,
pipe the last expression into `puts`. You can also open the Examples gallery
in the website and change the size interactively.

Each program returns a multiline string. The gallery uses the first numeric
binding for its size controls and runs the exact same source in WebAssembly.
