<div align="center">

<img src="docs/logo.svg" width="112" alt="">

# Fotarka

**Make your photo and video archive smaller, without losing a single bit.**

[![Latest release](https://img.shields.io/github/v/release/fotarka-app/fotarka?label=release&color=e8590c)](https://github.com/fotarka-app/fotarka/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/fotarka-app/fotarka/total?color=2a78d6)](https://github.com/fotarka-app/fotarka/releases)
[![License: GPL v3](https://img.shields.io/badge/license-GPL--3.0-2a78d6)](LICENSE)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-2a78d6)

[Download](https://github.com/fotarka-app/fotarka/releases/latest) · [Guide](docs/guide.md) · [What it saves](docs/savings.md) · [Build from source](docs/building.md) · [Report a problem](https://github.com/fotarka-app/fotarka/issues)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/window-dark.png">
  <img src="docs/window-light.png" width="820" alt="The Fotarka window with a list of packed photos, their size before and after, and the result of the check">
</picture>

</div>

> [!NOTE]
> **This project is vibe-coded.** The code, the tests and this text were written by an AI (Claude), directed by a person. Don't assume that an expert has reviewed the code.
> Every file is unpacked and compared with the original before it is saved, but keep a backup of your originals.

## Why Fotarka?

RAW photos are large, and general programs such as WinRAR and 7-Zip hardly understand what is in them. Fotarka has its own methods for RAW photos, JPEG, PNG, TIFF, H.264, ProRes and more.
Every photo or video becomes one `.fka` file, and restoring gives back **exactly the same file, byte for byte**: not only the same picture.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/savings-dark.svg">
  <img src="docs/savings-light.svg" width="820" alt="Typical size left: Sony ARW 45%, Fujifilm RAF 52%, Hasselblad 3FR 53%, Nikon NEF 56%, Leica DNG 64%, compressed Sony ARW 72%, lossless Nikon NEF 76%, JPEG 78%, Canon CR2 81%, phone videos 93%">
</picture>

### Compared with other programs

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/compare-dark.svg">
  <img src="docs/compare-light.svg" width="820" alt="Size left. JPEG photos: ZIP, RAR and 7-Zip 99%, ZPAQ 96%, JPEG XL 80%, packJPG 77%, Fotarka 77%, Fotarka with its smallest setting 72%, paq8px 71%. RAW photos without compression: ZIP 80%, 7-Zip 66%, RAR 63%, ZPAQ 55%, Fotarka 50%. Phone videos: others 100%, Fotarka 91%. PNG: others 99%, Fotarka 57%. TIFF: ZIP 47%, RAR 41%, 7-Zip 40%, ZPAQ 31%, Fotarka 23%">
</picture>

Fotarka is made to keep an archive that you still open every day. For JPEG there is one smaller method, paq8px, but it needs minutes for a single photo.
**Smallest files for JPEG photos** (in the options) comes close to it at about 20 times its speed. [How this was measured](docs/savings.md#compared-with-other-programs)

### How fast it is

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/speed-dark.svg">
  <img src="docs/speed-light.svg" width="820" alt="Megabytes per second. Packing RAW photos: ZIP 26, 7-Zip 4.8, ZPAQ 2.7, Fotarka 74, Fotarka with a graphics card 269. Restoring them: 142, 95, 2.7, 122 and 331. Packing JPEG photos: ZIP 28, 7-Zip 16, ZPAQ 1.2, Fotarka 27. Restoring them: ZIP 540, 7-Zip 727, ZPAQ 1.4, Fotarka 45">
</picture>

Fotarka's times for packing include testing every file before it is saved; the other programs were not asked to test theirs. ZIP and 7-Zip restore JPEG photos much faster, because they stored them almost unchanged. [How this was measured](docs/savings.md#speed-compared-with-other-programs)

A graphics card makes RAW photos, R3D and ProRes videos much faster still. This is [off until you switch it on](docs/guide.md#graphics-card):

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/card-dark.svg">
  <img src="docs/card-light.svg" width="820" alt="Packing 27 Hasselblad photos of 100 MP: processor only 78 seconds, Radeon 780M 49, RTX 5070 Laptop 10.8. Restoring them: 45 seconds, or 13.2 and 5.4 for files that the card packed. Packing 62 Sony photos of 24 MP: 41.5, 22 and 7.0 seconds. Restoring them: 23.4, 9.0 and 3.7 seconds. Packing a R3D video of 3.5 GB: usually 200 seconds, 49.9 with the faster method and the processor, 28.9 with the RTX 5070. Restoring it: 101 or 17.4. Packing a ProRes 4444 video of 3.1 GB: 233, 47 and 37.3 seconds. Restoring it: 121 or 21.1">
</picture>

### Good to know

Some files hardly get smaller because they were compressed very well already, such as HEIC and AV1. Fotarka leaves those as they are.
Since version 1.6 there are methods for compressed RAW photos of Canon CR3, Fujifilm RAF, Panasonic RW2, OM System ORF and Pentax PEF. So far they were only tested with generated files, not with real photos: every file is still
restored and compared before it is saved, but how much smaller they get isn't measured yet.

[All measurements](docs/savings.md), from about 1,300 files and 289 RAW cameras.

## Features

- 📦 **Lossless:** every file is tested before it is saved, and originals are never changed or overwritten.
- 🗂️ **Whole folders in one file:** keeps everything together that must stay together, such as the `.dra` archive of a DaVinci Resolve project, and gives back the same folder. You can see the photos and how large everything is, drag files out, add files later, or delete parts. [More](docs/guide.md#whole-folders-in-one-file)
- 🎬 **Faster R3D and ProRes:** an option packs and restores these videos 3 to 5 times as fast on any computer. Off by default. [More](docs/guide.md#faster-r3d-and-prores)
- ⚡ **Can use the graphics card:** RAW photos are then packed up to 7 times as fast, R3D and ProRes videos about 6 times, and checked and restored faster too. Several cards can work together. Off by default. [More](docs/guide.md#graphics-card)
- 🔎 **Search all archives:** finds a file by its name or date, also when the drive with the archive is not connected. [More](docs/guide.md#search-all-archives)
- 🖼️ **Opens like a photo:** double-click a `.fka` to view it, with thumbnails in Explorer and the arrow keys for the whole folder.
- 🎞️ **Works with other programs:** drag packed files onto Lightroom, Photoshop and others. There is a plug-in for Lightroom Classic, tested with JPEG, TIFF and PNG but not yet with RAW photos.
- 👁️ **Shows how it works:** the prediction view shows, for every kind of file and at real speed, what was predicted and what is left to store. [More](docs/guide.md#the-prediction-view)
- 🩹 **Can be repaired:** small damage by a bad disk or copy can be put right with the repair data in every file.
- 💾 **Careful backups:** copy your archive to a server or drive. Every copy is read back and compared, and nothing is deleted.
- 🧹 **Frees up space:** moves originals to the Recycle Bin, but only after testing that they restore exactly.
- 📊 **Shows what you save:** per camera, kind and month, and what in a folder is not packed yet.
- ⌨️ **Command line:** `fka` does the same for scripts.
- 🔒 **Private:** no account, no ads, no telemetry. Fotarka never goes online.

## Install

You need 64-bit Windows 10 or 11.

1. Download `Fotarka-Setup-1.17.0.exe` from the [latest release](https://github.com/fotarka-app/fotarka/releases/latest).
2. Run it. The setup is not signed, so Windows may warn about an unknown publisher: choose "More info", then "Run anyway".
3. Choose what you want: opening `.fka` files with a double-click, dragging them into other programs, a desktop icon, and `fka` on the command line.
4. The first time you open Fotarka, a short setup asks where packed files should go, what to pack, and what to set up in Windows.

The SHA-256 of the setup is in the release notes. If Fotarka is installed already, the setup asks whether to update it, which keeps your options, or to install the new version next to it.
With two versions, you choose [which one Windows uses](docs/guide.md#several-versions).

> [!WARNING]
> **Scheduled work can set off your antivirus program.** On one computer Microsoft Defender moved `Fotarka.exe` to its quarantine right after a planned task was made.
> Photos and `.fka` files were not touched. This is not solved yet, but everything else works without planned tasks. [More about it](docs/guide.md#scheduled-work)

## Quick start

1. Start Fotarka and drop photos, videos or folders on the window.
2. Click **Compress**. The `.fka` files are saved next to the originals, or in the folder you choose under "Save in".
3. Double-click a `.fka` to look at it, or add it to the list and click **Restore** to get the original file back, in the same way next to it or in that folder.

Compressing, restoring, checking, repairing and the backup work as soon as Fotarka runs. These parts need a choice, in the first setup or later:

| Part | Where you switch it on |
|---|---|
| Double-click, thumbnails and the right-click menu in Explorer | The first setup, or **Options...** |
| Dragging `.fka` files from Explorer into other programs | The first setup, or **Options...** > Other programs |
| The Lightroom Classic plug-in | **Tools > Lightroom plug-in** |
| The `fka` command in every folder | The setup, or **Tools > Versions and Windows** |

Not sure if it works for your camera? **Tools > Test with your own photos** packs copies, restores them and compares every byte. Your own files are only read.

On the command line:

```powershell
fka pack -o E:\Archive D:\Photos       # compress a folder
fka check E:\Archive                   # test the archive
fka unpack -o D:\Restored E:\Archive   # restore the exact files
fka archive -o E:\Archive "D:\My film.dra"   # a whole folder in one file
fka join E:\Trip.fka D:\Photos\Trip          # one archive from single .fka files, without packing them again
fka add "E:\Archive\My film.dra.fka" D:\Music   # put more in it
```

## Backups

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/backup-dark.png">
  <img src="docs/backup-light.png" width="820" alt="The backup window: one file is missing on the backup, one is damaged there, and one is only on the backup">
</picture>

Fotarka compares your archive with a copy on a server, a network drive or another disk. It shows what is missing or damaged, and which of two different files is the good one if it can tell.
[How it keeps your files safe](docs/guide.md#backup-to-a-server-or-drive)

## Supported files

| Kind | Files |
|---|---|
| **RAW photos** | ARW, NEF, CR2, RAF, DNG, PEF, ORF, RW2, SRW, 3FR, IIQ, X3F and others |
| **Pictures** | JPEG, PNG, GIF, TIFF, BMP, TGA, PPM, DPX, EXR, FITS and others |
| **Videos** | H.264, H.265, ProRes, ProRes RAW, HAP, RED R3D, Motion JPEG, SER and video without compression, in MOV, MP4, MKV, AVI, MTS, MXF and others |

Other photo and video files are accepted too, and [archives of whole folders](docs/guide.md#whole-folders-in-one-file) take files of any kind. BRAW, CRM, NEV and MLV videos were not tested with real files yet. If a file would not get at least 3% smaller, it is left as it is, or copied unchanged if [you switch that on](docs/guide.md#compress-and-restore).

## Questions

<details>
<summary><b>Is it really lossless?</b></summary>

Yes. The whole file comes back, also its dates and settings inside, and it is compared with the original before the `.fka` is saved. For the [measurements](docs/savings.md) every packed file was
restored and compared: all were identical. Fotarka is still new, so keep another backup of your originals until you have used it for a while.
</details>

<details>
<summary><b>What if Fotarka disappears one day?</b></summary>

Only Fotarka can open `.fka` files. Keep a copy of the setup with your archive: it needs no internet and no account. The source code is free, so anyone can build it again.
</details>

<details>
<summary><b>Can it use my graphics card?</b></summary>

Yes, for RAW photos of most cameras, if they are uncompressed or losslessly compressed, and for R3D and ProRes videos. Switch it on in **Options > Processor and disk**. It needs a card with a normal driver (Vulkan 1.1), also one that is part of the processor.
Photos that are packed this way need Fotarka 1.12 or newer to open them, and videos 1.15 or newer, but no graphics card. JPEG photos, other videos and other files are still packed by the processor. [Measurements](docs/savings.md#with-the-graphics-card)
</details>

<details>
<summary><b>Can I delete my originals?</b></summary>

That is up to you. **Tools > Free up space** first tests that every original restores exactly, and then moves them to the Recycle Bin. Have at least one other copy of photos you can't replace.
</details>

<details>
<summary><b>Can Lightroom open <code>.fka</code> files?</b></summary>

Not directly. Drag them onto Lightroom and they are restored first, or use the [Lightroom Classic plug-in](docs/guide.md#lightroom-classic).
</details>

<details>
<summary><b>Why don't my photos get smaller?</b></summary>

Many cameras compress their photos already. If yours has a setting for uncompressed or compressed RAW, the uncompressed files win the most. HEIC photos and most videos have little left to win.
</details>

<details>
<summary><b>Does it work on macOS or Linux?</b></summary>

No, only on Windows for now.
</details>

<details>
<summary><b>I have <code>.arwz</code> files from ARW Packer.</b></summary>

They work as before. See [Coming from ARW Packer](docs/guide.md#coming-from-arw-packer).
</details>

## Documentation

| | |
|---|---|
| [Guide](docs/guide.md) | Everything the program can do, the command line, and where things are kept |
| [What it saves](docs/savings.md) | Measurements for every kind of file and camera brand |
| [Building](docs/building.md) | Build it yourself, run the tests, and how the source is arranged |
| [Releases](https://github.com/fotarka-app/fotarka/releases) | What is new in every version |

## Help and contributing

Found a problem, or a camera whose files don't get smaller? [Open an issue](https://github.com/fotarka-app/fotarka/issues/new/choose) with the kind of file, the camera and the message you saw.
Please don't attach private photos. The text from "Copy the result" in **Test with your own photos** has no names of files or folders, and helps a lot.

Changes to the code are welcome too: [Building](docs/building.md) explains how to start, and the tests need no photos of yours.

## License

Copyright (C) 2026 the Fotarka authors.

Fotarka is free software: you can redistribute it and modify it under the terms of the [GNU General Public License, version 3](LICENSE), as published by the Free Software Foundation. It comes without any warranty.

The methods for compressed RAW photos of Canon, Fujifilm, Panasonic, Olympus and Pentax follow what [LibRaw](https://www.libraw.org) and [rawspeed](https://github.com/darktable-org/rawspeed) (both LGPL 2.1) show about these formats,
and the one for PNG files of newer programs follows [zlib-ng](https://github.com/zlib-ng/zlib-ng) (zlib license).
The method for ProRes RAW builds on what the decoder of [FFmpeg](https://ffmpeg.org) (LGPL 2.1 or later, by Paul B Mahol and Lynne) shows about this format.

The setup also contains Python, Tcl/Tk, Pillow, parts of PyInstaller and the Rust standard library, each under its own license. Their texts are in the folder `licenses` of the installed program.
The RAW photos for the measurements came from [raw.pixls.us](https://raw.pixls.us). Thank you to everybody who shares them.
