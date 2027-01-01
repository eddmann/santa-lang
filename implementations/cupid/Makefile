.PHONY: all clean check
all:
	dune build main.exe core.exe mock.exe
	# Concurrent checks may still be starting the previous executable.
	@set -e; for pair in main:santa core:santa-core mock:santa-mock; do \
		name=$${pair#*:}; tmp=$$(mktemp "_build/$$name.XXXXXX"); \
		install -m 755 "_build/default/$${pair%:*}.exe" "$$tmp"; \
		mv -f "$$tmp" "$$name"; \
	done
clean:
	dune clean
	rm -f santa santa-core santa-mock
check: all
	dune runtest
