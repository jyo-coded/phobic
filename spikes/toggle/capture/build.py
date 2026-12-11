"""Builds capture.exe against the pinned llama.cpp release DLLs with MSVC.

The release zip ships DLLs but no headers or import libraries, so:
- headers come from the source archive of the same tag;
- import libraries are generated from each DLL's export table (dumpbin /exports, then lib /def).

Usage: python build.py ENGINE_DIR SOURCE_DIR OUT_DIR
"""
import re
import subprocess
import sys
from pathlib import Path

VSWHERE = Path(r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe")
DLLS = ["llama", "ggml", "ggml-base"]


def msvc(cmd: str, cwd: Path) -> str:
    """Runs a command inside the x64 MSVC developer environment."""
    install = subprocess.run([str(VSWHERE), "-latest", "-products", "*", "-property", "installationPath"],
                             capture_output=True, text=True, check=True).stdout.strip()
    vcvars = Path(install) / "VC" / "Auxiliary" / "Build" / "vcvars64.bat"
    result = subprocess.run(f'call "{vcvars}" >nul && {cmd}', shell=True, cwd=cwd, capture_output=True, text=True)
    if result.returncode != 0:
        sys.exit(f"failed: {cmd}\n{result.stdout}\n{result.stderr}")
    return result.stdout


def exports(dll: Path, out: Path) -> list[str]:
    """Exported symbol names, read from the DLL's export table."""
    listing = msvc(f'dumpbin /nologo /exports "{dll}"', out)
    names = re.findall(r"^\s+\d+\s+[0-9A-F]+\s+[0-9A-F]{8}\s+(\S+)", listing, re.MULTILINE)
    assert names, f"no exports found in {dll}"
    return names


def main() -> None:
    engine, source, out = (Path(p).resolve() for p in sys.argv[1:4])
    out.mkdir(parents=True, exist_ok=True)
    for name in DLLS:
        symbols = exports(engine / f"{name}.dll", out)
        (out / f"{name}.def").write_text(f"LIBRARY {name}.dll\nEXPORTS\n" + "\n".join(symbols) + "\n")
        msvc(f'lib /nologo /def:{name}.def /machine:x64 /out:{name}.lib', out)
        print(f"{name}.lib: {len(symbols)} exports")

    includes = f'/I "{source / "include"}" /I "{source / "ggml" / "include"}"'
    cpp = Path(__file__).with_name("capture.cpp")
    msvc(f'cl /nologo /std:c++17 /O2 /EHsc /W3 {includes} "{cpp}" /Fe:capture.exe '
         + " ".join(f"{n}.lib" for n in DLLS), out)
    print(f"built {out / 'capture.exe'}")


if __name__ == "__main__":
    main()
