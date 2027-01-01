# Test the interpreter lessons

From the repository root, build Dancer and run all 15 examples.

```sh
make build IMPL=dancer
python3 website/src/progression/check.py
```

Set `SANTA` to another Santa executable to use a different host. The final
example runs the interpreter inside a second copy of itself and takes longer than the earlier ones.
After building Tinsel, check formatting with
`tooling/tinsel/target/release/tinsel fmt --check website/src/progression`.

Each entry in [steps.json](steps.json) supplies the source of a
`main.santa`, the module introduced in that lesson and the expected display
of the final value. The test adds one module at a time to a temporary
directory, so a reference to a later lesson fails. After changing an early
module, run the whole sequence to check its callers.

Lessons 1–12 build an expression interpreter. The Strings inside each
example use the small guest grammar. The surrounding Santa code creates
scopes, declares functions and supplies pattern arms. To experiment with
one of these lessons locally, save its entry source as `main.santa` next to
a copy of the numbered modules.

Lessons 13–15 use the complete reference interpreter. The test supplies the
same files as the browser project. It keeps imports relative to
[Interpreting Santa](../../../reference/interpreter/) and
[the shared modules](../../../shared/santa/), then generates two
String modules in the temporary directory. `standard.santa` contains the
shared library source. `bundle.santa` contains the portable edition of
Interpreting Santa produced by `bundle.interpreter()`. Both come from the checkout,
so changes to the library and interpreter are included in the test.
