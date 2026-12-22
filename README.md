<p align="center"><a href="https://eddmann.com/santa-lang/"><img src="./docs/assets/logo.png" alt="santa-lang" width="400px" /></a></p>

# santa-lang

A functional, C-like programming language designed for solving [Advent of Code](https://adventofcode.com/) puzzles. [Read the docs →](https://eddmann.com/santa-lang/)

## santa-lang 2.0

**Do a lot with a little.** Functions, partial application and composition let small pieces express a complete puzzle solution. The [shared standard library](stdlib/README.md) defines 67 operations in ordinary Santa using 13 public services. RC1 includes exact integers, type patterns, explicit lazy views with `seq` and destructuring across Lists, ranges and streams.

The sequence model has two public primitives. `unfold(seed, step)` builds a lazy sequence and `uncons(xs)` reads one item and its tail. The library defines the lazy prefix `limit` and eager prefix `take` in Santa. Whole traversals run to exhaustion, so request a prefix before collecting an open sequence.

The [2.0 release candidate 1 · rc1-revised.6](docs/lang.txt) defines the language, standard library, puzzle runner and CLI. Start with the [implementer guide](spec/README.md), [grammar](spec/grammar.ebnf), [decision record](spec/decisions.md) or [conformance suite](conformance/README.md).

Run `make check-spec` with Python 3.10 or later. Run `make conformance SANTA=/path/to/santa` against a 2.0 CLI. The [1.0 specification](spec/1.0/lang.txt) remains available for existing releases.

## Features

- First-class functions and closures with tail-call optimization
- Functional pipelines (`|>`) and composition (`>>`)
- Pattern matching with `match` expressions and guards
- Lazy sequences and infinite ranges (`1..`)
- Persistent immutable data structures
- Placeholder syntax (`_ + 1`) for concise lambdas
- Built-in memoization support
- [Rich built-in function library](https://eddmann.com/santa-lang/builtins/) for AoC puzzles
- AoC runner with automatic input fetching

## Examples

### Language Features

```santa
// Pattern matching
let fibonacci = |n| match n {
  0 { 0 }
  1 { 1 }
  n { fibonacci(n - 1) + fibonacci(n - 2) }
};

// Pipelines and functional operations
let result = 1..10
  |> filter(|n| n % 2 == 0)
  |> map(_ * 2)
  |> sum;

// Lazy infinite sequences
let evens = 0.. |> filter(|n| n % 2 == 0) |> take(5);
```

### Advent of Code Solution

A complete solution for [AoC 2015 Day 1](https://adventofcode.com/2015/day/1):

```santa
input: read("aoc://2015/1")

part_one: {
  input |> fold(0) |floor, direction| {
    if direction == "(" { floor + 1 } else { floor - 1 }
  }
}

part_two: {
  zip(1.., input) |> fold(0) |floor, [index, direction]| {
    let next_floor = if direction == "(" { floor + 1 } else { floor - 1 };
    if next_floor < 0 { break index } else { next_floor }
  }
}

test: {
  input: "()())"
  part_one: -1
  part_two: 5
}
```

## Reindeer

The language has multiple implementations (affectionately called "reindeer") exploring different execution models and technologies.

| Codename                                                 | Type                     | Language   |
| -------------------------------------------------------- | ------------------------ | ---------- |
| [Comet](https://github.com/eddmann/santa-lang-comet)     | Tree-walking interpreter | Rust       |
| [Blitzen](https://github.com/eddmann/santa-lang-blitzen) | Bytecode VM              | Rust       |
| [Dasher](https://github.com/eddmann/santa-lang-dasher)   | LLVM native compiler     | Rust       |
| [Donner](https://github.com/eddmann/santa-lang-donner)   | JVM bytecode compiler    | Kotlin     |
| [Prancer](https://github.com/eddmann/santa-lang-prancer) | Tree-walking interpreter | TypeScript |

## Tooling

| Name                                                         | Description    | Language    |
| ------------------------------------------------------------ | -------------- | ----------- |
| [Workbench](https://github.com/eddmann/santa-lang-workbench) | Desktop IDE    | Tauri/React |
| [Tinsel](https://github.com/eddmann/santa-lang-tinsel)       | Code formatter | Zig         |
