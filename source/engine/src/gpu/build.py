"""Makes the .spv files from waves.comp and tides.comp. Needs glslang (https://github.com/KhronosGroup/glslang): python build.py path/to/glslang.exe"""
import subprocess, sys
from pathlib import Path
here = Path(__file__).parent
for name, count in ("waves", 10), ("tides", 5):
    for task in range(count):
        subprocess.run([sys.argv[1], "-V", "--target-env", "vulkan1.1", f"-DTASK={task}", "-g0", str(here / f"{name}.comp"), "-o", str(here / f"{name}{task}.spv")], check=True, stdout=subprocess.DEVNULL)
