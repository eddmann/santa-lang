The numbers become 2, 4, 6, 8, 10 and 12. Their sum is **42**. Change the upper bound to 3 and try predicting the answer before running it again.

[Learn how pipes work](../learn/) · [Step through the calculation](../inside/#trace) · [Open the original in the playground](../playground/#example=double.santa)

## Run locally

Start with [Dancer](../implementations/dancer/), the Rust bytecode VM. On Linux, install Git, Make, Python 3.10+, Rust 1.85.1 or newer, Cargo, a C compiler, pkg-config and development packages for libcurl, OpenSSL and zlib.

Get the [Santa 2.0 source]({{repo}}/tree/{{revision}}). If you already have that checkout, skip the first three commands.

```sh
git clone {{repo}}.git
cd santa-lang
git checkout {{revision}}
make build IMPL=dancer
export PATH="$PWD/implementations/dancer/target/release:$PATH"
santa examples/fundamentals/double.santa
```

## Run a file

```sh
santa examples/fundamentals/squares.santa
santa -t examples/advent-of-code/floors.santa
```

The first command prints `220`. The second runs one test. The [CLI specification](../specification/#s11) describes JSON output, standard input and exit codes.

## Pick an engine

Choose from [five independent engines and a hosted interpreter](../implementations/). To see how Santa works from the inside, [build Prancer in Santa](../inside/prancer/).

## Looking for Santa 1.x?

This site covers Santa 2.0, a new edition of the language with new implementations. Donner, Prancer and Tinsel are names that 1.x used for different programs. [Read the Santa 1.x documentation]({{repo}}/tree/22bd6cb15a070706fd1796e8a79988674fb6df3e/docs).
