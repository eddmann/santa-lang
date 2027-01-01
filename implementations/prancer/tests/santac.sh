# Run the public compiler so exit status and on-disk preservation are tested together.
set -eu
tmp=$(mktemp -d "${TMPDIR:-/tmp}/prancer-santac.XXXXXXXX")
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

# A compiled program explains an error without its source files.
printf 'let total = 1\n\ttotl\n' > "$tmp/lib.santa"
./santac "$src" "$tmp/bad.beam"
cp "$tmp/library" "$tmp/lib.santa"
code=0
./santa-run "$tmp/bad.beam" 2>"$tmp/error" || code=$?
test "$code" = 2
cat > "$tmp/message" <<'END'
Name error in lib.santa, line 2, column 2

  2 |  totl
       ^^^^
Unknown name `totl`. Did you mean `total`?
END
cmp "$tmp/error" "$tmp/message"

# Erlang must not load modules from the directory a user runs Santa in. A decoy
# on the module path prints its name, and maps is one that booting needs.
mkdir "$tmp/decoys"
for module in maps standard_error compile json beam_disasm santa_host; do
    printf -- '-module(%s).\n-export([x/0]).\n-on_load(x/0).\nx() -> erlang:display(decoy),ok.\n' "$module" \
        > "$tmp/$module.erl"
    erlc -o "$tmp/decoys" "$tmp/$module.erl"
done
here=$PWD
(
    cd "$tmp/decoys"
    printf 'read("note.txt")\n' > local.santa
    printf 'here' > note.txt
    test "$("$here/santa" -e '6 * 7' 2>&1)" = 42
    test "$("$here/santa" local.santa 2>&1)" = '"here"'
    cp local.santa é.santa
    case $(echo é.santa | LC_ALL=C "$here/tools/persistent" 2>&1) in
        *decoy*) exit 1;; *'"exit":0'*) ;; *) exit 1;;
    esac
    test "$("$here/santac" local.santa local.beam 2>&1)" = ''
    test "$("$here/santa-run" local.beam 2>&1)" = '"here"'
    case $("$here/santa-disasm" local.beam 2>&1) in *decoy*) exit 1;; esac
)
code=0
./santa -e "$(printf '"\377"')" >"$tmp/output" 2>"$tmp/error" || code=$?
test "$code" = 1
test ! -s "$tmp/output"
grep -q 'valid UTF-8' "$tmp/error"

# A puzzle input that cannot be saved in full must not reach the next run.
# Writes past 64 KiB fail here as they would on a full disk.
mkdir "$tmp/puzzle"
(
    trap '' XFSZ
    ulimit -f 128
    erl -noshell -noinput -pa ebin -eval '
        [Base]=init:get_plain_arguments(),
        Body=binary:copy(<<"0123456789abcde\n">>,8192),
        put(santa_base,list_to_binary(Base)),put(santa_token,<<"synthetic">>),
        put(santa_transport,fun(_,_) -> {200,[],Body} end),
        Body=santa_host:read(<<"aoc://2020/3">>),
        {ok,[]}=file:list_dir(Base),
        halt(0).' -extra "$tmp/puzzle"
)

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
