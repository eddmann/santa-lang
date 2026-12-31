# Santa website

The generator produces static HTML with relative links, local fonts, a pixel landscape drawn by [art.py](art.py) and two isolated WebAssembly modules built from Rust. It works at a domain root or a project subpath. The site requires an HTTP server to load the playground worker.

## Build from the repository root

Use Python 3.10+, Node 18+ (no npm packages), Make, a current stable Rust toolchain with Cargo, and the wasm32-unknown-unknown standard library.

```sh
python3 -m venv .venv
. .venv/bin/activate
pip install -r website/requirements.txt
rustup target add wasm32-unknown-unknown
make website
python3 -m http.server 3000 --directory website/dist
```

`make serve` combines the last two steps. For content-only changes, use `python3 website/build.py` after `make wasm` has built both Dancer and Tinsel. The [website workflow](../.github/workflows/website.yml) tests the generated directory. To publish, run the [deployment workflow](../.github/workflows/deploy.yml) on `main` with **Publish the website** ticked. It sends that same artifact to `gh-pages` after all six verification workflows pass.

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
```

Use `CHROMIUM` for an existing executable. The browser checks use an ephemeral loopback server. They visit every generated page at mobile and desktop widths and check keyboard access, the Santa and engine service filters, the editable first program, all eight interactive drawings, pipeline stages, the Tinsel preview and diagnostics, format and undo, static diagnostics and type navigation, the nine puzzle pages, all benchmark controls and the measured program link alongside the Inside Santa labs and Dancer examples. The Node test uses Node 18+ and needs no packages. The browser does not expose host reads to Santa. [The file tests](test_playground_files.py) also cover large output, exhausted memory, slow downloads, saved drafts, copy buttons, skip links and colour contrast. User code runs in a fresh worker with an eight-second deadline that starts once the module has loaded. [worker.js](public/worker.js) shortens long output before it reaches the page. Course projects and the final Prancer lab allow 45 seconds for nested interpretation. Shared playground links carry the program or its entire virtual file map in the URL fragment. Start a two-file project with `playground/#project=imports`. Edits stay in session storage under the link that opened them until **Reset**.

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

The homepage pipeline passes the edited totals as a string to Santa. Selecting a line runs the program through that stage. The playground link carries exactly that source. The [Inside Santa diagram](src/inside/trace.santa) gets its intermediate values from another Santa program at build time. The playback controls illustrate evaluation order for all six implementations.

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

Follow the [measurement instructions](../benchmarks/results/README.md) when
changing a workload. Review the numbers, methodology, exceptions and counts
on the [benchmark page](src/benchmarks.html) together. Building the site
requires neither private puzzle inputs nor installed native engines.


## Inside Santa

The [implementation registry](../implementations/engines.json) supplies the names, executable paths and lowercase route IDs. The [website profiles](src/engines.json) describe each engine. Both `implementations/<id>/` and `inside/<id>/` use the same IDs as the Make selectors and benchmark rows.

The [guide sources](src/inside/) produce an overview and twelve linked chapters for each of the five independent engines. Each Markdown file has one level-two heading per topic in the order of `labs.json`. End each section with `@source path|unique text|line count`. The path starts in the corresponding implementation directory. The build generates line numbers and fails if it cannot identify the excerpt. The engine-specific [exercises](src/inside/exercises.json) override the shared lab on selected topics. The browser exercises use the same Dancer worker as the playground.

The overview illustrates one specific program with the bundled library and default optimisations. Its steps group work by input item. The step counts describe the example at the language level. They do not measure machine instructions or elapsed time. Cupid's tree comes from a small printer linked to its parser. Prancer shows the tree from its own parser running on Dancer. The other views use Dancer's disassembler, Rudolph's standalone LLVM output, Donner’s JVM instructions and Olive's BEAM disassembler. These captures are versioned to keep the regular website build independent of the native toolchains.

After changing an engine, the shared example or the library, refresh and review the captures. Run from the repository root. Name an engine after either script to use just its toolchain. Cupid also needs OCaml Findlib, and Prancer needs only Dancer. CI runs both scripts for each engine, with `capture.py --check` in place of an update.

```sh
make build
python3 website/check_labs.py
python3 website/capture.py
git diff -- website/src/inside/captures.json
make check-website
```

The native exercise check compares both console output and returned values. Review the explanations and highlighted instructions in `guides.json` if the output changes. A missing highlight fails the site build.

## Building Santa in Santa

The sixth implementation has a [profile](src/prancer-profile.md) and a
15-lesson course at `inside/prancer/`. The [chapter text](src/prancer.md)
provides a small runnable model, guest program and experiment per lesson.
[prancer.py](prancer.py) pairs these with excerpts from Prancer or the
standard library, a suggested edit and expected answers. Keep the anchors
unique. The build fails if it cannot extract an exercise from current source.

[progression](src/progression/) adds a runnable project to each chapter.
The first twelve chapters build a small interpreter. Chapters 13–15 load
Prancer itself. Each project is published as a JSON file map for Dancer
and a ZIP for local use. Edits to shared modules live in session storage.
The separate experiment below the project is local to that page.

[course.js](public/course.js) splices edits into a fresh copy in memory.
Dancer executes that program in a worker. The tree view reads the output of
Prancer’s own parser. The last three lessons bootstrap the library, isolate
puzzle parts and run an edited interpreter inside a second copy. Browser
tests run every small model, inspect tokens and trees, check the original
and edited answers and reset the editors. No native build of Prancer is needed.

## Reference projects

[Run Prancer](../implementations/prancer/) and [Santa in Lean](../reference/lean/)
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
make check-prancer check-lean
python3 website/reference.py
make check-website
```

Review and commit [the recorded observations](src/inside/observations.json)
alongside the source change. The builder compares the source fingerprint
and extracts the displayed theorem directly from [Laws.lean](../reference/lean/Laws.lean).
Chromium checks the two library paths and direct Dancer execution for
every recorded example.
