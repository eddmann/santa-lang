// Only the compiled engine and Node process survive between requests.
// A record contains the optional library override and an absolute fixture path.
const main = require("../host/main.cjs");
const adapter = process.argv[2];
let library;
require("node:readline")
  .createInterface({ input: process.stdin })
  .on("line", (line) => {
    if (library === undefined) {
      library = line;
      return;
    }
    if (library) process.env.SANTA_CONFORMANCE_LIBRARY = library;
    else delete process.env.SANTA_CONFORMANCE_LIBRARY;
    library = undefined;
    let out = "";
    try {
      const status = main(adapter, ["-o", "json", line], (s, fd) => {
        if (fd !== 1) throw new Error(s);
        out += s;
      });
      if (!out.endsWith("\n") || out.indexOf("\n") !== out.length - 1)
        throw new Error("Expected one JSON line");
      process.stdout.write(status + "\n" + out);
    } catch (error) {
      console.error(error);
      process.stdout.write("1\n\n");
    }
  });
