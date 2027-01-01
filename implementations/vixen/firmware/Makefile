# Run in an activated ESP-IDF 5.4.2 shell. Keep independent generated
# configurations because the module and emulator use different PSRAM buses.
JOBS ?= 2
PYTHON ?= python3
.PHONY: firmware emulate qemu-image

firmware: build-board/CMakeCache.txt
	cmake --build build-board --parallel $(JOBS)
	grep -qx 'CONFIG_SPIRAM_MODE_OCT=y' build-board/sdkconfig
	# esptool 4 can exit successfully even with an invalid validation hash.
	esptool.py --chip esp32s3 image_info build-board/vixen.bin > build-board/image-info.txt
	cat build-board/image-info.txt
	grep -q '^Checksum: .* (valid)$$' build-board/image-info.txt
	grep -q '^Validation Hash: .* (valid)$$' build-board/image-info.txt

qemu-image: build-qemu/CMakeCache.txt
	cmake --build build-qemu --parallel $(JOBS)
	grep -qx 'CONFIG_SPIRAM_MODE_QUAD=y' build-qemu/sdkconfig
	cd build-qemu && esptool.py --chip esp32s3 merge_bin -o flash.bin --fill-flash-size 4MB @flash_args

emulate: qemu-image
	$(PYTHON) probe.py --image build-qemu/flash.bin $(OPTIONS)

build-board/CMakeCache.txt: sdkconfig.defaults
	idf.py -B build-board -D SDKCONFIG="$(CURDIR)/build-board/sdkconfig" -D SDKCONFIG_DEFAULTS=sdkconfig.defaults reconfigure

build-qemu/CMakeCache.txt: sdkconfig.defaults sdkconfig.qemu
	idf.py -B build-qemu -D SDKCONFIG="$(CURDIR)/build-qemu/sdkconfig" \
	    -D 'SDKCONFIG_DEFAULTS=sdkconfig.defaults;sdkconfig.qemu' reconfigure
