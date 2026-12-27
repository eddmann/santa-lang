# Run the public compiler so exit status and on-disk preservation are tested together.
set -eu
tmp=$(mktemp -d "${TMPDIR:-/tmp}/olive-santac.XXXXXXXX")
trap 'rm -r "$tmp"' EXIT
src=$tmp/input.santa
printf 'import "./lib.santa"\n' > "$src"
printf '42\n' > "$tmp/lib.santa"
cp "$tmp/lib.santa" "$tmp/library"
cp "$src" "$tmp/original"
ln -s input.santa "$tmp/link.beam"
ln "$src" "$tmp/hardlink.beam"
printf 'unrelated data\n' > "$tmp/existing.beam"
cp "$tmp/existing.beam" "$tmp/expected"
./santac "$src" "$tmp/new.beam"
test "$(./santa-run "$tmp/new.beam")" = 42
cp "$tmp/new.beam" "$tmp/compiled"

for file in "$src" "$tmp/lib.santa" "$tmp/link.beam" "$tmp/hardlink.beam" "$tmp/existing.beam" "$tmp/new.beam"; do
    code=0
    ./santac "$src" "$file" 2>"$tmp/error" || code=$?
    test "$code" = 1
    grep -q 'Output file exists' "$tmp/error"
    cmp "$src" "$tmp/original"
    cmp "$tmp/lib.santa" "$tmp/library"
done
test -L "$tmp/link.beam"
cmp "$tmp/hardlink.beam" "$tmp/original"
cmp "$tmp/existing.beam" "$tmp/expected"
cmp "$tmp/new.beam" "$tmp/compiled"
