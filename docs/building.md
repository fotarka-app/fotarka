# Building Fotarka

1. Install the tools in PowerShell. Skip those that you already have.

   ```powershell
   winget install -e --id Git.Git
   winget install -e --id Python.Python.3.14
   winget install -e --id Rustlang.Rustup
   winget install -e --id Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
   winget install -e --id JRSoftware.InnoSetup
   ```

   The Visual Studio Build Tools contain the linker that Rust needs. Inno Setup 6 is only needed to make the installer.
2. Open a new PowerShell window and download the source code:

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

   Add `-NoSetup` if you don't need the installer.

You will find the program in `dist\Fotarka` (start `Fotarka.exe`) and the installer in `setup`.

## Linux

On Linux, only the command-line program `fka` exists so far. There is no window yet. [What is different there](guide.md#linux)

1. Install [Rust](https://rustup.rs) and a C compiler, which is only used for linking. On Ubuntu: `sudo apt install gcc git`
2. Build:

   ```sh
   git clone https://github.com/fotarka-app/fotarka.git
   cd fotarka
   sh build.sh
   ```

You will find the program in `dist`. Copy `fka` to a folder in your `PATH`, such as `~/.local/bin`. To test it, run `python3 tests/test_linux.py`.

## How the source code is organized

| Folder | What it contains |
|---|---|
| `source/engine` | The engine, written in Rust without any other packages: `fka.exe`, the Explorer helpers and the thumbnail library |
| `source/*.py`, `source/app.pyw` | The program window, written in Python with Tkinter |
| `source/lightroom` | The Lightroom Classic plug-in |
| `source/logo` | The logo as an editable vector file |
| `setup` | The Inno Setup script for the installer |
| `tests` | The tests |

The programs that run on the graphics card are `waves.comp` (photos) and `tides.comp` (videos) in `source/engine/src/gpu`. The compiled versions (`waves*.spv`, `tides*.spv`) are included, so you only need this command after changing one of them:

```powershell
python source\engine\src\gpu\build.py C:\path\to\glslang.exe
```

## Tests

```powershell
Get-ChildItem tests\test_*.py | ForEach-Object { python $_.FullName }
```

To test the individual parts of the engine, run `cargo test --release` in `source\engine`.

The tests generate their own pictures. If `ffmpeg` is installed, they generate videos too. They use temporary folders and their own settings, never yours.
To run the backup tests on a server, set `FOTARKA_BACKUP_TO` to an empty folder on that server.
