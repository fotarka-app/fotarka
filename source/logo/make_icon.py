"""Makes ../app.ico from "Fotarka logo.vectorcraft" (or the .svg). Needs VectorCraft and Pillow."""
import os, re, subprocess, tempfile
from PIL import Image
here = os.path.dirname(os.path.abspath(__file__))
tool = r"C:\Program Files\VectorCraft\vectorcraft-cli.exe"
with tempfile.TemporaryDirectory() as t:
    def picture(source, name):
        out = os.path.join(t, name)
        subprocess.run([tool, "convert", source, out], check=True, stdout=subprocess.DEVNULL)
        with Image.open(out) as i: return i.convert("RGBA")
    native = os.path.join(here, "Fotarka logo.vectorcraft")
    big = picture(native, "big.png")
    # The handle on the hull is only a smudge in the smallest icons: leave it out there.
    svg = os.path.join(t, "small.svg")
    subprocess.run([tool, "convert", native, svg], check=True, stdout=subprocess.DEVNULL)
    text = open(svg, encoding="utf-8").read()
    text, n = re.subn(r'<(?:rect|path)\b[^>]*id="Archive[^>]*/>', "", text)
    if n != 1: print("note: the handle was not found, small icons keep it")
    open(svg, "w", encoding="utf-8").write(text)
    small = picture(svg, "small.png")
sizes = [(small if n <= 24 else big).resize((n, n), Image.LANCZOS) for n in (256, 128, 64, 48, 32, 24, 16)]
sizes[0].save(os.path.join(here, "..", "app.ico"), sizes=[i.size for i in sizes], append_images=sizes[1:])
