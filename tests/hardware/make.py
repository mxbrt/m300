"""Writes the hardware test PDFs: plain PDF 1.4, bed-sized pages, exact pen colours."""
import sys
import zlib

MM = 72 / 25.4
BED_W, BED_H = 1728.0, 864.0  # 24 x 12 in, in points
HAIR = 0.072  # 0.001 in

PENS = {
    "black": (0, 0, 0),
    "red": (1, 0, 0),
    "green": (0, 1, 0),
    "blue": (0, 0, 1),
    "magenta": (1, 0, 1),
    "orange": (1, 0.4, 0),
}


class Page:
    """Collects drawing commands; coordinates are millimetres from the top-left of the bed."""

    def __init__(self):
        self.ops = []
        self.images = []
        self.has_text = False

    def _pt(self, x, y):
        return x * MM, BED_H - y * MM

    def _colour(self, name, op):
        r, g, b = PENS[name]
        self.ops.append(f"{r:g} {g:g} {b:g} {op}")

    def fill_rect(self, x, y, w, h, colour="black"):
        px, py = self._pt(x, y + h)
        self._colour(colour, "rg")
        self.ops.append(f"{px:.3f} {py:.3f} {w * MM:.3f} {h * MM:.3f} re f")

    def fill_circle(self, cx, cy, r, colour="black"):
        self._colour(colour, "rg")
        self.ops.append(self._circle(cx, cy, r) + " f")

    def _circle(self, cx, cy, r):
        k = 0.5522847498 * r
        p = lambda x, y: "%.3f %.3f" % self._pt(x, y)
        return (
            f"{p(cx + r, cy)} m "
            f"{p(cx + r, cy + k)} {p(cx + k, cy + r)} {p(cx, cy + r)} c "
            f"{p(cx - k, cy + r)} {p(cx - r, cy + k)} {p(cx - r, cy)} c "
            f"{p(cx - r, cy - k)} {p(cx - k, cy - r)} {p(cx, cy - r)} c "
            f"{p(cx + k, cy - r)} {p(cx + r, cy - k)} {p(cx + r, cy)} c h"
        )

    def cut_rect(self, x, y, w, h, colour):
        px, py = self._pt(x, y + h)
        self._colour(colour, "RG")
        self.ops.append(f"{HAIR} w {px:.3f} {py:.3f} {w * MM:.3f} {h * MM:.3f} re S")

    def cut_circle(self, cx, cy, r, colour):
        self._colour(colour, "RG")
        self.ops.append(f"{HAIR} w " + self._circle(cx, cy, r) + " S")

    def cut_line(self, points, colour):
        self._colour(colour, "RG")
        path = " ".join(
            "%.3f %.3f %s" % (*self._pt(x, y), "m" if i == 0 else "l")
            for i, (x, y) in enumerate(points)
        )
        self.ops.append(f"{HAIR} w {path} S")

    def image(self, x, y, w, h, width, height, pixels):
        """A grey image; `pixels` is width*height bytes, 0 black, 255 white, top row first."""
        name = f"Im{len(self.images)}"
        self.images.append((name, width, height, bytes(pixels)))
        px, py = self._pt(x, y + h)
        self.ops.append(f"q {w * MM:.3f} 0 0 {h * MM:.3f} {px:.3f} {py:.3f} cm /{name} Do Q")

    def text(self, x, y, size, string):
        """A label, for the overview only: the job files contain no text."""
        self.has_text = True
        px, py = self._pt(x, y)
        self.ops.append(f"0.4 0.4 0.4 rg BT /F1 {size} Tf {px:.3f} {py:.3f} Td ({string}) Tj ET")

    def mirrored(self, centre_x):
        """Flips what is drawn until `restore` left to right about `centre_x`."""
        self.ops.append(f"q -1 0 0 1 {2 * centre_x * MM:.3f} 0 cm")

    def restore(self):
        self.ops.append("Q")

    def write(self, path):
        objects = []
        add = lambda body: (objects.append(body), len(objects))[1]
        catalog = add(None)
        pages = add(None)
        xobjects = []
        for name, width, height, pixels in self.images:
            data = zlib.compress(pixels, 9)
            head = (
                f"<< /Type /XObject /Subtype /Image /Width {width} /Height {height} "
                f"/ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode "
                f"/Length {len(data)} >>\nstream\n"
            ).encode()
            xobjects.append((name, add(head + data + b"\nendstream")))
        content = "\n".join(self.ops).encode()
        stream = add(b"<< /Length %d >>\nstream\n" % len(content) + content + b"\nendstream")
        font = "/Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> " if self.has_text else ""
        resources = "<< " + font + "/XObject << " + " ".join(f"/{n} {i} 0 R" for n, i in xobjects) + " >> >>"
        page = add(
            f"<< /Type /Page /Parent {pages} 0 R /MediaBox [0 0 {BED_W:g} {BED_H:g}] "
            f"/Resources {resources} /Contents {stream} 0 R >>".encode()
        )
        objects[catalog - 1] = f"<< /Type /Catalog /Pages {pages} 0 R >>".encode()
        objects[pages - 1] = f"<< /Type /Pages /Kids [{page} 0 R] /Count 1 >>".encode()
        out = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
        offsets = []
        for number, body in enumerate(objects, 1):
            offsets.append(len(out))
            out += b"%d 0 obj\n" % number + body + b"\nendobj\n"
        xref = len(out)
        out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1)
        for offset in offsets:
            out += b"%010d 00000 n \n" % offset
        out += b"trailer\n<< /Size %d /Root %d 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (
            len(objects) + 1,
            catalog,
            xref,
        )
        with open(path, "wb") as f:
            f.write(out)


def ramp(width, height, dark=0, light=235, steps=0):
    """Left dark, right light. With `steps`, the top third is a step wedge."""
    rows = bytearray()
    for y in range(height):
        for x in range(width):
            t = x / (width - 1)
            if steps and y < height // 3:
                t = int(t * steps * 0.9999) / (steps - 1)
            rows.append(round(dark + (light - dark) * min(t, 1.0)))
    return rows


def patch(page, x, y, coloured=False):
    """A 30 x 20 mm design that is different in every direction."""
    c = (lambda name: name) if coloured else (lambda name: "black")
    page.fill_rect(x + 2, y + 2, 3, 12, c("red"))        # F: stem
    page.fill_rect(x + 5, y + 2, 6, 3, c("red"))         # F: top bar
    page.fill_rect(x + 5, y + 7, 4, 3, c("red"))         # F: middle bar
    for i in range(4):                                   # fine vertical lines
        page.fill_rect(x + 14 + 1.2 * i, y + 2, 0.3, 12, c("blue"))
    page.fill_circle(x + 24, y + 8, 4, c("orange"))
    page.image(x + 2, y + 15.5, 26, 3, 260, 30, ramp(260, 30))
    if coloured:
        page.cut_rect(x, y, 30, 20, "red")               # would be cut without Clipart mode
    else:
        page.cut_rect(x, y, 30, 20, "blue")


def corner_marks(page, inset=15.0, leg=10.0):
    w, h = BED_W / MM, BED_H / MM
    for cx, sx in ((inset, 1), (w - inset, -1)):
        for cy, sy in ((inset, 1), (h - inset, -1)):
            page.cut_line([(cx + sx * leg, cy), (cx, cy), (cx, cy + sy * leg)], "blue")


ROW_Y = 70.0
SLOT_X = [30.0, 70.0, 110.0, 150.0, 190.0]


def cuts(p):
    p.cut_rect(30, 25, 20, 20, "red")                    # the 20 mm square
    p.cut_rect(65, 20, 30, 30, "red")                    # nested: outer
    p.cut_circle(80, 35, 7, "red")                       # nested: inner
    p.cut_rect(110, 25, 20, 20, "magenta")               # two passes
    p.fill_rect(145, 25, 20, 15, "black")
    p.fill_rect(170, 25, 20, 15, "green")
    corner_marks(p)


LARGE = (250, 20, 150, 100)


def overview(out):
    """All seven jobs on one page as they should come out. Not for printing to the laser."""
    p = Page()
    cuts(p)
    p.text(30, 17, 9, "1: square, circle in square, two passes, two engraved areas, corner marks")
    labels = ["2: 1000 dpi", "3: 333 dpi", "4: 250 dpi", "5: 200 dpi, mirrored", "6: clipart"]
    for slot, label in enumerate(labels):
        x = SLOT_X[slot]
        p.text(x, ROW_Y + 24, 7, label)
        if slot == 3:
            p.mirrored(x + 15)
            patch(p, x, ROW_Y)
            p.restore()
        else:
            patch(p, x, ROW_Y, coloured=slot == 4)
    p.image(*LARGE, 1500, 1000, ramp(1500, 1000, steps=10))
    p.text(LARGE[0], LARGE[1] + LARGE[3] + 5, 9, "7: large engraving, 150 x 100 mm")
    p.write(f"{out}/overview.pdf")


def main(out):
    overview(out)

    # 1. Cutting, pens and bed corners.
    p = Page()
    cuts(p)
    p.write(f"{out}/1-cuts.pdf")

    # 2-5. The same patch, one per slot, for the per-job settings.
    for number, slot in ((2, 0), (3, 1), (4, 2)):
        p = Page()
        patch(p, SLOT_X[slot], ROW_Y)
        p.write(f"{out}/{number}-patch.pdf")

    # 5. Mirror: drawn on the far side of the bed, so that the mirrored job
    # lands in slot 3.
    p = Page()
    patch(p, BED_W / MM - SLOT_X[3] - 30, ROW_Y)
    p.write(f"{out}/5-patch-mirror.pdf")

    # 6. Clipart mode: colours and a red outline.
    p = Page()
    patch(p, SLOT_X[4], ROW_Y, coloured=True)
    p.write(f"{out}/6-clipart.pdf")

    # 7. A large engraving with shades.
    p = Page()
    p.image(*LARGE, 1500, 1000, ramp(1500, 1000, steps=10))
    p.write(f"{out}/7-large.pdf")


if __name__ == "__main__":
    main(sys.argv[1])
