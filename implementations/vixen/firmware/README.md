# Vixen on ESP32-S3

The board parses and evaluates Santa programs locally. Vixen embeds
[the standard library](../../../stdlib/standard.santa) and builds the
same [C++20 VM](../vixen.cpp) as the desktop CLI. The serial host provides
Core and Runner, including virtual files for imports. There is no on-device
filesystem, network, GPIO API or Tinsel installation.

## Build from the repository root

Activate [ESP-IDF 5.4.2](https://github.com/espressif/esp-idf/releases/tag/v5.4.2)
with the ESP32-S3 tools installed. The tested compiler is Xtensa GCC 14.2.
Use GNU Make, Ninja and a POSIX shell. ESP-IDF generates a separate Ninja
build for each target. Set `JOBS` to control build parallelism (default 2).
Neither target flashes a board.

```sh
. "$IDF_PATH/export.sh"
make firmware IMPL=vixen
make emulate IMPL=vixen
```

| Target | Output under `implementations/vixen/firmware/` | Memory |
| --- | --- | --- |
| `firmware` | `build-board/` with bootloader, partition table and app | Octal PSRAM |
| `emulate` | `build-qemu/flash.bin` and a 16-case smoke run | Quad PSRAM |

Each build has a separate generated `sdkconfig`. If board settings change,
use a fresh build directory. Keep the two configurations separate.
**Never flash the QEMU image to a module with octal PSRAM.**

## Emulated board

Add Espressif's [QEMU esp-develop-9.2.2-20260417](https://github.com/espressif/qemu/releases/tag/esp-develop-9.2.2-20260417)
to PATH. ESP-IDF 5.4.2's default QEMU 9.0.0 lacks S3 PSRAM emulation.
The probe launches `qemu-system-xtensa -machine esp32s3 -m 8M` and
reuses that boot for the selected cases. The smoke suite includes imports,
section rejection, Unicode, laziness and diagnostics.

From the repository root, evaluate a program, check a subset, or run the two
suites used in [CI](../../../.github/workflows/implementations.yml).
Pass arguments to the probe in `OPTIONS`. Report paths are relative to
the firmware directory. The timeout applies to each request independently.

```sh
make emulate IMPL=vixen OPTIONS="-e '1..=10 |> sum'"
make emulate IMPL=vixen OPTIONS="--match '^imports[.]'"
make emulate IMPL=vixen OPTIONS="--match . --timeout 450 --retry-timeout --report build-qemu/core.json"
make emulate IMPL=vixen OPTIONS="--suite runner --timeout 90 --retry-timeout --report build-qemu/runner.json"
```

The host sends original source and virtual files. It checks returned JSON,
status and diagnostics with the common [conformance checker](../../../conformance/).
The expected answer stays on the host. Runner mode translates test and
slow-test options to frame flags and selects just the additional section
cases. A report records the target, the image hash for QEMU, case IDs,
errors, timings and memory readings. QEMU can occasionally stall on serial
input on busy hosts. CI uses `--retry-timeout` to allow one fresh boot for
a timed-out fixture. Inspect `retried_timeouts` for the original failure.
A second timeout aborts the suite. A wrong answer, invalid frame or device
reset never triggers a retry. Without this option the first timeout aborts.
A pass requires a complete run with zero errors.

## Physical board checklist

1. Use a dedicated ESP32-S3 with **8 MiB octal PSRAM**, at least **4 MiB
   flash** and a UART0 connection. These settings suit an N8R8 module.
   Confirm the module, flash layout and serial port. Back up valuable data
   first. Flashing replaces the bootloader, partition table and app.
2. After `make firmware IMPL=vixen`, check the image checksum and validation
   hash in the build output. Run the following from the repository root,
   replacing the port with your board's UART0 connection.

   ```sh
   cd implementations/vixen/firmware
   idf.py -B build-board -D SDKCONFIG="$PWD/build-board/sdkconfig" -p /dev/ttyUSB0 flash monitor
   ```

3. Look for `Vixen 2.0 / ESP32-S3` and the `vixen>` prompt at 115200 baud.
   A line is a complete program with a fresh environment. This one should
   return JSON with the value `220`.

   ```santa
   1.. |> filter(|n| n % 2 == 0) |> map(|n| n * n) |> take(5) |> sum
   ```

4. Close the monitor. Use the ESP-IDF Python environment with pyserial.
   From the firmware directory, reset the board when prompted for each
   command. Verify all 16 smoke cases pass before the longer runs.

   ```sh
   python3 probe.py --port /dev/ttyUSB0 --report build-board/smoke.json
   python3 probe.py --port /dev/ttyUSB0 --match . --timeout 450 --report build-board/core.json
   python3 probe.py --port /dev/ttyUSB0 --suite runner --timeout 90 --report build-board/runner.json
   ```

5. Record the module, firmware revision, toolchain, image hash and reports
   alongside any resets. CI checks the board build and the emulator.
   Physical timing, memory reliability and UART wiring need measurements
   on the intended module.

Use only trusted programs. A nonterminating evaluation can require a reset.
The 32 KiB input limit bounds request size. Available memory and running
time are separate constraints. The VM uses a 112 KiB task stack on core 1.
The CPU 0 idle watchdog remains enabled.

## Wire format

In addition to plain lines, UART0 accepts binary frames beginning with NUL,
a little-endian unsigned 32-bit payload length (5 to 32,768 bytes) and the
payload. A payload starts with one flags byte (Core = 1, test = 2, slow = 4),
one source field and zero or more path and content field pairs. Each field
is a 32-bit little-endian length followed by raw bytes. The entry is named
`case.santa`. Files exist only for that evaluation. Reads in line mode
always miss.

A binary reply starts with an ASCII line containing `RESULT`, status,
JSON byte length, elapsed microseconds, stack bytes never used, free heap
bytes and minimum free heap bytes. The JSON bytes follow, then CRLF and
the next prompt. Stop and reset on a transport error or a partial frame.

The timer includes JSON generation. The free heap sample is taken before
the reply is released. Stack and heap low-water marks are cumulative since
boot. Emulated timings support debugging. Compare device speed on physical
hardware under the same conditions.
