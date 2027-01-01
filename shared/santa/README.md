# Santa modules shared by the readers

[Interpreting Santa](../../reference/interpreter/) and [Sleigh](../../dialects/sleigh/)
each have their own evaluator, call protocol, environment and rollback
logic. They import these ten Santa modules as ordinary source files.
The [Lean model](../../reference/lean/) loads the Santa parser directly.
The modules are internal to this repository. Programs still start with
the public [standard library](../../stdlib/).

| Files | Responsibility |
| --- | --- |
| [lexer](syntax/lexer.santa), [literals](syntax/literals.santa) | Scan Santa tokens, decode strings and convert numbers. |
| [operators](syntax/operators.santa), [bindings](syntax/bindings.santa), [expand](syntax/expand.santa) | Define operator precedence, inspect patterns and lift placeholders into functions. |
| [cursor](frontend/cursor.santa), [parser](frontend/parser.santa) | Read Santa source into syntax trees. Sleigh has its own reader for Lisp forms and uses this one for Santa modules and translation. |
| [linker](modules/linker.santa) | Resolve relative paths, detect cycles and order dependencies. Each interpreter decides how to initialize and cache module values. |
| [diagnostics](diagnostics.santa) | Record source positions and report errors and optional trace events to the host. |
| [runner](runner.santa) | Register puzzle sections and run parts and tests through callbacks supplied by each interpreter. |

## Host tools

[santa_bundle.py](santa_bundle.py) packages trusted modules in dependency
order for single-file drivers. The guest linker handles program imports
separately. [santa_host.py](santa_host.py) runs a driver and reads guest
diagnostics from the host CLI. Neither tool evaluates Santa syntax.

The shared modules can import each other. Keep evaluator and dialect
imports in the callers.
The two clean [bootstrap stages](../../dialects/sleigh/bootstrap.py)
contain the shared modules and no Interpreting Santa files. After changing the reader,
run `make verify-interpreter`, `make verify-sleigh` and `make check-lean` with
a built Santa host. The course also includes these files in downloadable
projects. Run `python3 website/src/progression/check.py` to check each step.
