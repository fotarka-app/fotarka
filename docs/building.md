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

This makes a package for Ubuntu 24.04 or later and Debian 13 or later. [What is different on Linux](guide.md#linux)

1. Install [Rust](https://rustup.rs) and a C compiler, which is only used for linking. On Ubuntu: `sudo apt install gcc git`
2. Build:

   ```sh
   git clone https://github.com/fotarka-app/fotarka.git
   cd fotarka
   sh build.sh
   ```

3. Install the package. This also installs what it needs, such as Python's Tkinter and Pillow:

   ```sh
   sudo apt install ./dist/fotarka_*.deb
   ```

On other systems, the command-line program is in `dist`: copy `fka` to a folder in your `PATH`, such as `~/.local/bin`. The window needs Python 3.12 or later with Tkinter and Pillow. Copy `fka` to `source`, and run `python3 source/app.pyw`.

To test it, run `python3 tests/test_linux.py` and `python3 tests/test_linux_window.py`. To run one of the Windows tests on Linux, use `python3 tests/on_linux.py test_backup.py`: it skips what only Windows has.

## macOS

This makes the command-line program, for Apple and Intel processors in one file, and the app for the processor of your Mac. [What is different on macOS](guide.md#macos)

1. Install [Rust](https://rustup.rs) and Apple's command-line tools: `xcode-select --install`
2. Build:

   ```sh
   git clone https://github.com/fotarka-app/fotarka.git
   cd fotarka
   sh build.sh
   ```

   The app needs Python 3.12 or later from [python.org](https://www.python.org/downloads/macos/), with two packages: `python3 -m pip install pillow pyinstaller`. Without them, only the command-line program is made.

3. Copy `Fotarka.app` from `dist` to Applications, and `fka` to a folder in your `PATH`, such as `/usr/local/bin`.

To test it, run `python3 tests/test_linux.py`, which also has the tests for macOS, and `python3 tests/test_mac_window.py`. `tests/mac_app.py` starts the finished app and takes pictures. GitHub runs them on Macs with both kinds of processors, and checks that Windows, Linux and macOS restore each other's files: [systems.yml](../.github/workflows/systems.yml).

## How the source code is organized

| Folder | What it contains |
|---|---|
| `source/engine` | The engine, written in Rust without any other packages: `fka.exe`, the Explorer helpers and the thumbnail library |
| `source/*.py`, `source/app.pyw` | The program window, written in Python with Tkinter |
| `source/receive.py`, `source/phone.py` | Receiving from the iPhone and iPad app. The app itself is in the folder `phone` of the [iphone branch](https://github.com/fotarka-app/fotarka/tree/iphone/phone) |
| `source/lightroom` | The Lightroom Classic plug-in |
| `source/logo` | The logo as an editable vector file |
| `setup` | The Inno Setup script for the installer, and the package for Linux |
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
