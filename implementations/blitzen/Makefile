# Build Racket bytecode and the #lang reader without changing the user's
# installation or linking any Racket packages.
export LC_ALL := C.UTF-8
export PLTCOLLECTS := $(CURDIR)/collects:$(PLTCOLLECTS)
ENTRY := main.rkt core.rkt tests/transport.rkt collects/santa/main.rkt collects/santa/lang/reader.rkt

.PHONY: all build test smoke conformance compare-core transport clean

all: build

build:
	raco make $(ENTRY)

smoke: build
	./santa -e '1..=6 |> map(_ * 2) |> sum'
	racket tests/language.rkt

test: build
	raco test tests/unit.rkt
	./tests/launchers

conformance: build
	./tests/suite cli

compare-core: build
	./tests/suite core --core-api --library-mode source
	./tests/suite core --core-api --library-mode optimized

transport: build
	python3 -B ../../conformance/run.py --mock-aoc --match '^transport[.]' -- "$(CURDIR)/santa-transport"

clean:
	rm -rf compiled tests/compiled collects/santa/compiled collects/santa/private/compiled collects/santa/lang/compiled
