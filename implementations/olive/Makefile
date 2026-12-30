# Erlang/OTP 27+ and POSIX make. No network access during the build.
ERLC ?= erlc
ERL ?= erl
export ERL_FLAGS ?= +S 1:1 +A 1 +SDcpu 1 +SDio 1
SOURCES := $(sort $(wildcard src/*.erl))
LIB := ebin/santa_standard.beam
STANDARD := ../../stdlib/standard.santa
ARGUMENTS := ../../stdlib/arguments.txt

.PHONY: all test clean bridge inspect
all: $(LIB) ebin/arguments.txt

ebin _build:
	mkdir -p $@

ebin/.runtime: $(SOURCES) | ebin
	$(ERLC) +deterministic +debug_info -Werror -o ebin $(SOURCES)
	touch $@

$(LIB): ebin/.runtime $(STANDARD)
	$(ERL) -noshell -noinput -pa ebin -eval 'ok=santa_compile:build("$(STANDARD)","$@"),halt().'

# santa_message reads this only to explain an error.
ebin/arguments.txt: $(ARGUMENTS) | ebin
	cp $< $@

ebin/santa_tests.beam: tests/santa_tests.erl ebin/.runtime
	$(ERLC) +deterministic -Werror -o ebin $<

test: all ebin/santa_tests.beam
	$(ERL) -noshell -noinput -pa ebin -eval 'case eunit:test(santa_tests,[verbose]) of ok -> halt(0); _ -> halt(1) end.'
	sh tests/santac.sh
	sh tests/cli.sh

ebin/santa_bridge.beam: tools/santa_bridge.erl | ebin
	$(ERLC) +deterministic -Werror -o ebin $<

_build/bridge: tools/bridge.c | _build
	$(CC) $(CFLAGS) -std=c11 -Wall -Wextra -o $@ $<

bridge: all ebin/santa_bridge.beam _build/bridge

inspect: all | _build
	set -eu; tmp=$$(mktemp -d _build/inspect.XXXXXXXX); \
	trap 'rm -r "$$tmp"' EXIT; \
	./santac examples/closures.santa "$$tmp/closures.beam"; \
	./santa-run "$$tmp/closures.beam"; \
	./santa-disasm "$$tmp/closures.beam" > _build/closures.disasm
	grep -E 'make_fun|santa_(rt|env|value)' _build/closures.disasm

clean:
	rm -rf ebin _build
