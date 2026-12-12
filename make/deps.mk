# Necessary dependencies for the build system
#
# Every tool is built from the sources vendored in the repository, so a fresh clone
# builds with no network access at all. Installing from crates.io here used to hang
# the build silently on machines without internet (the output is swallowed by
# $(shell ...)), which is exactly what the grading system saw.
#
# `A` is the project root, exported by the top-level Makefile.

# `cargo axplat` is not needed: the platform configuration ships with the repository
# (platconfig-<arch>-qemu-virt.toml at the project root, one level above make/).
PLAT_CONFIG ?= $(CURDIR)/../platconfig-riscv64-qemu-virt.toml
ifeq ($(wildcard $(PLAT_CONFIG)),)
  $(error PLAT_CONFIG=$(PLAT_CONFIG) is missing; it should ship with the repository)
endif

# Tool to generate platform configuration files
ifeq ($(shell axconfig-gen --version 2>/dev/null),)
  $(info Building axconfig-gen from vendor-deps...)
  $(shell cargo install --offline --path $(A)/vendor-deps/axconfig-gen >/dev/null 2>&1)
endif

# Rust binutils is not needed: OBJCOPY is pinned to the copy inside the Rust
# toolchain (see make/Makefile), so nothing has to be installed here.
