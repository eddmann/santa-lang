.DELETE_ON_ERROR:
PYTHON ?= python3
NODE ?= node
ROOT := $(abspath ../..)
OUT := $(abspath build)
JOBS ?= 2
HARNESS = $(PYTHON) $(ROOT)/conformance/run.py --jobs $(JOBS)
LIMITS = 4096 nested user frames, host Wasm stack and heap limits, curl 20s per request
REPORT = --implementation-revision "$(shell git rev-parse HEAD 2>/dev/null || cat ../../REVISION 2>/dev/null || echo local)" --limits "$(LIMITS)"

# emit.wat must be last. Its last function is replaced in each artifact.
SHARED := ../../shared/wasm
SOURCES := frontend runtime runner emit
WAT := $(addprefix src/,$(addsuffix .wat,$(SOURCES)))
.PHONY: all build test core source optimized cli transport clean
all: build

build: build/dasher.wasm launcher $(ROOT)/stdlib/standard.santa $(ROOT)/stdlib/arguments.txt
	cp $(ROOT)/stdlib/standard.santa $(ROOT)/stdlib/arguments.txt build/
	for name in santa santa-core santa-transport; do install -m 755 launcher build/$$name; done

build/dasher.wasm: $(WAT) $(wildcard $(SHARED)/*.wat) $(SHARED)/assemble.py $(SHARED)/tables.py $(SHARED)/ucd.json
	mkdir -p build
	$(PYTHON) -B $(SHARED)/assemble.py $@ $(WAT)

test: build
	$(PYTHON) tests/desktop.py
	$(NODE) tests/portable.cjs
	$(NODE) tests/runtime.cjs

core: source optimized
source optimized: build
	$(HARNESS) $(REPORT) --profile core --core-api --library-mode $@ --report $(OUT)/core-$@.json -- $(OUT)/santa-core

cli: build
	$(HARNESS) $(REPORT) --profile cli --report $(OUT)/cli.json -- $(OUT)/santa

transport: build
	unshare -Urn bash -ec 'ip link set lo up; exec setpriv --bounding-set=-all --no-new-privs "$$@"' _ $(HARNESS) $(REPORT) --mock-aoc --match '^transport[.]' --report $(OUT)/transport.json -- $(OUT)/santa-transport

clean:
	$(PYTHON) -c 'import shutil; shutil.rmtree("build",ignore_errors=True)'

.PHONY: warm warm-source warm-optimized warm-cli
warm: warm-source warm-optimized warm-cli
warm-source warm-optimized warm-cli: build
	tests/suite $(@:warm-%=%) $(if $(filter warm-cli,$@),,--core-api) $(REPORT) --report $(OUT)/$@.json

.PHONY: artifacts
artifacts: build
	$(NODE) --stack-size=6144 --liftoff-only tests/artifacts.cjs
