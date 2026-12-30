.PHONY: all test clean cds verify-icu
all: build/donner.jar build/test-classes/.stamp
JDK := $(if $(JAVA_HOME),$(JAVA_HOME)/bin/,)
ICU_VERSION := 75.1
ICU ?= build/icu4j-$(ICU_VERSION).jar
ICU_HASH := 543e43a91d1499e331c711a756f833d6fb8cc019f9c9913c0bdf4d53009932d5
STDLIB := ../../stdlib/standard.santa
ARGUMENTS := ../../stdlib/arguments.txt
SOURCES := $(shell find src/main/java src/host/java -name '*.java')
TESTS := $(shell find src/test/java -name '*.java')

build/icu4j-$(ICU_VERSION).jar:
	mkdir -p build
	curl -fsSL https://repo.maven.apache.org/maven2/com/ibm/icu/icu4j/$(ICU_VERSION)/icu4j-$(ICU_VERSION).jar -o "$@.part"
	echo "$(ICU_HASH)  $@.part" | sha256sum -c -
	mv "$@.part" "$@"

verify-icu: $(ICU)
	echo "$(ICU_HASH)  $(ICU)" | sha256sum -c -

build/donner.jar: $(SOURCES) $(STDLIB) $(ARGUMENTS) $(ICU) Makefile | verify-icu
	$(RM) -r build/classes
	mkdir -p build/classes
	$(JDK)javac -J-XX:TieredStopAtLevel=1 --release 25 -encoding UTF-8 -cp $(ICU) -d build/classes $(SOURCES)
	cp $(STDLIB) build/classes/standard.santa
	cp $(ARGUMENTS) build/classes/arguments.txt
	$(JDK)java -XX:TieredStopAtLevel=1 -cp build/classes:$(ICU) donner.LibraryCompiler $(STDLIB) build/classes/standard.donner
	cp $(ICU) $@.tmp
	$(JDK)jar -J-XX:TieredStopAtLevel=1 --update --file $@.tmp --main-class donner.Main -C build/classes .
	mv $@.tmp $@

build/test-classes/.stamp: build/donner.jar $(TESTS)
	mkdir -p build/test-classes
	$(JDK)javac -J-XX:TieredStopAtLevel=1 --release 25 -encoding UTF-8 -cp build/donner.jar -d build/test-classes $(TESTS)
	touch $@

test: all
	@if $(MAKE) --no-print-directory verify-icu ICU=README.md >/dev/null 2>&1; then \
		echo "Accepted an invalid local ICU4J dependency" >&2; exit 1; \
	fi
	$(JDK)java -Xss16m -ea -cp build/donner.jar:build/test-classes donner.Tests
	$(JDK)java -Xss16m -ea -Ddonner.segment=200 -cp build/donner.jar:build/test-classes donner.SegmentTest
	tools/test-jar
	tools/test-launcher
	sh tools/test-library

# Optional local HotSpot archive. Rebuild it after a JDK or class path change.
cds: build/donner.jar
	$(JDK)java -XX:TieredStopAtLevel=1 -XX:+UseSerialGC -Xms16m -Xmx1200m \
	    -XX:ArchiveClassesAtExit=build/donner.jsa -jar build/donner.jar -e '1..=6 |> map(_ * 2) |> sum'
	$(JDK)java -Xshare:on -XX:SharedArchiveFile=build/donner.jsa -jar build/donner.jar -e '6 * 7'

clean:
	$(RM) -r build
