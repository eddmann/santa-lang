## Send source to a small machine

Vixen can evaluate the same Santa program in a desktop process and on an ESP32-S3. The serial host accepts a line of source and returns JSON. The computer sending that line can be as simple as a terminal. Parsing, compiling and running the program all happen on the board.

Follow the two calls to `link` below. The first reads the library source embedded in the firmware. The second reads your program. Once the compiler has checked the code, the Runner installs the library bindings and launches the script. Try [following the instruction table](../../inside/?engine=vixen#trace) for the user program alone.

@source runner.inc|int run(SV src,string& json)|11

## Pack an expression into a table

The scanner recognises `..=` as a single operator. When parsing `1..=6`, the compiler records two literal instructions and a binary instruction that refers to both of them. It can keep those references small by using integer positions in a table.

The compiler stores child positions together in `edges`. Each row remembers where its children start and how many to read. In the standalone example the last row is a block pointing at the declaration and the outer pipe. Start there and follow the numbers back to the inputs.

@source compiler.inc|int id=int(code.size())|5

## Fit a small number in one word

On an ESP32-S3 a machine word holds 32 bits. Vixen uses the lowest bit to recognise a small Integer. Shift the number left by one place and set that bit. The Integer `3` therefore travels through the VM as the bit pattern for `7`. A signed shift back recovers `3`.

That leaves 31 signed bits, including the sign. A larger Integer can live in a separate object. This is a storage decision. Crossing the limit keeps the Santa type and exact value. A 64-bit desktop can keep larger Integers in a single word before taking the same slower path.

@source values.inc|bool small() const|5

## Pause a multiplication halfway through

When the VM reaches `x * 2`, it has two more expressions to evaluate. A frame records the current instruction and a phase. The first phase requests the left child. When that child finishes, the VM saves its result in `f.x` and requests the right child. The field `last` now provides the other operand.

A pipe starts out much the same way. The last step calls a function with the saved input. See if you can find the extra phase that waits for that call to finish. A short-circuiting operator can skip an entire child when the left value decides the result.

@source execute.inc|case Binary: {|18

## Leave a slot for the range

In `map(double)`, the callback is already available and the collection is missing. Vixen pads the argument list to the required length using a hole marker. The VM then constructs a partial application holding the function, the callback and the open slot.

The pipe supplies a range. The VM walks the saved slots, fills the hole and resumes the call. A real `nil` in an argument slot would stay there. This distinction is also what makes an explicit placeholder useful when you want to fix a later argument first.

@source call.inc|auto supply=|18

## Keep the observed prefix of a sequence

Two arms of a match can inspect the same lazy input. A probe records what Vixen has already asked for at a particular place in the pattern. If one arm fails, the next arm can read that prefix without running the producer again.

What happens when a rest pattern captures a tail? Earlier arms might already have pulled items from it. The tail has to replay those saved values before resuming the unobserved part. In the first branch of the code below, the offset on a new cursor advances by one. The original cursor remains usable.

@source pattern.inc|void VM::pullStep|14

## Share a prefix and then fork

Start with `xs = [1, 2, 3]` and evaluate `ys = xs + [4]`. Here Vixen can append to a shared backing store. The view for `xs` still exposes three items. The one for `ys` exposes four.

Now evaluate `xs + [5]`. The fourth position in the store already contains a value visible through `ys`. Vixen copies the three visible items into a separate store before appending. Appending to `ys` instead would let the VM keep extending the first store in this example. Change the destination below to see where the two paths diverge.

A List such as `[0] * 1000000` takes another route. Vixen builds one page of 32 zeros. Each level above it can refer to the same child 32 times. Editing one slot copies a path down to a new page. The other paths still lead to zeros. A page holding only integers gives the garbage collector no further references to follow.

@source operator.inc|a.type()==List && b.type()==List|19

## Resume an unfold step

A lazy sequence remembers a seed and a function for advancing it. Vixen saves the current scope in a frame and calls that function. When it returns, the VM checks for the end marker. An ordinary result must be a pair containing an item and the new seed.

Returning `[nil, next]` yields a real item. Returning `nil` ends the sequence. In the exercise, compare the number of steps before and after consuming a limited view. Waiting to pull an item can save both work and memory.

@source pattern.inc|state.context=x[2]|13

## Find every route to a live value

A small device still needs to keep closures alive after their creator returns. Vixen begins a collection at an instruction boundary. It gathers roots from the current scope, suspended frames, loaded modules and other VM state. Even a saved value waiting for a second operand can keep a whole List alive.

The collector follows the references iteratively, then sweeps unmarked objects. This also lets it recover a cycle such as a recursive function pointing back at its binding. In the counter exercise, the two names for one function keep the same cell reachable. A second call to the factory creates a new cell.

@source vm.inc|void collect()|17

## Build the library on the device

Vixen installs a small set of services in the initial environment. The names include `unfold` and `require`. Then it evaluates the ordinary Santa definitions in `standard.santa`. A function like `seq` can refer to services and to other functions in that environment.

Take a look at [sum](../../../library/#fn-sum). The definition first checks and saves every input in case a Decimal changes the choice of zero. Then it adds the saved items. The [execution diagram](../../../inside/?engine=vixen#trace) shows both passes. On a small heap the cost of saving the inputs matters even if the producer is lazy.

@source runner.inc|auto service=|17

## Give small Lists their own storage

One producer step might return `[value, next]` thousands of times. Allocating a full collection object and a separate backing array for each pair can use more memory for bookkeeping than for the items.

Vixen can keep one- and two-element List literals in a reusable slot. A slot holds two values and collector metadata. On the ESP32-S3 it occupies three words. The collector marks the slot and traces its contents, so an item can itself be another short List. The representation changes where the values live. It leaves the order and visibility of callback effects alone.

@source values.inc|V pack(const V* items|12

## Measure the right machine

Use the desktop build to inspect program behaviour, then [run the firmware](../../../implementations/vixen/#run-on-an-esp32-s3) to see what fits. The VM stack grows in blocks of frames on the heap. Parsing and some runtime helpers still need native stack space. A successful desktop run gives no guarantee that a particular input fits the device.

In a framed serial reply, the firmware reports the time spent evaluating the program and producing JSON. The stack and heap low-water marks cover the whole boot. Reset the board before comparing two programs if you need separate readings. QEMU can exercise the serial protocol and check answers, but its timing depends on the host.

@source firmware/main/console.cpp|int64_t start = esp_timer_get_time()|12
