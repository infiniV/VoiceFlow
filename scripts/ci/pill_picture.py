#!/usr/bin/env python3
"""Whether the pill is in a picture of its own window's place on the screen.

  pill_picture.py wav FILE           writes ten seconds of a quiet tone to play instead of a microphone
  pill_picture.py diff BEFORE AFTER  two uncompressed BMP files of the same size, without and with the pill
  pill_picture.py test               breaks made-up pictures to prove `diff`

The pill is there when enough of the middle changed. The corners have to be as before: a window that is not see-through,
or that has a shadow or a frame, changes them.
"""
import math
import struct
import sys
import wave


def picture(data):
    """Size and one pixel getter, whichever way up the rows are."""
    if data[:2] != b"BM":
        raise SystemExit("not a BMP file")
    start, w, h = struct.unpack_from("<I4xii", data, 10)
    bits, packing = struct.unpack_from("<HI", data, 28)
    if packing not in (0, 3) or bits not in (24, 32):
        raise SystemExit(f"cannot read this BMP: {bits} bits, compression {packing}")
    step, row = bits // 8, (w * bits + 31) // 32 * 4
    up, h = h > 0, abs(h)

    def at(x, y):
        i = start + (h - 1 - y if up else y) * row + x * step
        return data[i : i + 3]

    return w, h, at


def verdict(before, after):
    (w, h, a), (w2, h2, b) = picture(before), picture(after)
    if (w, h) != (w2, h2):
        return f"the pictures differ in size: {w}x{h} and {w2}x{h2}"
    changed = lambda x, y: max(abs(p - q) for p, q in zip(a(x, y), b(x, y))) > 24
    share = sum(changed(x, y) for y in range(h) for x in range(w)) / (w * h)
    c = max(2, h // 26)
    corners = sum(changed(x, y) for y in (*range(c), *range(h - c, h)) for x in (*range(c), *range(w - c, w)))
    print(f"{share:.1%} of the picture changed, {corners} pixels in the corners")
    if share < 0.03:
        return "no pill"
    if corners:
        return "the window around the pill is not see-through"
    return None


def bmp(w, h, pixel, bits=24, down=False):
    row = (w * bits + 31) // 32 * 4
    rows = [b"".join(bytes(pixel(x, y)) + b"\0" * (bits // 8 - 3) for x in range(w)).ljust(row, b"\0") for y in range(h)]
    body = b"".join(rows if down else rows[::-1])
    head = struct.pack("<IiiHHIIiiII", 40, w, -h if down else h, 1, bits, 0, len(body), 0, 0, 0, 0)
    return b"BM" + struct.pack("<IHHI", 54 + len(body), 0, 0, 54) + head + body


def test():
    wall = lambda x, y: (x % 200, y % 200, 90)
    pill = lambda x, y: (10, 10, 10) if 100 < x < 300 and 40 < y < 80 else wall(x, y)
    box = lambda x, y: (255, 255, 255) if not 100 < x < 300 else (10, 10, 10)
    plain = bmp(400, 104, wall)
    assert verdict(plain, bmp(400, 104, pill)) is None
    assert verdict(plain, bmp(400, 104, pill, 32, True)) is None, "other layouts of the same picture"
    assert verdict(plain, plain) == "no pill"
    assert "see-through" in verdict(plain, bmp(400, 104, box))
    assert "size" in verdict(plain, bmp(200, 104, wall))
    print("pill picture: ok")


def tone(path):
    with wave.open(path, "wb") as f:
        f.setparams((1, 2, 16_000, 0, "NONE", ""))
        f.writeframes(b"".join(struct.pack("<h", int(6000 * math.sin(i * 0.12))) for i in range(160_000)))


match sys.argv[1:]:
    case ["wav", path]:
        tone(path)
    case ["diff", before, after]:
        why = verdict(open(before, "rb").read(), open(after, "rb").read())
        sys.exit(why and f"pill picture: {why}")
    case ["test"]:
        test()
    case _:
        sys.exit(__doc__)
