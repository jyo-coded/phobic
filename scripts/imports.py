"""Lists the system files a program needs that not every Windows has, so a package doesn't rely on this computer.

  python scripts/imports.py a.exe b.exe     exits with 1 if there are any
"""
import re
import struct
import sys
from pathlib import Path

# the C++ runtime of Visual Studio and the like: on a fresh Windows they are missing
MISSING = re.compile(r"^(vcruntime|msvcp|vcomp|concrt|ucrtbased|libgcc|libstdc|libwinpthread)", re.I)


def imports(path: Path) -> list[str]:
    d = path.read_bytes()
    pe = struct.unpack_from("<I", d, 0x3C)[0]
    assert d[pe:pe + 4] == b"PE\0\0", f"{path} is not a program"
    count, optional = struct.unpack_from("<H", d, pe + 6)[0], struct.unpack_from("<H", d, pe + 20)[0]
    head = pe + 24
    assert struct.unpack_from("<H", d, head)[0] == 0x20B, "64 bit only"
    sections = [struct.unpack_from("<IIII", d, head + optional + 40 * i + 8) for i in range(count)]

    def at(rva: int) -> int:
        return next(raw + rva - start for size, start, length, raw in sections if start <= rva < start + max(size, length))

    def text(rva: int) -> str:
        o = at(rva)
        return d[o:d.index(b"\0", o)].decode()

    names = []
    # the usual imports and those that are only loaded when they are needed
    for entry, size, name in ((1, 20, 12), (13, 32, 4)):
        rva = struct.unpack_from("<I", d, head + 112 + 8 * entry)[0]
        o = at(rva) if rva else 0
        while o and struct.unpack_from("<I", d, o + name)[0]:
            names.append(text(struct.unpack_from("<I", d, o + name)[0]))
            o += size
    return names


bad = False
for f in sys.argv[1:]:
    needs = imports(Path(f))
    missing = [n for n in needs if MISSING.match(n)]
    bad |= bool(missing)
    print(f"{Path(f).name}: {len(needs)} system files, {'needs ' + ', '.join(missing) if missing else 'all part of Windows'}")
sys.exit(bad)
