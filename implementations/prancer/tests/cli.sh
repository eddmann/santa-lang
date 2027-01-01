# Behaviour of the launcher and the process that the warm bridge cannot show.
set -eu
tmp=$(mktemp -d "${TMPDIR:-/tmp}/prancer-cli.XXXXXXXX")
trap 'rm -r "$tmp"' EXIT
status() { code=0; "$@" || code=$?; }

# Every command must work through links, relative and absolute.
mkdir "$tmp/bin"
for name in santa santac santa-run santa-core santa-disasm; do
    ln -s "$PWD/$name" "$tmp/bin/$name"
done
ln -s santa "$tmp/bin/again"
test "$("$tmp/bin/again" -e '6 * 7')" = 42
test "$("$tmp/bin/santa-core" -e '6 * 7')" = 42
printf '6 * 7' > "$tmp/a:b.santa"
"$tmp/bin/santac" "$tmp/a:b.santa" "$tmp/out.beam"
test "$("$tmp/bin/santa-run" "$tmp/out.beam")" = 42

# A trailing slash asks for a directory.
status ./santa "$tmp/a:b.santa/" > "$tmp/out" 2> "$tmp/err"
test "$code" = 1
test ! -s "$tmp/out"

# A colon does not make a file name a URL.
(cd "$tmp" && test "$(bin/santa -e 'read("a:b.santa")')" = '"6 * 7"')

# Every error code works in a program that loads no other module for it.
for code in Type Arity Pattern Domain Empty Hash Numeric ZeroDivision Regex; do
    ! ./santa -e "require(false, \"$code\")" 2> "$tmp/err"
    test "$(head -n 1 "$tmp/err")" = "$code error at line 1, column 1"
done

# Finished results appear at once and survive a later failure.
status ./santa -e 'part_one: 42
part_two: 1/0' > "$tmp/out" 2> "$tmp/err"
test "$code" = 2
test "$(cat "$tmp/out")" = 'Part one  42'
status ./santa -t -e 'part_one: input / 0
test: { input: 1; part_one: 1/0 }' > "$tmp/out" 2> "$tmp/err"
test "$code" = 2
test ! -s "$tmp/out"
status ./santa -t -e 'part_one: 10 / input
test: { input: 5; part_one: 2 }
test: { input: 5; part_one: 3 }
test: { input: 0; part_one: 3 }' > "$tmp/out" 2> "$tmp/err"
test "$code" = 2
test "$(cat "$tmp/out")" = 'Test 1  pass
Test 2  fail
  Part one  expected 3, got 2'

# The arguments of one call may be a String that is far too long together.
status ./santa -e 'let s = "a" * 10000000; puts(..[s] * 100000)' > "$tmp/out" 2> "$tmp/err"
test "$code" = 2
test "$(head -n 1 "$tmp/err")" = 'Resource error at line 1, column 25'

# Stop when nobody can read the output, with one line about it.
stopped() {
    test "$(cat "$tmp/code")" = 1
    test "$(wc -l < "$tmp/err")" -le 1
}
for format in text jsonl; do
    { status ./santa -o "$format" -e '1.. |> each(|x| puts(x))' 2> "$tmp/err"; echo "$code" > "$tmp/code"; } | head -n 1 > "$tmp/out"
    stopped
done
if [ -w /dev/full ]; then
    for format in text json; do
        status ./santa -o "$format" -e 1 > /dev/full 2> "$tmp/err"
        echo "$code" > "$tmp/code"
        stopped
    done
fi
