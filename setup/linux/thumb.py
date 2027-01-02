#!/usr/bin/python3
"""Makes the small picture of a .fka file for the file manager: thumb.py FILE PICTURE SIZE. The RAW photo isn't unpacked, the camera's JPEG is enough."""
import os, subprocess, sys, tempfile
from PIL import Image, ImageOps

path, to, side = sys.argv[1], sys.argv[2], int(sys.argv[3])
fd, name = tempfile.mkstemp(suffix=".jpg")
os.close(fd)
try:
    if subprocess.run([os.path.join(os.path.dirname(os.path.realpath(__file__)), "fka"), "preview", path, name], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode:
        sys.exit(1)  # a video or an archive: the file manager shows the icon
    image = Image.open(name)
    image.draft("RGB", (side, side))
    image = ImageOps.exif_transpose(image)
    image.thumbnail((side, side))
    image.convert("RGBA" if "A" in image.mode or "transparency" in image.info else "RGB").save(to, "PNG")
except (OSError, ValueError):
    sys.exit(1)
finally:
    os.unlink(name)
