<img src="docs/logo.svg" width="96" alt="">

# Fotarka

Lossless archive for photos and videos on Windows. Files get smaller, and restored files are identical to the original, byte for byte.

> [!NOTE]
> **This project is vibe-coded.** The code, the tests and this text were written by an AI (Claude), directed by a person. Don't assume that
> an expert has reviewed the code. Every file is unpacked and compared with the original before it is saved, but keep a backup of your originals.

## Install

Needs 64-bit Windows 10 or 11.

1. Download `Fotarka-Setup-1.1.2.exe` from [Releases](../../releases).
2. Run it. The setup is not signed, so Windows may warn about an unknown publisher: choose "More info", then "Run anyway".
3. Choose what you want: opening `.fka` files with a double-click, dragging them into other programs, a desktop icon,
   and `fka` on the command line.
4. Start Fotarka, drop photos or folders on the window, and click Compress.

## Build from source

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

The program is then in `dist\Fotarka` (start `Fotarka.exe`), and the setup in `setup`. The engine uses no other Rust packages.
The tests are `python tests/test_engine.py`, `test_damage.py`, `test_window.py`, `test_problems.py`, `test_comfort.py`, `test_corners.py` and `test_second.py`, `test_third.py`, `test_lists.py`. They make their own pictures, and videos if `ffmpeg` is there.
`source/logo` has the logo as an editable vector file.

![The Fotarka window](docs/window.png)

## What it saves

| Files | Size left |
|---|---|
| Uncompressed Sony ARW (tested with the ILCE-7M3) | about 43 to 45% |
| Compressed Sony ARW, lossless and lossy (ILCE-7M3, ILCE-7M4) | about 73 to 78% |
| Nikon NEF (D750 lossless, Z 6 uncompressed) | about 46 to 61% |
| Canon CR2 (EOS 700D) | about 78% |
| Fujifilm RAF, uncompressed (X-T3) | about 45% |
| DNG, uncompressed (Sigma fp) or with lossless JPEG (Adobe) | about 27%, and about 90% |
| RED R3D (KOMODO, V-RAPTOR) | about 80 to 83% (two clips) |
| RED R3D of older cameras | about 88 to 100%: general method, not tested |
| Canon CR3, compressed RAF, DNG with JPEG XL | can't be made smaller: left as they are |
| JPEG, normal and progressive | about 80 to 90% |
| HAP videos (MOV) | about 32 to 56%, and 1 to 18% where much of the picture stands still |
| Apple ProRes 4444 with still parts, as in animations (MOV) | about 0.1 to 17% |
| Apple ProRes 422 HQ (MOV) | about 49 to 79% (two clips) |
| H.264 videos, 8 and 10 bits (MP4, MOV, MKV, AVI, MTS, TS) | about 85 to 96% |
| H.265 videos, as from phones and GoPro (MP4, MOV, MKV, TS) | about 90 to 95% |
| H.264 and H.265 with 4:4:4 colours, AV1, VP9 | left as they are |
| PNG | about 30 to 75%; tiny ones are left as they are |
| TIFF (also with LZW or ZIP), BMP, TGA, PPM, DPX, EXR | about 15 to 65% |
| GIF | about 45 to 70% |
| Motion JPEG (AVI, MOV) | about 65 to 90% |
| Video without compression (AVI, MOV, Y4M) | about 10 to 50% |
| Apple ProRes 422, LT and Proxy (also in MXF) | about 75 to 85% (short test videos) |
| HEIC, AVIF, WebP, JPEG XL, JPEG 2000 | nothing to a few %: mostly left as they are |
| DNxHR, DV, CineForm, PSD, DDS, ICO, Radiance HDR and others | general method: depends on the file |

## Using it

- `Fotarka.exe`: the window. Drop photos or folders, then Compress, Restore or Check integrity. Double-click to view. The rest is under Tools.
  If files are chosen in the list, only those are worked on, and the button says so: "Compress selected (3)". Esc chooses none.
  Files with a problem are counted until they are fine; "Show only problems" lists just those. Point at a result to read all of it.
  Click a heading to sort, and right-click files for everything that can be done with them. Files that you drop during work are added afterwards.
  Light or dark colours follow Windows, or your choice under Options, Appearance.
- `fka.exe`: the same for the command line. Run it without arguments for help.
- Options (in the window) apply to double-clicking a `.fka` in Explorer as well: the viewer, quick previews instead of
  RAW, the whole folder or one photo, how many photos to prepare in advance, thumbnails, processor use, disk space.
  They are kept in `%APPDATA%\Fotarka\settings.txt`.
- Quick previews are the camera's own JPEG (1920x1080 on the ILCE-7M3), stored apart from the RAW pixels.
  Photos without one, such as DNG from the Sigma fp, are always opened in full and have no thumbnail.
- With "whole folder", the viewer sees every `.fka` as a photo in `%TEMP%\Fotarka View`. Photos are restored when they
  are opened and removed when the viewer closes (two hours after the last photo with the Windows default program).
  This needs Windows 10 1809 or later and an NTFS disk; otherwise only the photo you opened is restored.
- Opened photos are read-only copies. If you move this folder, set the viewer again in the options.
- "Processor threads" sets how many threads are used in all, from 1 to every thread of the computer. It can be changed
  while photos are being compressed. The command line has `--threads N` (0 = all).
- "Watch prediction" shows how the compressor predicts a photo or video: the selected one, or the ones in progress. It
  replays a recording of the real work, slower if you like, and never changes the result. For H.264 and H.265 it shows what
  the video really stores: movements and detail, not the finished picture. Files that are packed with a general method have no view.
- **Drag `.fka` files or whole folders from Explorer onto Lightroom**, Photoshop, DaVinci Resolve and others. Those can't read
  `.fka`, so the files are restored first, and the program gets the restored files. Small text next to the mouse shows how far
  it is; click it to stop. Dragging from the list in the window works the same way.
- Restored files are kept in a folder named `Fotarka cache` next to the packed files, and are restored only once. Lightroom goes on
  using them there, so don't delete them while you work on them. If you did, drag the packed files again: they come back in the
  same place, and Lightroom finds them. Edits saved in the cache (by Lightroom or others) are never overwritten.
  Options, "Other programs" changes the place (same folder, or one folder for everything) and the list of programs.
- A small helper, `fotarka-drag.exe`, waits in the background for this. It starts with the window, or with Windows if you choose so in
  the options or the setup. A program that was started as administrator doesn't accept files from normal programs; Windows forbids it.
- **Repair data** (on by default, Options > Compressing): every new `.fka` gets about 1.8% extra, with which small damage by a bad
  disk or copy is put right completely. Damaged files still open and restore; "Tools > Repair damaged .fka files" also mends the file
  itself. It covers a damaged stretch of roughly half a percent of the file; more than that is refused, never guessed.
  A `.fka` that lost a little of its end, or got something extra behind it, is repaired in the same way. What was behind it is kept in a `.rest` file.
  "Tools > Add repair data to older .fka files" does so for files of earlier versions, after testing each one.
- **Check integrity**: the button, the right-click menu, or by itself every day, week or month (Tools > Schedule and watched folders). On a laptop, planned work waits until it is plugged in, unless you allow the battery.
  Planned checks can repair files at once. You only see a message when something is wrong; every run leaves a report in
  `%APPDATA%\Fotarka\reports`.
- **Watched folders** (same window): new photos are packed every hour, day, week or month, and copied to a second place such as a
  server if you like. Every copy is read again and compared. Originals stay. Planned work needs you to be signed in to Windows.
- **Planned work and antivirus programs:** Fotarka is not signed yet, and creating a planned task is something that malware does too.
  On one computer Microsoft Defender moved `Fotarka.exe` to its quarantine right after the first task was made
  (`Behavior:Win32/Persistence.A!ml`). Photos and `.fka` files were not touched, but the program was gone. Until this is solved, you may prefer
  to check and pack by hand. Everything else works without planned tasks.
- **Free up space** (Tools): tests that every original is packed and restores exactly, then asks, then moves the originals to the
  Recycle Bin. The space is free when you empty it. Drives without a Recycle Bin (network, memory cards) are left alone.
- **Lightroom plug-in** (Tools > Lightroom plug-in, Lightroom Classic): archive chosen photos, and bring them back, while ratings, keywords and
  edits stay in the catalog. Archived photos are in the collection "Archived (Fotarka)". Lightroom calls them missing: don't let
  "Synchronize Folder" remove missing photos from the catalog, or their edits are lost. Bringing photos back keeps their `.fka` files;
  delete those yourself if you don't want both. Tested in Lightroom Classic with JPEG, TIFF and PNG, not yet with RAW.
- **Right-click** photos, videos or folders in Explorer: "Compress with Fotarka". In Windows 11 it is under "Show more options".
- **Cache manager** (Tools): how much the restored copies take, and deletes the ones you choose. Copies that were changed are kept.
- **Statistics** and **Estimate the savings** (Tools): what was saved per camera, kind and month, and for every file, where entries can also be taken out; and what a folder would give, before packing it.
- **Pause** holds the work; closing the window or restarting the computer is fine too: the program asks to go on with the rest.
- Import whole folders: with a "Save in" folder, each imported folder keeps its name and all its subfolders there.
  Restoring works the same way. Options (Compressing) set which kinds are taken from folders.
- Every file becomes one `.fka` file, for example `DSC01234.ARW.fka` or `trip.mov.fka`. A video opens in the Windows
  default program for it, after it is restored in a temporary folder. Only this program can open it: keep a copy of
  the program with your archives.
- Files that would not get at least 3% smaller, repair data included, are left as they are, and no `.fka` is made.
- Originals that are empty, cut off or broken in a visible way are named when they are packed, so you can copy them again while the card still has them.
  This looks at how the file is built (JPEG, PNG, TIFF, most camera formats, MP4 and MOV), not at every pixel: no message is no proof that a photo is fine.
- Each file is unpacked again and compared with the original before it is saved. Originals are never changed,
  and only removed when you ask for it (to the Recycle Bin). Existing files are never overwritten.
- Other cameras (ORF, RW2, PEF, SRW, 3FR, IIQ and more) and other camera videos (BRAW, CRM, ARI, NEV, MLV) are accepted too,
  but were not tested with real files. They get smaller if a method fits, and are left as they are if not.
- R3D takes more processor time than other files: 500 MB takes about a minute to pack and half a minute to restore on a 16-thread
  computer, and 3.5 GB about 5 minutes and 2 minutes.
- HAP and ProRes videos take time too, in both directions: 1 GB takes about 80 seconds to pack and 40 to restore on a 16-thread
  computer. Videos where the pictures repeat are much faster. HAP Alpha, HAP Q and interlaced ProRes get the general method.
- PNG, GIF, TIFF and EXR: the compression inside the file is undone, the picture is packed with a better method, and restoring
  makes exactly the same file again. A PNG of 73 MB took 14 seconds, one of 173 MB (16 bits) 55 seconds, on a 16-thread computer.
- H.264 and H.265 videos were compressed well by the camera already, so little can be gained, and it takes long: 200 MB took 2 minutes to pack and 45 seconds to restore
  on a 16-thread computer.
- Files that end in `.ts` are taken only if they are videos: source code often has this name. `.mod` videos are not taken from
  folders. The command line takes them if you name the file.

Fotarka is new: keep your originals, or another backup of them, until you have used it for a while.

## Coming from ARW Packer (v0.1 to v0.13)

- New files end in `.fka`. **Files that end in `.arwz` keep working in the same way**: double-click, thumbnails, restore, check, repair,
  drag to Lightroom. A photo that is packed as `.arwz` already is not packed again.
- "Tools > Rename .arwz files to .fka" gives old files the new ending, if you like. Only the name changes.
- ARW Packer v0.13 can open new files after you rename them from `.fka` to `.arwz`; v0.11 and v0.12 too if they were packed without
  repair data (an option).
- The first time, Fotarka begins with the options, statistics and planned work of ARW Packer. Planned work, the drag helper and the
  right-click menu move to Fotarka. ARW Packer itself stays installed until you remove it.
- An existing `ARWZ cache` folder stays in use, because Lightroom knows the photos by their place in it. New ones are named `Fotarka cache`.

## License

Copyright (C) 2026 the Fotarka authors.

Fotarka is free software: you can redistribute it and modify it under the terms of the GNU General Public License, version 3,
as published by the Free Software Foundation. It comes without any warranty. See [LICENSE](LICENSE).

The setup also contains Python, Tcl/Tk, Pillow, parts of PyInstaller and the Rust standard library, each under its own
license. Their texts are in the folder `licenses` of the installed program.
