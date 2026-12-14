"""Verify installed thumbnail handlers through the Windows Shell image factory."""

import argparse
import ctypes as c
from ctypes import wintypes as w
from pathlib import Path
import time
import uuid

from PIL import Image


class Bitmap(c.Structure):
    _fields_ = [
        ("type", w.LONG), ("width", w.LONG), ("height", w.LONG),
        ("width_bytes", w.LONG), ("planes", w.WORD), ("bits_per_pixel", w.WORD),
        ("bits", c.c_void_p),
    ]


class BitmapInfo(c.Structure):
    _fields_ = [
        ("size", w.DWORD), ("width", w.LONG), ("height", w.LONG),
        ("planes", w.WORD), ("bits_per_pixel", w.WORD), ("compression", w.DWORD),
        ("size_image", w.DWORD), ("x_pixels_per_meter", w.LONG),
        ("y_pixels_per_meter", w.LONG), ("colors_used", w.DWORD),
        ("colors_important", w.DWORD), ("colors", w.DWORD * 3),
    ]


def function(library, name, result, *args):
    proc = getattr(c.WinDLL(library, use_last_error=True), name)
    proc.restype, proc.argtypes = result, args
    return proc


def check_hresult(result):
    if result < 0:
        raise OSError(f"Windows Shell HRESULT 0x{result & 0xffffffff:08X}")


def bitmap_pixels(handle):
    get_object = function("gdi32", "GetObjectW", c.c_int, w.HANDLE, c.c_int, c.c_void_p)
    get_dibits = function("gdi32", "GetDIBits", c.c_int,
                          w.HDC, w.HBITMAP, w.UINT, w.UINT, c.c_void_p, c.c_void_p, w.UINT)
    create_dc = function("gdi32", "CreateCompatibleDC", w.HDC, w.HDC)
    delete_dc = function("gdi32", "DeleteDC", w.BOOL, w.HDC)
    bitmap = Bitmap()
    if not get_object(handle, c.sizeof(bitmap), c.byref(bitmap)):
        raise c.WinError(c.get_last_error())
    width, height = bitmap.width, bitmap.height
    info = BitmapInfo(c.sizeof(BitmapInfo) - 12, width, -height, 1, 32)
    pixels = c.create_string_buffer(width * height * 4)
    dc = create_dc(None)
    if not dc:
        raise c.WinError(c.get_last_error())
    try:
        if get_dibits(dc, handle, 0, height, pixels, c.byref(info), 0) != height:
            raise c.WinError(c.get_last_error())
    finally:
        delete_dc(dc)
    return Image.frombytes("RGBA", (width, height), pixels.raw, "raw", "BGRA")


def shell_thumbnail(path):
    create_item = function("shell32", "SHCreateItemFromParsingName", w.LONG,
                           w.LPCWSTR, c.c_void_p, c.c_void_p, c.POINTER(c.c_void_p))
    interface = uuid.UUID("BCC18B79-BA16-442F-80C4-8A59C30C463B").bytes_le
    factory = c.c_void_p()
    check_hresult(create_item(str(path.resolve()), None, interface, c.byref(factory)))
    methods = c.cast(factory, c.POINTER(c.POINTER(c.c_void_p)))[0]
    release = c.WINFUNCTYPE(w.ULONG, c.c_void_p)(methods[2])
    get_image = c.WINFUNCTYPE(w.LONG, c.c_void_p, w.SIZE, c.c_int,
                             c.POINTER(w.HBITMAP))(methods[3])
    bitmap = w.HBITMAP()
    try:
        # THUMBNAILONLY makes Windows fail if only an icon is available.
        check_hresult(get_image(factory, w.SIZE(256, 256), 0x08, c.byref(bitmap)))
        return bitmap_pixels(bitmap)
    finally:
        if bitmap:
            function("gdi32", "DeleteObject", w.BOOL, w.HANDLE)(bitmap)
        release(factory)


def verify(models, output):
    initialize = function("ole32", "CoInitializeEx", w.LONG, c.c_void_p, w.DWORD)
    uninitialize = function("ole32", "CoUninitialize", None)
    check_hresult(initialize(None, 2))
    try:
        output.mkdir(parents=True, exist_ok=True)
        rendered = set()
        for model in models:
            started = time.perf_counter()
            image = shell_thumbnail(model)
            elapsed = (time.perf_counter() - started) * 1000
            assert image.getcolors(maxcolors=12) is None, f"{model.name}: empty or flat bitmap"
            image.save(output / f"{model.name}.png")
            rendered.add(image.tobytes())
            print(f"{model.name}  {image.width}x{image.height}  {elapsed:.1f} ms")
        assert len(rendered) == len(models), "different models returned the same thumbnail"
    finally:
        uninitialize()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("models", type=Path, nargs="+")
    args = parser.parse_args()
    verify(args.models, args.output)
