"""Makes the .spv files from waves.comp. Needs glslang (https://github.com/KhronosGroup/glslang): python build.py path/to/glslang.exe"""
import subprocess, sys
from pathlib import Path
here = Path(__file__).parent
for task in range(10):
    subprocess.run([sys.argv[1], "-V", "--target-env", "vulkan1.1", f"-DTASK={task}", "-g0", str(here / "waves.comp"), "-o", str(here / f"waves{task}.spv")], check=True, stdout=subprocess.DEVNULL)
