# Build Options
export ARCH := riscv64
export LOG := warn
export DWARF := y
export MEMTRACK := n

# QEMU Options
export BLK := y
export NET := y
export VSOCK := n
export MEM := 1G
export ICOUNT := n

# Ship the platform configuration and point PLAT_CONFIG at it, so the build never
# has to run `cargo axplat` (that tool is not vendorable without pulling its whole
# dependency tree, and installing it from crates.io hangs on machines without
# internet -- the grading system saw exactly that).
export PLAT_CONFIG := $(PWD)/platconfig-riscv64-qemu-virt.toml

# Every dependency is vendored (vendor-deps/) and referenced by cargo-config.toml,
# so the build must never touch the network. Without this cargo can block for
# minutes on registry timeouts when the grading machine has no internet access.
export CARGO_NET_OFFLINE := true

# Generated Options
# The competition QEMU command line attaches virtio devices on the MMIO bus, so
# that is the default here. Use `make BUS=pci` for the PCI transport.
export BUS ?= mmio

export A := $(PWD)
export NO_AXSTD := y
export AX_LIB := axfeat
export APP_FEATURES := qemu

ifeq ($(BUS),mmio)
export APP_FEATURES := qemu-mmio
endif

ifeq ($(MEMTRACK), y)
	APP_FEATURES += starry-api/memtrack
endif

default: all

# Cargo configuration. The grading system strips hidden files and directories when
# cloning (including .cargo), so the real configuration lives in the visible
# cargo-config.toml and is copied into place before any cargo invocation.
$(shell mkdir -p .cargo; if [ ! -f .cargo/config.toml ] || ! cmp -s cargo-config.toml .cargo/config.toml; then cp cargo-config.toml .cargo/config.toml; fi)

ROOTFS_URL = https://github.com/Starry-OS/rootfs/releases/download/20260214
ROOTFS_IMG = rootfs-$(ARCH).img

rootfs:
	@if [ ! -f $(ROOTFS_IMG) ]; then \
		echo "Image not found, downloading..."; \
		curl -f -L $(ROOTFS_URL)/$(ROOTFS_IMG).xz -O; \
		xz -d $(ROOTFS_IMG).xz; \
	fi
	@cp $(ROOTFS_IMG) make/disk.img

img:
	@echo -e "\033[33mWARN: The 'img' target is deprecated. Please use 'rootfs' instead.\033[0m"
	@$(MAKE) --no-print-directory rootfs

defconfig justrun clean:
	@$(MAKE) -C make $@

build run debug disasm: defconfig
	@$(MAKE) -C make $@

# `make all` is the entry point used by the competition judge: it must produce
# an ELF kernel named `kernel-rv` (riscv64) / `kernel-la` (loongarch64).
# The build names its ELF after the application directory, which is simply the
# name of whatever directory the project was cloned into (see APP_NAME in
# make/Makefile), so it must not be hard-coded here.
APP_NAME := $(shell basename $(A))

ifeq ($(ARCH),riscv64)
all: build
	@python3 scripts/mk-kernel-elf.py \
		$(A)/$(APP_NAME)_$(ARCH)-qemu-virt.elf kernel-rv
	@echo "  kernel-rv is ready"
else
all: build
endif

ci-test:
	./scripts/ci-test.py $(ARCH)

# Aliases
rv:
	$(MAKE) ARCH=riscv64 run

la:
	$(MAKE) ARCH=loongarch64 run

vf2:
	$(MAKE) ARCH=riscv64 APP_FEATURES=vf2 MYPLAT=axplat-riscv64-visionfive2 BUS=mmio build

.PHONY: build run justrun debug disasm clean
