# How Prancer compiles a closure to BEAM instructions

Running `make inspect` compiles [examples/closures.santa](../examples/closures.santa), loads it in a second Erlang VM and prints `12`. The disassembler uses OTP's `beam_disasm:file/1`. Instruction labels and register assignments can change between OTP releases.

```santa
let multiplier = |x| |y| x * y
let double = multiplier(2)
[1, 2, 3] |> map(double) |> sum
```

Open `_build/closures.disasm` and follow these calls.

1. A `make_fun3` instruction creates the code for a lambda. The generated function receives the capture descriptor, argument list and function value. `santa_rt:lambda/5` gives each evaluation a fresh identity.
2. The outer function matches its argument list to bind `x` in a BEAM register. It passes that value in a one-entry map to `santa_env:capture/2` when constructing the inner function. The descriptor travels alongside the code, so the store collector can trace it directly.
3. In the inner function `santa_env:enter/3` installs the capture. `santa_env:read/2` resolves `x`, and the parameter `y` comes directly from the argument list. `santa_value:op/4` performs multiplication with the original Santa source position for diagnostics.

A direct recursive definition can receive its own function value without an extra location. A forward reference, mutable definition or memoized self-reference still uses the reservation path. Generated tail calls return requests to `santa_rt:tail/3` and the dispatcher loops over them. The collector traces outgoing calls and pending memo writes before dropping dead locations. The EUnit disassembly test checks closure creation and operator dispatch.
