SANTA_ROOT ?= ../..
export SANTA_ROOT
SBCL ?= sbcl
.PHONY: all clean test adapters
all: build/comet
adapters: all santa-transport

build/comet: $(wildcard *.lisp) unicode.dat $(SANTA_ROOT)/stdlib/standard.santa $(SANTA_ROOT)/stdlib/arguments.txt
	mkdir -p build
	$(SBCL) --control-stack-size 192 --dynamic-space-size 1024 --script build.lisp
	mv -f $@.tmp $@

clean:
	rm -f build/comet santa-transport

test: all
	python3 test.py

santa-transport: $(wildcard *.lisp) unicode.dat $(SANTA_ROOT)/stdlib/standard.santa $(SANTA_ROOT)/stdlib/arguments.txt
	mkdir -p build
	$(SBCL) --control-stack-size 192 --dynamic-space-size 1024 --script build.lisp transport-test
	mv -f $@.tmp $@
