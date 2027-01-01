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
IMPL ?= dancer
PORT ?= 3000
.PHONY: help cli-path build test smoke examples benchmark external website web-wasm serve check-website
help:
	@echo 'Santa 2.0 · make build && ./santa --list'
	@echo 'Desktop   build test smoke examples cli-path conformance compare-core benchmark scaling'
	@echo '          IMPL=dancer (default), standard, all or one of'
	@$(PYTHON) -c 'import json; print("          " + " ".join(json.load(open("implementations/engines.json"))))'
	@echo 'Language  check-spec spec check-build check-performance'
	@echo 'Tools     tinsel check-tinsel check-tools'
	@echo 'Reference check-interpreter verify-interpreter check-lean verify-lean'
	@echo '          bootstrap-compiler check-compiler verify-compiler'
	@echo 'Dialect   check-sleigh verify-sleigh check-sleigh-engines bootstrap-sleigh'
	@echo '          check-sleigh-bootstrap check-sleigh-self'
	@echo 'Website   web-wasm website serve check-website'
	@echo 'Device    firmware emulate IMPL=vixen'
	@echo 'Project   check (local) verify (full, Linux) clean (generated output)'

.PHONY: check verify clean
check: check-build test check-tools

verify:
	$(MAKE) build IMPL=all
	$(MAKE) check check-sleigh-engines scaling IMPL=all
	$(MAKE) verify-interpreter verify-sleigh verify-lean verify-compiler
	$(MAKE) check-website
	$(MAKE) -C implementations/dasher artifacts
	$(PYTHON) conformance/run.py --profile core --dump > build/web-core.jsonl
	node implementations/dancer/tests/web.mjs website/dist/dancer.wasm build/web-core.jsonl
	node website/test_dasher.mjs website/dist build/web-core.jsonl
	node tooling/tinsel/tests/parity.mjs examples dancer
	$(PYTHON) website/src/progression/check.py
	unshare -Urn sh -ec 'ip link set lo up; exec setpriv --bounding-set=-all --no-new-privs "$$@"' _ \
		$(MAKE) verify-offline IMPL=all CARGO_NET_OFFLINE=true
	$(PYTHON) benchmarks/site_results.py --checks build --include-previews --output build/verified
	$(MAKE) firmware IMPL=vixen
	$(MAKE) emulate IMPL=vixen OPTIONS="--match . --timeout 450 --retry-timeout --report build-qemu/core.json"
	$(MAKE) emulate IMPL=vixen OPTIONS="--suite runner --timeout 90 --retry-timeout --report build-qemu/runner.json"

# Called from a network namespace with loopback only.
.PHONY: verify-offline verify-compiler-transport
verify-offline: verify-compiler-transport
	$(PYTHON) tooling/engines.py conformance $(IMPL)
	$(PYTHON) tooling/engines.py compare-core $(IMPL)

verify-compiler-transport:
	SANTA_WASM_LIBRARY="$(CURDIR)/build/wasm/library.json" $(PYTHON) conformance/run.py \
		--profile cli --group cli --mock-aoc --match '^transport[.]' --report build/wasm/transport.json \
		-- "$(CURDIR)/reference/compiler/transport-test"

clean:
	$(RM) -r build website/dist language/dist
	$(RM) website/public/dancer.wasm website/public/tinsel.wasm
	$(RM) -r tooling/tinsel/target implementations/dancer/target implementations/rudolph/target
	$(RM) -r implementations/cupid/_build
	$(RM) implementations/cupid/santa implementations/cupid/santa-core implementations/cupid/santa-mock
	$(RM) $(foreach impl,cupid donner prancer blitzen comet,implementations/$(impl)/tinsel) implementations/vixen/build/tinsel
	@set -e; for project in donner prancer comet vixen dasher blitzen; do \
		$(MAKE) -C implementations/$$project clean; \
	done

.PHONY: firmware emulate
firmware emulate:
ifneq ($(filter vixen all,$(IMPL)),)
	$(MAKE) -C implementations/vixen/firmware $@
else
	$(error $@ requires IMPL=vixen)
endif

cli-path:
	@$(PYTHON) tooling/engines.py cli-path $(IMPL)

build: tinsel

build smoke benchmark examples:
	$(PYTHON) tooling/engines.py $@ $(IMPL) $(OPTIONS)

.PHONY: scaling
scaling:
	$(PYTHON) tooling/engines.py build $(IMPL)
	$(PYTHON) tooling/scaling.py $(IMPL) --report-dir build/scaling $(OPTIONS)

test: check-spec
	$(PYTHON) tooling/engines.py test $(IMPL)

ifeq ($(origin SANTA),command line)
conformance: external
else
conformance: check-spec
	$(PYTHON) tooling/engines.py conformance $(IMPL)
endif

.PHONY: tinsel check-tinsel check-tools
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

# Reference projects use a built host. They never participate in the engine matrix.
REFERENCE_HOST ?= $(if $(SANTA),$(SANTA),$(CURDIR)/implementations/dancer/target/release/santa)
REFERENCE_OUT ?= build/reference
.PHONY: check-interpreter verify-interpreter check-lean verify-lean
check-interpreter:
	SANTA="$(REFERENCE_HOST)" reference/interpreter/test

verify-interpreter: check-interpreter
	mkdir -p "$(REFERENCE_OUT)"
	@set -e; for mode in core source runner; do \
		$(PYTHON) reference/interpreter/verify.py $$mode --host "$(REFERENCE_HOST)" \
			--report "$(REFERENCE_OUT)/$$mode.json" $(OPTIONS); \
	done

check-lean:
	$(PYTHON) reference/lean/check.py --cli "$(REFERENCE_HOST)"

verify-lean: check-lean
	mkdir -p "$(REFERENCE_OUT)"
	ulimit -s 65536 && $(PYTHON) reference/lean/corpus.py --native --host "$(REFERENCE_HOST)" \
		--report "$(REFERENCE_OUT)/lean.json" $(OPTIONS)

# Self-hosted compiler. The website's Wasm builds use their own target below.
WASM_JOBS ?= 2
.PHONY: bootstrap-compiler check-compiler verify-compiler
bootstrap-compiler:
	ulimit -s 65536 && SANTA="$(REFERENCE_HOST)" node --stack-size=32768 reference/compiler/bootstrap.cjs

check-compiler: bootstrap-compiler
	ulimit -s 65536 && node --stack-size=32768 reference/compiler/test.cjs

verify-compiler: check-compiler
	ulimit -s 65536 && node --stack-size=32768 reference/compiler/source-bootstrap.cjs
	@set -e; ulimit -s 65536; for mode in source optimized; do \
		$(PYTHON) reference/compiler/verify.py core --library $$mode --jobs $(WASM_JOBS) \
			--report build/wasm/core-$$mode.json; \
	done
	ulimit -s 65536 && $(PYTHON) reference/compiler/verify.py runner --jobs $(WASM_JOBS) --report build/wasm/runner.json
	SANTA_WASM_LIBRARY="$(CURDIR)/build/wasm/library.json" $(PYTHON) conformance/run.py \
		--profile cli --group cli --jobs $(WASM_JOBS) --report build/wasm/cli.json -- "$(CURDIR)/reference/compiler/santa"

web-wasm: tinsel-wasm
	$(MAKE) -C implementations/dasher build/dasher.wasm
	bash implementations/dancer/tools/web.sh website/public/dancer.wasm

.PHONY: tinsel-wasm
tinsel-wasm:
	cargo rustc -p tinsel-wasm --manifest-path tooling/tinsel/Cargo.toml --locked --release --lib --target wasm32-unknown-unknown -- \
		-C link-arg=--max-memory=268435456 -C link-arg=-zstack-size=8388608 -C strip=symbols
	cp "$${CARGO_TARGET_DIR:-tooling/tinsel/target}/wasm32-unknown-unknown/release/tinsel_wasm.wasm" website/public/tinsel.wasm

website: web-wasm
	$(PYTHON) website/build.py

serve: website
	$(PYTHON) -m http.server $(PORT) --directory website/dist

check-website: website
	$(PYTHON) website/test_studies.py
	$(PYTHON) website/test_site.py
	$(PYTHON) website/test_playground_files.py

TINSEL ?= $(or $(CARGO_TARGET_DIR),$(CURDIR)/tooling/tinsel/target)/release/tinsel
.PHONY: bootstrap-sleigh check-sleigh-bootstrap check-sleigh-self check-sleigh verify-sleigh check-sleigh-engines
bootstrap-sleigh check-sleigh-bootstrap:
	$(PYTHON) dialects/sleigh/bootstrap.py --host "$(REFERENCE_HOST)" --tinsel "$(TINSEL)" $(if $(filter bootstrap-sleigh,$@),--write)

check-sleigh-self:
	$(PYTHON) dialects/sleigh/bootstrap.py --host "$(REFERENCE_HOST)" --tinsel "$(TINSEL)" --interpret

check-sleigh-engines:
	$(PYTHON) dialects/sleigh/conformance/engines.py $(IMPL) $(OPTIONS)

check-sleigh:
	SANTA="$(REFERENCE_HOST)" $(PYTHON) dialects/sleigh/conformance/test_sleigh.py
	@set -e; for program in dialects/sleigh/examples/*.sleigh dialects/sleigh/examples/macros/*.sleigh; do \
		SANTA="$(REFERENCE_HOST)" reference/interpreter/run --sleigh --stdlib -t -s "$$program"; \
	done

verify-sleigh: check-sleigh-self check-sleigh
	$(PYTHON) dialects/sleigh/conformance/roundtrip.py --host "$(REFERENCE_HOST)"
	mkdir -p "$(REFERENCE_OUT)"
	@set -e; for mode in core source runner; do \
		$(PYTHON) reference/interpreter/verify.py $$mode --sleigh --host "$(REFERENCE_HOST)" \
			--report "$(REFERENCE_OUT)/sleigh-$$mode.json" --timeout 900 $(OPTIONS); \
	done
