# Building Fotarka

1. Install the tools, in PowerShell. Skip what you have already.

   ```powershell
   winget install -e --id Git.Git
   winget install -e --id Python.Python.3.14
   winget install -e --id Rustlang.Rustup
   winget install -e --id Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
   winget install -e --id JRSoftware.InnoSetup
   ```

   The Visual Studio Build Tools have the linker that Rust needs. Inno Setup 6 is only for making the setup.
2. Open a new PowerShell window, and get the source:

   ```powershell
   git clone https://github.com/fotarka-app/fotarka.git
   cd fotarka
   ```
3. Install the Python packages:

   ```powershell
   python -m pip install pillow pyinstaller
   ```
4. Build:

   ```powershell
   powershell -ExecutionPolicy Bypass -File build.ps1
   ```

   Add `-NoSetup` to leave out the setup.

The program is then in `dist\Fotarka` (start `Fotarka.exe`), and the setup in `setup`.

## How it is built

| Folder | What is in it |
|---|---|
| `source/engine` | The engine in Rust, without other packages: `fka.exe`, the Explorer helpers and the thumbnail library |
| `source/*.py`, `app.pyw` | The window, in Python with Tkinter |
| `source/lightroom` | The Lightroom Classic plug-in |
| `source/logo` | The logo as an editable vector file |
| `setup` | The script for Inno Setup |
| `tests` | The tests |

The programs for the graphics card are `waves.comp` (photos) and `tides.comp` (videos) in `source/engine/src/gpu`. The finished ones (`waves*.spv`, `tides*.spv`) are part of the source, so you only need this after a change:

```powershell
python source\engine\src\gpu\build.py C:\path\to\glslang.exe
```

## Tests

```powershell
Get-ChildItem tests\test_*.py | ForEach-Object { python $_.FullName }
```

`cargo test --release` in `source\engine` tests the parts of the engine.

They make their own pictures, and videos if `ffmpeg` is there. They use temporary folders and their own settings, never yours.
Set `FOTARKA_BACKUP_TO` to an empty folder on a server to run the backup tests there.
