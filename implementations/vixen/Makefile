SANTA_ROOT ?= ../..
BUILD ?= build
CXX ?= c++
CXXFLAGS ?= -O2 -g0
CXXFLAGS += -std=c++20 -Wall -Wextra -Wpedantic -ffp-contract=off
LDLIBS += -lcurl
PYTHON ?= python3
JOBS ?= 2
TIMEOUT ?= 60
CHECK = $(PYTHON) $(SANTA_ROOT)/conformance/run.py --jobs $(JOBS) --timeout $(TIMEOUT)
LIB := $(SANTA_ROOT)/stdlib

.PHONY: all test clean transport regression test-cli test-transport
all: $(BUILD)/santa $(BUILD)/santa-core

$(BUILD)/generated.hpp: generate.py $(LIB)/standard.santa $(LIB)/arguments.txt
	mkdir -p $(BUILD)
	$(PYTHON) generate.py $(LIB) > $@

$(BUILD)/vixen.o: vixen.cpp vixen.hpp $(wildcard *.inc) $(BUILD)/generated.hpp
	$(CXX) $(CPPFLAGS) $(CXXFLAGS) -I$(BUILD) -c vixen.cpp -o $@

$(BUILD)/santa: cli.cpp $(BUILD)/vixen.o
	$(CXX) $(CPPFLAGS) $(CXXFLAGS) $^ -o $@ $(LDFLAGS) $(LDLIBS)

transport: $(BUILD)/santa-transport

$(BUILD)/santa-transport: cli.cpp $(BUILD)/vixen.o
	$(CXX) $(CPPFLAGS) $(CXXFLAGS) -DVIXEN_TEST_TRANSPORT $^ -o $@ $(LDFLAGS) $(LDLIBS)

$(BUILD)/santa-core: $(BUILD)/santa
	ln -sf santa $@

regression: all
	$(PYTHON) tests/regression.py $(abspath $(BUILD))/santa

test: regression
	$(CHECK) --profile core --core-api --library-mode source --report $(BUILD)/core-source.json -- $(abspath $(BUILD))/santa-core
	$(CHECK) --profile core --core-api --library-mode optimized --report $(BUILD)/core-optimized.json -- $(abspath $(BUILD))/santa-core

test-cli: regression
	$(CHECK) --profile cli --report $(BUILD)/cli.json -- $(abspath $(BUILD))/santa

test-transport: transport
	$(CHECK) --mock-aoc --match '^transport[.]' --report $(BUILD)/transport.json -- $(abspath $(BUILD))/santa-transport

clean:
	$(RM) $(BUILD)/generated.hpp $(BUILD)/vixen.o $(BUILD)/santa $(BUILD)/santa-core $(BUILD)/santa-transport
