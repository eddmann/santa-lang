PYTHON ?= python3
PROFILE ?= cli
.PHONY: check-spec conformance spec
.PHONY: check-build
check-build:
	$(PYTHON) -m unittest discover -s tooling

check-spec: check-performance
	$(PYTHON) conformance/run.py --check
	$(PYTHON) -m unittest discover -s conformance

external: check-spec
	$(PYTHON) conformance/run.py --profile $(PROFILE) $(OPTIONS) -- $(SANTA)

# Use a section-free test adapter implementing the bootstrap contract in conformance/README.md.
.PHONY: compare-core
ifeq ($(origin SANTA),command line)
compare-core: check-spec
	$(PYTHON) conformance/run.py --profile core --core-api --library-mode source --report core-source.json -- $(SANTA)
	$(PYTHON) conformance/run.py --profile core --core-api --library-mode optimized --report core-optimized.json -- $(SANTA)

else
compare-core: check-spec
	$(PYTHON) tooling/engines.py compare-core $(IMPL)
endif

spec: check-spec
	$(PYTHON) language/export.py

.PHONY: check-performance performance
check-performance:
	$(PYTHON) -m unittest discover -s benchmarks

performance: check-performance
	$(PYTHON) benchmarks/run.py $(OPTIONS) -- $(SANTA)

.DEFAULT_GOAL := help
IMPL ?= all
PORT ?= 3000
.PHONY: help cli-path build test smoke examples benchmark external website wasm serve check-website
help:
	@echo 'make cli-path|build|test|smoke|examples|conformance|compare-core|benchmark IMPL=cupid|dancer|rudolph|donner|olive|all'
	@echo 'make check-spec | spec | website | serve | check-website | tinsel | check-tinsel | check-tools'
	@echo 'make prancer OPTIONS="examples/fundamentals/double.santa" [SANTA=/path/to/santa]'
	@echo 'make check-prancer | verify-prancer | check-lean | verify-lean [SANTA=/path/to/santa]'

cli-path:
	@$(PYTHON) tooling/engines.py cli-path $(IMPL)

build: tinsel

build smoke benchmark examples:
	$(PYTHON) tooling/engines.py $@ $(IMPL) $(OPTIONS)

test: check-spec
	$(PYTHON) tooling/engines.py test $(IMPL)

ifeq ($(origin SANTA),command line)
conformance: external
else
conformance: check-spec
	$(PYTHON) tooling/engines.py conformance $(IMPL)
endif

.PHONY: tinsel check-tinsel check-tools checker check-checker
tinsel:
	cargo build --release --locked --manifest-path tooling/tinsel/Cargo.toml -p tinsel
	$(PYTHON) tooling/engines.py tinsel $(IMPL)

check-tinsel: tinsel
	cargo test --release --workspace --locked --manifest-path tooling/tinsel/Cargo.toml
	$(PYTHON) tooling/tinsel/tests/corpus.py $(CORPUS_OPTIONS)
	"$${CARGO_TARGET_DIR:-tooling/tinsel/target}/release/tinsel" check stdlib/standard.santa examples/
	$(PYTHON) tooling/tinsel/tests/check_corpus.py

check-tools: check-tinsel build
	$(PYTHON) tooling/tinsel/tests/engines.py $(IMPL)

# Compatibility with scripts written before the two tools were packaged together.
checker: tinsel
check-checker: check-tools

# Reference projects use a built host. They never participate in the engine matrix.
REFERENCE_HOST ?= $(if $(SANTA),$(SANTA),$(CURDIR)/implementations/dancer/target/release/santa)
REFERENCE_OUT ?= build/reference
.PHONY: check-reference verify-reference check-lean verify-lean
check-reference:
	SANTA="$(REFERENCE_HOST)" implementations/prancer/test

verify-reference: check-reference
	mkdir -p "$(REFERENCE_OUT)"
	@set -e; for mode in core source runner; do \
		$(PYTHON) implementations/prancer/verify.py $$mode --host "$(REFERENCE_HOST)" \
			--report "$(REFERENCE_OUT)/$$mode.json" $(OPTIONS); \
	done

check-lean:
	$(PYTHON) reference/lean/check.py --cli "$(REFERENCE_HOST)"

verify-lean: check-lean
	mkdir -p "$(REFERENCE_OUT)"
	ulimit -s 65536 && $(PYTHON) reference/lean/corpus.py --native --host "$(REFERENCE_HOST)" \
		--report "$(REFERENCE_OUT)/lean.json" $(OPTIONS)

wasm: tinsel-wasm
	bash implementations/dancer/tools/web.sh website/public/dancer.wasm

.PHONY: tinsel-wasm
tinsel-wasm:
	cargo rustc -p tinsel-wasm --manifest-path tooling/tinsel/Cargo.toml --locked --release --lib --target wasm32-unknown-unknown -- \
		-C link-arg=--max-memory=268435456 -C link-arg=-zstack-size=8388608 -C strip=symbols
	cp "$${CARGO_TARGET_DIR:-tooling/tinsel/target}/wasm32-unknown-unknown/release/tinsel_wasm.wasm" website/public/tinsel.wasm

website: wasm
	$(PYTHON) website/build.py

serve: website
	$(PYTHON) -m http.server $(PORT) --directory website/dist

check-website: website
	$(PYTHON) website/test_studies.py
	$(PYTHON) website/test_site.py
	$(PYTHON) website/test_playground_files.py

# Prancer is hosted by another Santa engine. It has no native toolchain.
.PHONY: prancer check-prancer verify-prancer
prancer:
	SANTA="$(REFERENCE_HOST)" implementations/prancer/run $(OPTIONS)
check-prancer: check-reference
verify-prancer: verify-reference
