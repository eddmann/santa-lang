## Check a program

Open [a small example](../playground/#code=let+double+%3D+%7CInteger%28x%29%7C+x+%2A+2%0Adouble%28false%29) and press **Check**. Select the diagnostic to jump to the typed parameter. Replace `false` with `21` and check again. Expand **Inferred types** to see what Tinsel knows about `double`.

Tinsel checks your code without running it. It can spot unknown names, calls with incompatible arguments and some invalid operations. An unknown type means the checker needs more information. A clean check cannot guarantee a program will run or produce the right answer.

## Format in the playground

Select **Format** or press **Shift + Alt + F** in the [playground](../playground/). Tinsel parses the whole file before changing it. **Undo format** restores the original until your next edit. A syntax error leaves the editor untouched and shows the line and column.

## Use either command locally

From the Santa repository, `make build IMPL=dancer` builds Dancer with Tinsel. Substitute `cupid`, `rudolph`, `donner`, `prancer`, `comet` or `vixen` to use another engine. With the engine directory on your path, try

```sh
santa check examples/
santa check --types -e 'let double = |Integer(x)| x * 2'
santa check --json solution.santa
santa fmt --check examples/
santa fmt --diff examples/
santa fmt --write examples/
```

You can also use Tinsel on its own. With Rust 1.85+ and Cargo, run

```sh
cargo install --locked --path tooling/tinsel/crates/cli
echo 'let total=xs|>map(abs)|>sum' | tinsel fmt
tinsel check --types solution.santa
```

Both commands read stdin when given no source. `fmt` prints a formatted copy, `fmt --check` lists files that would change and `fmt --diff` previews the changes. Only `fmt --write` replaces files. Directory mode visits regular `.santa` files and skips symbolic links.

| Exit | `check` | `fmt` |
| --- | --- | --- |
| 0 | No diagnostics | Success |
| 1 | Diagnostics found | Differences in check or diff mode |
| 2 | Invocation or input error | Invocation, source or file error |

## What stays yours

Tinsel uses two spaces and a soft limit of 88 columns. It preserves comments, literal spellings and the grouping of expressions. It reparses the result, checks the structure and verifies that another pass gives exactly the same bytes.

Choosing better names and extracting functions are author decisions. Explore [worked puzzles](../advent-of-code/) or read the [complete formatting rules](../formatting/) and [CLI contract](../formatting/#20-tinsel).
