**{{model}} · {{host}}**

{{intro}}

[{{tour}}](../../inside/{{id}}/{{topic}}/) · [All {{name}} chapters](../../inside/{{id}}/)

## Build and run

You need {{needs}} The shared build also uses Make, Python 3.10+ and Cargo with Rust 1.85+ for [Tinsel](../../tinsel/). Run these commands from the monorepo root.

```sh
make build IMPL={{id}}
implementations/{{id}}/{{binary}} --version
implementations/{{id}}/{{binary}} examples/fundamentals/double.santa
```

The answer is `42`.

## Follow a pipeline

{% raw %}{{double.santa}}{% endraw %}

{{trace}}

{% if id=='rudolph' %}
```sh
implementations/rudolph/target/release/santa --compile ./double --emit-llvm double.ll examples/fundamentals/double.santa
./double
```
{% elif id=='donner' %}
Inspect the two methods, then run the compiled program without the Santa launcher.

```sh
implementations/donner/santa bytecode examples/fundamentals/double.santa
implementations/donner/santa compile examples/fundamentals/double.santa -o double.jar
java -jar double.jar
```

To run several files in one JVM, pipe their paths to Donner. This example runs the same script twice.

```sh
printf '%s\n' examples/fundamentals/double.santa examples/fundamentals/double.santa | implementations/donner/santa --persistent
```

Look for `cache_hit` in each `done` record. The second request reuses the generated class, reads inputs again and starts with fresh program state.
{% elif id=='prancer' %}
Run `make -C implementations/prancer inspect` for a disassembly of a closure example.
{% elif id=='comet' %}
[Inspect the generated Lisp forms](../../inside/?engine=comet#trace) before SBCL compiles them. To reproduce that view locally, pipe the same file through the small printer used by this site.

```sh
cd implementations/comet
sbcl --script ../../website/src/inside/show_forms.lisp < ../../examples/fundamentals/double.santa
```

Look for `MAKE-FN` to find the body of double, then follow the two `INPUT` bindings through the pipes.
{% elif id=='vixen' %}
## Run on an ESP32-S3

The commands above use the desktop CLI. The firmware embeds the library and compiles Santa source on the device. Use a dedicated ESP32-S3 with 8 MiB octal PSRAM, at least 4 MiB flash and a UART0 connection. Check the memory type and port in the [firmware guide]({{repo}}/tree/main/implementations/vixen/firmware) before flashing.

In an activated ESP-IDF 5.4.2 environment, build the board image from the repository root. This command leaves the board untouched.

```sh
make firmware IMPL=vixen
```

After following the firmware guide to flash the board and open a serial monitor, use the `vixen>` prompt to send one complete program on a single line at 115200 baud.

```santa
1..=6 |> map(_ * 2) |> sum
```

The JSON reply contains `42`. Each line gets fresh bindings. The serial console has no network access or GPIO functions. To run this calculation without a board, install the Espressif QEMU release listed in the guide and use the emulator target. It builds a separate quad PSRAM image. Never put that image on the octal PSRAM board.

```sh
make emulate IMPL=vixen OPTIONS="-e '1..=6 |> map(_ * 2) |> sum'"
```

All timings below use the desktop executable. They cannot predict device speed.
{% elif id=='dasher' %}
Open [the same example in the playground](../../playground/#example=double.santa) and choose **Wasm**. Inspect the linked files and host imports, then download the module. To build a module locally and run it with the supplied host, use

```sh
./santa --impl dasher --emit-wasm double.wasm examples/fundamentals/double.santa
node implementations/dasher/host/cli.cjs double.wasm
```

[Inspect the calls in the emitted module](../../inside/?engine=dasher#trace). The module includes the linked program. It still needs a compatible Wasm engine and host imports. Compare [Compiling Santa](../../inside/compiler/), the teaching compiler that generates Wasm from Santa and can compile its own source.
{% elif id=='blitzen' %}
[Inspect the generated Racket forms](../../inside/?engine=blitzen#trace). You can also use the reader directly. Save the following as `double.rkt` at the repository root.

```racket
#lang santa
let double = |x| x * 2
1..=6 |> map(double) |> sum
```

Run `PLTCOLLECTS="$PWD/implementations/blitzen/collects:" racket double.rkt`. The trailing colon keeps Racket’s default collections on the search path.
{% elif id=='dancer' %}
Try the **Bytecode** button in the [playground](../../playground/#example=double.santa) to inspect the compiler output for a script.
{% endif %}

## Trade-offs

{{trade}}

## Whole puzzles

{% set row = candidate.engines[id] -%}
In the [nine-engine comparison](../../benchmarks/#candidate) at [Santa `{{candidate.santa[:8]}}`]({{repo}}/tree/{{candidate.santa}}), {{name}} matched all answers for **{{row.ok}} of {{candidate.programs}} programs** under {{candidate.budget}} CPU seconds. {% if row.over %}Another {{row.over}} finished correctly at or above the budget. {% endif %}{% if row.timeout %}We could not verify {{row.timeout}} within the time limits. {% endif %}{% if row.error %}{{row.error}} failed to run or returned a wrong answer. {% endif %}Each program ran once from a fresh CLI.

{% if candidate.shared %}
Across the {{candidate.shared}} programs within budget on every engine, {{name}} used a median **{{row.cpu_ms|reading}} ms** of CPU time and **{{row.rss_mib|reading}} MiB** of peak memory.
{% endif %}

{% if results %}
## Earlier pipeline study

With [Santa `{{measured.santa[:8]}}`](../../results/revisions.json), doubling and summing 8,000 integers from source took a median **{{pipeline[id].cpu.median|reading}} ms of CPU time** and **{{pipeline[id].wall.median|reading}} ms elapsed**. These figures include startup across three CLI runs on shared Linux hardware. {% if id=='rudolph' %}A prebuilt executable took **{{pipeline.rudolph_native.cpu.median|reading}} ms** and **{{pipeline.rudolph_native.wall.median|reading}} ms** respectively. {% endif %}[Inspect all three trials](../../benchmarks/).

## Earlier medal study

Using the same build, {{name}} completed **{{results.under}} of {{total}}** programs from [Advent of Code `{{measured['advent-of-code'][:8]}}`](https://github.com/eddmann/advent-of-code/tree/{{measured['advent-of-code']}}) under 12 CPU seconds in every trial. Across the programs that earned Silver, its typical peak memory was **{{"%.1f"|format(results.memory)}} MiB**. Four workers shared the host with other checks. [Explore {{name}}’s puzzle results](../../benchmarks/?engine={{id}}#puzzles).

{% else %}
## Preview status

Choose `IMPL={{id}}` explicitly. The [seven-engine medal study](../../benchmarks/#puzzles) predates this preview. For a local correctness check run `make conformance IMPL={{id}}`.
{% endif %}

## Explore further

- [Architecture guide]({{repo}}/blob/main/implementations/{{id}}/ARCHITECTURE.md)
- [Build and CLI reference]({{repo}}/tree/main/implementations/{{id}})
- [Compare implementations](../)
