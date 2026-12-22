MKDOCS_IMAGE = squidfunk/mkdocs-material:9.1.14
BUN_IMAGE = oven/bun:1-alpine
DOCKER = docker run --rm -v $(PWD):/docs -w /docs

.PHONY: serve
serve: build/runner
	@$(DOCKER) -it -p 8000:8000 $(MKDOCS_IMAGE)

.PHONY: build
build: build/runner
	@$(DOCKER) $(MKDOCS_IMAGE) build --clean --site-dir site --verbose

.PHONY: build/runner
build/runner:
	@$(DOCKER) -e SANTA_LANG_NPM_TOKEN -w /docs/runner $(BUN_IMAGE) sh -c "bun install && bun run build"

PYTHON ?= python3
PROFILE ?= cli
.PHONY: check-spec conformance spec
check-spec: check-performance
	$(PYTHON) conformance/run.py --check
	$(PYTHON) -m unittest discover -s conformance

conformance: check-spec
	$(PYTHON) conformance/run.py --profile $(PROFILE) $(OPTIONS) -- $(SANTA)

# Use a section-free test adapter implementing the bootstrap contract in conformance/README.md.
.PHONY: compare-core
compare-core: check-spec
	$(PYTHON) conformance/run.py --profile core --core-api --library-mode source --report core-source.json -- $(SANTA)
	$(PYTHON) conformance/run.py --profile core --core-api --library-mode optimized --report core-optimized.json -- $(SANTA)

spec: check-spec
	$(PYTHON) spec/export.py

.PHONY: check-performance performance
check-performance:
	$(PYTHON) -m unittest discover -s performance

performance: check-performance
	$(PYTHON) performance/run.py $(OPTIONS) -- $(SANTA)
