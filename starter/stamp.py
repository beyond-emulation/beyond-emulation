import argparse
import ctypes
import struct
from ctypes import wintypes
from pathlib import Path

ICON, GROUP, VERSION = 3, 14, 16
ENGLISH = 0x0409
kernel = ctypes.WinDLL("kernel32", use_last_error=True)
kernel.BeginUpdateResourceW.argtypes = (wintypes.LPCWSTR, wintypes.BOOL)
kernel.BeginUpdateResourceW.restype = wintypes.HANDLE
kernel.UpdateResourceW.argtypes = (wintypes.HANDLE, ctypes.c_void_p, ctypes.c_void_p, wintypes.WORD, ctypes.c_char_p, wintypes.DWORD)
kernel.EndUpdateResourceW.argtypes = (wintypes.HANDLE, wintypes.BOOL)


def even(data):
    return data + bytes(-len(data) % 4)


def block(key, value=b"", children=(), text=False):
    head = key.encode("utf-16-le") + bytes(2)
    body = even(bytes(6) + head) + value
    for child in children:
        body = even(body) + child
    size = len(value) // 2 if text else len(value)
    return struct.pack("<HHH", len(body), size, int(text)) + body[6:]


def version_block(words, version):
    numbers = [int(part) for part in version.split(".")] + [0] * 4
    high, low = numbers[0] << 16 | numbers[1], numbers[2] << 16 | numbers[3]
    fixed = struct.pack("<13I", 0xFEEF04BD, 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1, 0, 0, 0)
    strings = [block(name, (value + "\0").encode("utf-16-le"), text=True) for name, value in words.items()]
    table = block("StringFileInfo", children=[block("040904b0", children=strings, text=True)], text=True)
    language = block("VarFileInfo", children=[block("Translation", struct.pack("<HH", ENGLISH, 1200))], text=True)
    return block("VS_VERSION_INFO", fixed, [table, language])


def stamp(program, icon, title, version):
    ico = icon.read_bytes()
    count = struct.unpack_from("<H", ico, 4)[0]
    entries = [struct.unpack_from("<4B2H2I", ico, 6 + 16 * n) for n in range(count)]
    group = struct.pack("<3H", 0, 1, count) + b"".join(struct.pack("<4B2HIH", *entry[:7], n + 1) for n, entry in enumerate(entries))
    words = {
        "CompanyName": "Beyond Emulation",
        "FileDescription": title,
        "FileVersion": version,
        "InternalName": program.stem,
        "LegalCopyright": "Copyright (C) 2026 Beyond Emulation. Free software under the GNU GPL, version 3. No warranty.",
        "OriginalFilename": program.name,
        "ProductName": title,
        "ProductVersion": version,
    }
    parts = [(ICON, n + 1, ico[entry[7]:entry[7] + entry[6]]) for n, entry in enumerate(entries)]
    parts += [(GROUP, 1, group), (VERSION, 1, version_block(words, version))]
    handle = kernel.BeginUpdateResourceW(str(program), False)
    done = bool(handle) and all(kernel.UpdateResourceW(handle, kind, number, ENGLISH, data, len(data)) for kind, number, data in parts)
    if not done or not kernel.EndUpdateResourceW(handle, False):
        raise OSError(f"{program}: {ctypes.WinError(ctypes.get_last_error())}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Gives a finished Windows program its icon and its details.")
    parser.add_argument("program", type=Path)
    parser.add_argument("--icon", type=Path, default=Path(__file__).resolve().parent / "icon/flames.ico")
    parser.add_argument("--title", default="Flames of Freedom")
    parser.add_argument("--version", default="0.1.0")
    options = parser.parse_args()
    stamp(options.program.resolve(), options.icon, options.title, options.version)
