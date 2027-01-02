## Check a program

[Open a type mismatch](../playground/#code=let+double+%3D+%7CInteger%28x%29%7C+x+%2A+2%0Adouble%28false%29) and press **Check**. Select the diagnostic to find the problem. Replace `false` with `21`, check again and expand **Inferred types**.

Tinsel checks names, calls and some operations without running the program. An unknown type means it needs more information. Run the code to check the result.

## Format in the playground

**Format** or **Shift + Alt + F** formats the current file. **Undo format** restores it until the next edit. Syntax errors leave your text intact.

Tinsel uses two spaces and a soft limit of 88 columns. It preserves comments, literal spellings and grouping. It reparses its output and checks that a second pass produces the same bytes.

## Use either command locally

[Build Santa](../learn/#run-locally), then try these commands from the repository root.

```sh
./santa check --types examples/fundamentals/double.santa
./santa fmt --check examples/
./santa fmt --diff examples/
```

`fmt` prints a copy. Only `fmt --write` replaces files. Both commands read standard input when you omit the source.

| Exit | `check` | `fmt` |
| --- | --- | --- |
| 0 | No diagnostics | Success |
| 1 | Diagnostics found | Differences in check or diff mode |
| 2 | Invocation or input error | Invocation, source or file error |

[Standalone installation and options]({{repo}}/tree/{{revision}}/tooling/tinsel/) · [Formatting rules](../formatting/) · [CLI contract](../formatting/#20-tinsel)
