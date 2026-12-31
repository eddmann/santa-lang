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
{% elif id=='olive' %}
Run `make -C implementations/olive inspect` for a disassembly of a closure example.
{% elif id=='dancer' %}
Try the **Bytecode** button in the [playground](../../playground/#example=double.santa) to inspect the compiler output for a script.
{% endif %}

## Trade-offs

{{trade}}

## A measured example

With [Santa `{{measured.santa[:8]}}`]({{repo}}/tree/{{measured.santa}}), doubling and summing 8,000 integers from source took a median **{{pipeline[id].cpu.median|reading}} ms of CPU time** and **{{pipeline[id].wall.median|reading}} ms elapsed**. These figures include startup across three CLI runs on shared Linux hardware. {% if id=='rudolph' %}A prebuilt executable took **{{pipeline.rudolph_native.cpu.median|reading}} ms** and **{{pipeline.rudolph_native.wall.median|reading}} ms** respectively. {% endif %}[Inspect all three trials](../../benchmarks/).

## Whole puzzles

Using the same build, {{name}} completed **{{results.under}} of {{total}}** programs from [Advent of Code `{{measured['advent-of-code'][:8]}}`](https://github.com/eddmann/advent-of-code/tree/{{measured['advent-of-code']}}) under 12 CPU seconds in every trial. Across the programs that earned Silver, its typical peak memory was **{{"%.1f"|format(results.memory)}} MiB**. Three workers shared the host with other checks. [Explore {{name}}’s puzzle results](../../benchmarks/?engine={{id}}#puzzles).

## Explore further

- [Architecture guide]({{repo}}/blob/main/implementations/{{id}}/ARCHITECTURE.md)
- [Build and CLI reference]({{repo}}/tree/main/implementations/{{id}})
- [Compare all six implementations](../)
