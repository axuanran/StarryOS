#!/usr/bin/env python3
"""Turn the linked kernel ELF into an ELF that QEMU can load with `-kernel`.

ArceOS links the kernel at its direct-map address (VMAP_BASE + physical), e.g.
0xffffffc0_80200000 for riscv64 qemu-virt.  QEMU's ELF loader, however, places
PT_LOAD segments at `p_paddr` and starts the CPU at `e_entry`, both of which must
be physical addresses before the MMU is enabled.  The kernel's early boot code
is position independent and switches to its virtual addresses once paging is on,
so rewriting only the loader-visible addresses is enough.

Usage: mk-kernel-elf.py <in.elf> <out.elf>
"""

import struct
import sys

PT_LOAD = 1
EHDR_FMT = "<16sHHIQQQIHHHHHH"
PHDR_FMT = "<IIQQQQQQ"


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__.strip().splitlines()[-1], file=sys.stderr)
        return 2
    src, dst = sys.argv[1], sys.argv[2]
    blob = bytearray(open(src, "rb").read())

    (ident, e_type, e_machine, _ver, e_entry, e_phoff, _shoff, _flags,
     _ehsize, e_phentsize, e_phnum, *_rest) = struct.unpack_from(EHDR_FMT, blob, 0)
    if ident[:4] != b"\x7fELF" or ident[4] != 2:
        print(f"{src}: not an ELF64 file", file=sys.stderr)
        return 1

    loads = []
    for i in range(e_phnum):
        off = e_phoff + i * e_phentsize
        ph = list(struct.unpack_from(PHDR_FMT, blob, off))
        if ph[0] == PT_LOAD:
            loads.append((off, ph))
    if not loads:
        print(f"{src}: no PT_LOAD segments", file=sys.stderr)
        return 1

    # Direct-map offset: high bits of the first loadable segment's virtual address.
    offset = loads[0][1][3] & ~0xFFFF_FFFF  # first segment p_vaddr
    if offset == 0:
        # Already linked at physical addresses; nothing to do.
        open(dst, "wb").write(blob)
        return 0

    for off, ph in loads:
        paddr = ph[4] - offset if ph[4] >= offset else ph[4]
        ph[4] = paddr
        struct.pack_into(PHDR_FMT, blob, off, *ph)

    struct.pack_into(EHDR_FMT, blob, 0,
                     ident, e_type, e_machine, _ver, e_entry - offset, e_phoff,
                     _shoff, _flags, _ehsize, e_phentsize, e_phnum, *_rest)
    open(dst, "wb").write(blob)

    print(f"  kernel ELF: entry {e_entry:#x} -> {e_entry - offset:#x} "
          f"(direct-map offset {offset:#x})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
