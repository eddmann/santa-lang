# Santa website

The generator produces static HTML with relative links, local fonts, a pixel landscape drawn by [art.py](art.py) and three WebAssembly modules. Dasher is handwritten WebAssembly text. Dancer and Tinsel are built from Rust. It works at a domain root or a project subpath. The site requires an HTTP server to load the playground worker.

## Build from the repository root

Use Python 3.10+, Node 24 (no npm packages), [wasm-tools](https://github.com/bytecodealliance/wasm-tools) 1.227.1, Make, a current stable Rust toolchain with Cargo, and the wasm32-unknown-unknown standard library.

```sh
python3 -m venv .venv
. .venv/bin/activate
pip install -r website/requirements.txt
rustup target add wasm32-unknown-unknown
make website
python3 -m http.server 3000 --directory website/dist
```

`make serve` combines the last two steps. For content-only changes, use `python3 website/build.py` after `make web-wasm` has built Dasher, Dancer and Tinsel. The [website workflow](../.github/workflows/website.yml) tests the generated directory. To publish, run the [deployment workflow](../.github/workflows/deploy.yml) on `main` with **Publish the website** ticked. It sends that same artifact to `gh-pages` after all six verification workflows pass.

Set `SANTA_SITE_URL` to the public URL including its deployment path before building.
It defaults to `https://eddmann.com/santa-lang`. It supplies canonical links,
social metadata, the sitemap and the error page's base URL. Source links,
checkout instructions and downloaded guides target `SANTA_SOURCE_REVISION`,
then `GITHUB_SHA` on Actions, then `main`. For staging a specific revision,
use its published commit SHA and keep these settings for the tests.

## Test

```sh
pip install playwright==1.66.1
python3 -m playwright install chromium
make check-website
python3 conformance/run.py --profile core --dump > build-core.jsonl
node implementations/dancer/tests/web.mjs website/dist/dancer.wasm build-core.jsonl
node website/test_dasher.mjs website/dist build-core.jsonl
```

Use `CHROMIUM` for an existing executable. The browser checks use an ephemeral loopback server. They visit every generated page at mobile and desktop widths and check keyboard access, the Santa and engine service filters, the editable first program, all eight interactive drawings, pipeline stages, the Tinsel preview and diagnostics, format and undo, static diagnostics and type navigation, the nine puzzle pages, all benchmark controls and the measured program link alongside the Inside Santa labs and Dancer examples. The Node tests compare the Core dump with Dancer and the published Dasher worker. They use Node 24 and need no packages. The browser does not expose host reads to Santa. [The file tests](test_playground_files.py) also cover large output, exhausted memory, slow downloads, saved drafts, copy buttons, skip links and colour contrast. User code runs in a fresh worker with an eight-second deadline that starts once the module has loaded. [worker.js](public/worker.js) shortens long output before it reaches the page. Course projects and the final Interpreting Santa lab allow 45 seconds for nested interpretation. Shared playground links carry the program or its entire virtual file map in the URL fragment. Start a two-file project with `playground/#project=imports`. Edits stay in session storage under the link that opened them until **Reset**.

## Playground engines

Santa **Run**, **Run tests** and **Wasm** use [Dasher](../implementations/dasher/README.md). [The adapter](public/dasher-play.js) resolves virtual imports and renders results through Dasher’s existing browser bridge. **Wasm** asks the same compiler to emit a complete linked module. **Run module** instantiates exactly the bytes offered for download. Edits revoke the previous download. The module includes source text, so treat it as a copy of the linked project.

The inspector reads the code and name sections of the emitted module. Its list follows the first 128 call instructions in `$run_entry` in file order, including conditional branches. A click explains a helper. The list describes the compiled code, so it can include calls skipped at runtime. Missing names or unknown instructions leave running and downloading available.

Each browser invocation limits Dasher to 256 nested calls and a cumulative budget of 16,777,216 slots for large arrays (128 slots and up). WasmGC does not expose a live heap size. These instance settings do not change the downloaded module. The worker only provides imports from the current project and no filesystem or network reads. A current browser with WasmGC, exceptions and tail calls is required.

Dancer still runs the Sleigh compiler and generated Santa, the interactive guides and **Bytecode**. Tinsel formats and checks source. [The browser tests](test_playground_files.py) verify module download, execution without fetching the compiler again, import boundaries and edit invalidation.

## The Pipeline Hat

[logo.santa](../examples/branding/logo.santa) draws the hat. The build checks its output against [the README asset](public/hat.svg) and renders the simplified favicon and Pixel Santa from the same grids. The winter scene uses the rows returned by tree.santa on each successful run. Set `SANTA_SITE_URL` at build time to change the absolute social image URL from the default public address. After a branding change, refresh the assets from the repository root with Dancer and Playwright installed.

```sh
santa examples/branding/logo.santa | python3 -c 'import json,sys; print(json.load(sys.stdin))' > website/public/hat.svg
make website
python3 website/social.py
make check-website
```

## Drawing with Santa

[The artwork](../examples/ascii/) consists of eight ordinary programs. Each begins with a numeric binding, such as `let height = 6`, and returns a multiline ASCII string. [The build](build.py) registers the variable limits, captions and pages where each illustration appears. [The renderer](render-samples.mjs) runs the sources through the same Dancer WebAssembly module used in the browser, so the initial drawings appear even before JavaScript starts. A failed evaluation fails the build.

The size buttons replace the leading binding and rerun the source in an isolated worker. Opening a drawing in the playground passes its name and size through the URL fragment. Only bounded numeric changes to a bundled drawing can run automatically. Custom source in a shared link waits for **Run**. The art examples display the returned string as text, preserving spaces and newlines.

The homepage pipeline passes the edited totals as a string to Santa. Selecting a line runs the program through that stage. The playground link carries exactly that source. The [Inside Santa diagram](src/inside/trace.santa) gets its intermediate values from another Santa program at build time. The playback controls illustrate evaluation order for all eight implementations.

## Sources

Fonts are self-hosted Latin variable subsets from Fontsource, with their SIL Open Font Licenses under public/fonts.

The site renders the [canonical specification](../language/specification.md). It extracts signatures, examples, public service labels and Santa implementations from the spec, fixture data, catalog and standard library.

The [Writing Santa](../language/writing.md) and [Formatting Santa](../language/formatting.md) pages use the original Markdown with site-relative links. The Tinsel demo and playground share a worker that loads only the requested module. Formatting and checking share `tinsel.wasm` and run locally without evaluating the program. The playground shows diagnostics and inferred types with links to the source. An edit cancels any outstanding request.

[Puzzle notes](src/puzzles.json) add questions, solution ideas and library links to the [nine worked solutions](../examples/advent-of-code/). Each page uses the same source as the download and browser editor. [Pattern descriptions](src/patterns.json) point to the fundamentals and algorithms files. The [example manifest](../examples/answers.json) supplies the sample selector. The 10,000-round monkey simulation is linked as a CLI download on the puzzle page because it can exceed the worker deadline.

## Performance and correctness

[The snapshots](../benchmarks/results/) are shared by the chart, engine
profiles and comparison tables. [studies.py](studies.py) checks public source
digests, expected answers and coverage before rendering. It uses the same
[scorecard](../benchmarks/scorecard.py) as the local corpus runner. A longer
correctness check can confirm an answer without changing its timed score.
The [single-trial comparison](../benchmarks/results/candidate.json) covers
all nine desktop engines. The build checks every engine's inventory and
recomputes its counts and common-set medians from the
[public rows](../benchmarks/results/candidate.csv). The earlier seven-engine
medal study is separate. In that study the two long programs have a separate `results/extra.csv` with one observation
per desktop engine. The importer rejects missing or duplicated trials and
keeps both programs and the Santa 1.x example out of the medal totals.

Follow the [measurement instructions](../benchmarks/results/README.md) when
changing a workload. Review the numbers, methodology, exceptions and counts
on the [benchmark page](src/benchmarks.html) together. Building the site
requires neither private puzzle inputs nor installed native engines.


## Inside Santa

The [implementation registry](../implementations/engines.json) supplies the names, hosts, execution models, executable paths and lowercase route IDs. The [website profiles](src/engines.json) describe all nine desktop engines. The seven-engine benchmark archive has its own measured registry. Keep the set of engines in a historical comparison tied to the published measurements. Both `implementations/<id>/` and `inside/<id>/` use the same IDs as the Make selectors and benchmark rows.

The [guide sources](src/inside/) produce an overview and twelve linked chapters for each of the nine independent engines. Each Markdown file has one level-two heading per topic in the order of `labs.json`. End each section with `@source path|unique text|line count`. The path starts in the corresponding implementation directory. Dasher can also use repository paths under `shared/wasm/` for shared runtime helpers. The build generates line numbers and fails if it cannot identify the excerpt. The engine-specific [exercises](src/inside/exercises.json) override the shared lab on selected topics. The browser exercises use Dancer, as does the playground’s Bytecode view.

The overview illustrates one specific program with the bundled library and default optimisations. Its steps group work by input item. The step counts describe the example at the language level. They do not measure machine instructions or elapsed time. Cupid's tree comes from a small printer linked to its parser. Interpreting Santa shows the tree from the shared Santa parser running on Dancer. The other views show Dancer’s disassembly, Rudolph’s standalone LLVM output, Donner’s JVM instructions, Prancer’s BEAM disassembly, Comet’s generated Lisp forms, Vixen’s instruction table, Dasher’s emitted entry calls and Blitzen’s generated Racket forms. These captures are versioned to keep the regular website build independent of the native toolchains.

After changing an engine, the shared example or the library, refresh and review the captures. Run from the repository root. Name an engine after either script to use just its toolchain. Cupid also needs OCaml Findlib, Interpreting Santa needs only Dancer, Comet uses SBCL to print the forms, and Vixen compiles a small C++20 instruction printer. Dasher uses `wasm-tools print` and Blitzen runs a Racket printer in `src/inside/`. CI runs both scripts for each engine, with `capture.py --check` in place of an update.

```sh
make build IMPL=all
python3 website/check_labs.py
python3 website/check_labs.py dasher blitzen
python3 website/capture.py
git diff -- website/src/inside/captures.json
make check-website
```

The native exercise check compares both console output and returned values. Review the explanations and highlighted instructions in `guides.json` if the output changes. A missing highlight fails the site build.

## Compiling Santa

The [compiler walkthrough](src/compiler.html) at `inside/compiler/` uses
[compiler.py](compiler.py) to package the [Santa compiler modules](../reference/compiler/compiler/)
and their [shared Santa dependencies](../shared/santa/). The [lab](src/compiler.santa)
calls the same Core entry point as the local driver. It passes a minimal
library unit and a single virtual program. Dancer executes the compiler in
a fresh worker with a 30-second limit. The editor displays the resulting
WebAssembly text, without assembling or executing it. The fourth lesson
compiles a copy of the compiler's own `wat.santa` helper module.

The [tour controls](public/tour.js) are shared with Sleigh. Edits remain
in memory per lesson, and returning to an edited draft leaves it paused.
For a full local bootstrap, build Dancer and follow
[Compiling Santa](../reference/compiler/README.md).

## Interpreting Santa

The hosted interpreter has a [profile](src/interpreter-profile.md) and a
15-lesson course at `inside/interpreter/`. The [chapter text](src/interpreter.md)
provides a small runnable model, guest program and experiment per lesson.
[interpreter.py](interpreter.py) pairs these with excerpts from Interpreting Santa,
[shared Santa modules](../shared/santa/) or the standard library, a suggested edit and expected answers. Keep the anchors
unique. The build fails if it cannot extract an exercise from current source.

[progression](src/progression/) adds a runnable project to each chapter.
The first twelve chapters build a small interpreter. Chapters 13–15 load
Interpreting Santa and its dependencies at their repository paths. Each project is published as a JSON file map for Dancer
and a ZIP for local use. Edits to shared modules live in session storage.
The separate experiment below the project is local to that page.

[course.js](public/course.js) splices edits into a fresh copy in memory.
Dancer executes that program in a worker. The tree view reads the output of
the shared Santa parser. The last three lessons bootstrap the library, isolate
puzzle parts and run an edited interpreter inside a second copy. Browser
tests run every small model, inspect tokens and trees, check the original
and edited answers and reset the editors. Dancer supplies the host for these lessons.

## Reference projects

[Run Interpreting Santa](../reference/interpreter/) and [Santa in Lean](../reference/lean/)
have their own guides at `inside/santa-in-santa/` and `inside/lean/`. They share
a sample selector and the same six programs. Keep these pages outside the
engine registry. The registry describes independent production CLIs.

The interpreter page loads a bundled copy of the interpreter modules and optionally
`standard.santa` as text. Dancer executes the interpreter in a fresh worker
on each click. Editor text enters the interpreter as a quoted string. An
edit or a sample change cancels outstanding work. The playground link
carries just the guest program and waits for the reader to choose Run.

The Lean page displays recorded values and producer counts. Its comparison
button runs Dancer. The normal static build needs no Lean installation.
After changing the model, parser, library, Unicode data or examples, run
the following from the repository root with Dancer built and Lean installed.

```sh
make check-interpreter check-lean
python3 website/reference.py
make check-website
```

Review and commit [the recorded observations](src/inside/observations.json)
alongside the source change. The builder compares the source fingerprint
and extracts the displayed theorem directly from [Laws.lean](../reference/lean/Laws.lean).
Chromium checks the two library paths and direct Dancer execution for
every recorded example.

## Sleigh in the browser

[Learn Sleigh](src/sleigh.html) pairs handwritten programs with their Santa
counterparts. [Sleigh in Sleigh](src/sleigh-tour.html) steps through the
reader, macros, interpreter and compiler. [sleigh.py](sleigh.py) sources the
two puzzle examples from the dialect directory. In the playground **Run**
uses the first test fixture as the puzzle input. The tour keeps the
original Dive! file and runs its test.

The build writes `sleigh.json`, a virtual file map of the checked-in seed,
shared modules and a [small driver](src/sleigh.santa). Only the Sleigh actions
and **Translate a copy** load this bundle. The worker passes editor text as
a quoted string. It uses the compiler printers to display expanded forms
before placeholder lifting and to generate Santa. **Run** and **Run tests**
execute that Santa on a fresh Dancer instance without the compiler files.
The existing timeout includes expansion. A shared link such as
`playground/#example=double.sleigh&dialect=sleigh` opens without running.
The Santa project editor retains its files while you switch dialects.
Sleigh and translation take a single file. Use the repository launcher for
Sleigh projects with imports. Tinsel and bytecode remain Santa tools.

The final experiment compiles the editable `sleighcompile.sleigh` module
with the seed, replaces its generated module in the worker’s file map and
compares a second emission with the first. The other modules stay fixed.
Use `make check-sleigh-bootstrap` and `make check-sleigh-self` for the
full compiler checks. [The browser tests](test_playground_files.py) cover
both translation directions, draft isolation, sample answers, diagnostics,
the eight live steps and editing the compiler.
