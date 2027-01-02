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
> Every packed file is unpacked and compared with the original before it is saved. Even so, keep a backup of your originals.

## Why Fotarka?

RAW photos are large, and general-purpose programs such as WinRAR and 7-Zip are not designed for them. Fotarka has its own methods for RAW photos, JPEG, PNG, TIFF, H.264, ProRes and more.
Every photo or video becomes one `.fka` file. Restoring it gives you **exactly the same file, byte for byte**, not just the same picture.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/savings-dark.svg">
  <img src="docs/savings-light.svg" width="820" alt="Typical size left: Sony ARW 45%, Fujifilm RAF 52%, Hasselblad 3FR 53%, Nikon NEF 56%, Leica DNG 64%, compressed Sony ARW 72%, losslessly compressed Nikon NEF 76%, JPEG 78%, Canon CR2 81%, phone videos 93%">
</picture>

### Compared with other programs

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/compare-dark.svg">
  <img src="docs/compare-light.svg" width="820" alt="Size left. JPEG photos: ZIP, RAR and 7-Zip 99%, ZPAQ 96%, JPEG XL 80%, packJPG 77%, Fotarka 77%, Fotarka with its smallest setting 72%, paq8px 71%. Uncompressed RAW photos: ZIP 80%, 7-Zip 66%, RAR 63%, ZPAQ 55%, Fotarka 50%. Phone videos: others 100%, Fotarka 91%. PNG: others 99%, Fotarka 57%. TIFF: ZIP 47%, RAR 41%, 7-Zip 40%, ZPAQ 31%, Fotarka 23%">
</picture>

Fotarka is made for archives that you still use every day. For JPEG photos, one program makes smaller files: paq8px, but it takes minutes per photo.
The option **Smallest files for JPEG photos** comes close to it and is about 20 times as fast. [How this was measured](docs/savings.md#compared-with-other-programs)

### How fast it is

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/speed-dark.svg">
  <img src="docs/speed-light.svg" width="820" alt="Megabytes per second. Packing RAW photos: ZIP 26, 7-Zip 4.8, ZPAQ 2.7, Fotarka 74, Fotarka with a graphics card 269. Restoring them: 142, 95, 2.7, 122 and 331. Packing JPEG photos: ZIP 28, 7-Zip 16, ZPAQ 1.2, Fotarka 27. Restoring them: ZIP 540, 7-Zip 727, ZPAQ 1.4, Fotarka 45">
</picture>

Fotarka's packing times include testing every file before it is saved. The other programs were not asked to test theirs. ZIP and 7-Zip restore JPEG photos much faster because they store them almost unchanged. [How this was measured](docs/savings.md#speed-compared-with-other-programs)

With a graphics card, RAW photos and R3D and ProRes videos are packed much faster still. This is [off until you switch it on](docs/guide.md#graphics-card):

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/card-dark.svg">
  <img src="docs/card-light.svg" width="820" alt="Packing 27 Hasselblad photos of 100 MP: processor only 78 seconds, Radeon 780M 49, RTX 5070 Laptop 10.8. Restoring them: 45 seconds, or 13.2 and 5.4 for files that the card packed. Packing 62 Sony photos of 24 MP: 41.5, 22 and 7.0 seconds. Restoring them: 23.4, 9.0 and 3.7 seconds. Packing an R3D video of 3.5 GB: 200 seconds with the usual method, 49.9 with the faster method on the processor, 28.9 with the RTX 5070. Restoring it: 101 or 17.4. Packing a ProRes 4444 video of 3.1 GB: 233, 47 and 37.3 seconds. Restoring it: 121 or 21.1">
</picture>

### Good to know

Some files, such as HEIC and AV1, are already compressed so well that they hardly get any smaller. Fotarka leaves those as they are.
Since version 1.6, Fotarka also has methods for the compressed RAW formats Canon CR3, Fujifilm RAF, Panasonic RW2, OM System ORF and Pentax PEF. So far, they have only been tested with generated files, not with real photos. Every file is still
restored and compared before it is saved, but how much space these methods save has not been measured yet.

See [all measurements](docs/savings.md), made with about 1,300 files, including RAW photos from 289 cameras.

## Features

- 📦 **Lossless:** every packed file is tested before it is saved, and originals are never changed or overwritten.
- 🗂️ **Whole folders in one file:** keeps files together that belong together, such as the `.dra` archive of a DaVinci Resolve project, and restores exactly the same folder. You can view the photos, see how large everything is, drag files out, add files later and delete parts. [More](docs/guide.md#whole-folders-in-one-file)
- 🎬 **Faster R3D and ProRes:** an option that packs and restores these videos 3 to 5 times as fast on any computer. It is off by default. [More](docs/guide.md#faster-r3d-and-prores)
- ⚡ **Graphics card support:** packs RAW photos up to 7 times as fast, and R3D and ProRes videos about 6 times as fast. Checking and restoring are faster too, and several cards can work together. It is off by default. [More](docs/guide.md#graphics-card)
- 🔎 **Search all archives:** finds a file by its name or date, even when the drive with the archive is not connected. [More](docs/guide.md#search-all-archives)
- 🖼️ **Opens like a photo:** double-click a `.fka` file to view it, and use the arrow keys to go through the folder. Explorer shows thumbnails.
- 🎞️ **Works with other programs:** drag packed files onto Lightroom, Photoshop and other programs. There is also a plug-in for Lightroom Classic. It has been tested with JPEG, TIFF and PNG files, but not yet with RAW photos.
- 👁️ **Shows how it works:** for every kind of file, the prediction view shows, at real speed, what was predicted and what is left to store. [More](docs/guide.md#the-prediction-view)
- 🩹 **Repairable:** the repair data in every file can fix small damage caused by a failing disk or a bad copy.
- 💾 **Careful backups:** copies your archive to a server or drive. Every copy is read back and compared, and nothing is deleted.
- 📷 **Receives from your camera:** cameras with FTP over Wi-Fi, such as the Sony A7 III, send each photo to the computer as you take it. Fotarka checks it, packs it, and can copy it to your server. ([guide](docs/guide.md#receive-from-a-camera))
- 📱 **Receives from iPhone and iPad (experiment):** gets photos and videos directly over your own network, encrypted, and sends less data by packing on the phone. You choose or make the folder on the phone, and the computer can also copy everything to your server. The app isn't in the App Store yet. [More](docs/guide.md#receive-from-an-iphone-or-ipad)
- 🧹 **Frees up space:** moves originals to the Recycle Bin, but only after testing that they can be restored exactly.
- 📊 **Shows what you save:** by camera, file type and month. It also shows which files in a folder are not packed yet.
- ⌨️ **Command line:** the `fka` command does the same work in scripts.
- 🔒 **Private:** no account, no ads and no telemetry. Fotarka never goes online, and it only listens on your own network when you receive files from a phone.

## Install

You need 64-bit Windows 10 or 11. For Ubuntu and Debian, there is [a beta](#linux-beta).

1. Download `Fotarka-Setup-1.21.0.exe` from the [latest release](https://github.com/fotarka-app/fotarka/releases/latest).
2. Run it. The installer is not signed, so Windows may warn you about an unknown publisher. If it does, choose "More info", then "Run anyway".
3. Choose what you want: opening `.fka` files with a double-click, dragging them into other programs, a desktop icon, or `fka` on the command line.
4. The first time you open Fotarka, a short setup asks where packed files should go, what to pack, and what to set up in Windows.

The SHA-256 checksum of the installer is in the release notes. If Fotarka is already installed, the installer asks whether to update it or to install the new version separately. An update keeps your options.
If you have two versions, you can choose [which one Windows uses](docs/guide.md#several-versions).

> [!NOTE]
> **Fotarka no longer uses scheduled tasks.** Microsoft Defender blocked versions before 1.18.0 when they were used for scheduled tasks. You can still save tasks and start them yourself. [More about it](docs/guide.md#scheduled-work)

### Linux (beta)

This needs Ubuntu 24.04 or later, or Debian 13 or later, and a 64-bit Intel or AMD processor. So far, the window has only been tested on Ubuntu 26.04, so please keep another copy of your photos.

1. Download `fotarka_1.18.0-3_amd64.deb` from the [Linux beta](https://github.com/fotarka-app/fotarka/releases/tag/v1.18.0-linux-beta).
2. Open a terminal in the folder where you saved it, and run `sudo apt install ./fotarka_1.18.0-3_amd64.deb`

On Ubuntu 24.04, this beta refuses files that you drop on its window, so add them with the buttons. You will find Fotarka in the app menu, and `fka` on the command line. [What is different on Linux](docs/guide.md#linux)

## Quick start

1. Start Fotarka and drop photos, videos or folders onto the window.
2. Click **Compress**. The `.fka` files are saved next to the originals, or in the folder you choose under "Save in".
3. Double-click a `.fka` file to view it. To get the original file back, add the `.fka` file to the list and click **Restore**. The original is saved next to it, or in the folder under "Save in".

Compressing, restoring, checking, repairing and backing up work right away. You need to switch on these features, in the first setup or later:

| Feature | Where you switch it on |
|---|---|
| Opening with a double-click, thumbnails, and the right-click menu in Explorer | The first setup, or **Options...** |
| Dragging `.fka` files from Explorer into other programs | The first setup, or **Options...** > Other programs |
| The Lightroom Classic plug-in | **Tools > Lightroom plug-in** |
| The `fka` command in every folder | The installer, or **Tools > Versions and Windows** |

Not sure whether it works with your camera? **Tools > Test with your own photos** packs copies of your photos, restores them and compares every byte. Your own files are only read, never changed.

On the command line:

```powershell
fka pack -o E:\Archive D:\Photos       # compress a folder
fka check E:\Archive                   # test the archive
fka unpack -o D:\Restored E:\Archive   # restore the exact files
fka archive -o E:\Archive "D:\My film.dra"   # put a whole folder in one file
fka join E:\Trip.fka D:\Photos\Trip          # combine single .fka files into one archive, without packing them again
fka add "E:\Archive\My film.dra.fka" D:\Music   # add more to an archive
```

## Backups

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/backup-dark.png">
  <img src="docs/backup-light.png" width="820" alt="The backup window: one file is missing from the backup, one is damaged there, and one exists only in the backup">
</picture>

Fotarka compares your archive with a copy on a server, a network drive or another disk. It shows which files are missing or damaged. If two copies of a file differ, it tells you which one is good, if it can.
[How it keeps your files safe](docs/guide.md#backup-to-a-server-or-drive)

## Supported files

| Kind | Files |
|---|---|
| **RAW photos** | ARW, NEF, CR2, RAF, DNG, PEF, ORF, RW2, SRW, 3FR, IIQ, X3F and others |
| **Pictures** | JPEG, PNG, GIF, TIFF, BMP, TGA, PPM, DPX, EXR, FITS and others |
| **Videos** | H.264, H.265, ProRes, ProRes RAW, HAP, RED R3D, Motion JPEG, SER and uncompressed video, in MOV, MP4, MKV, AVI, MTS, MXF and other containers |

Other photo and video files are accepted too, and [archives of whole folders](docs/guide.md#whole-folders-in-one-file) can contain files of any kind. BRAW, CRM, NEV and MLV videos have not been tested with real files yet. A file that would not get at least 3% smaller is left as it is, or copied unchanged if [you switch that on](docs/guide.md#compress-and-restore).

## Questions

<details>
<summary><b>Is it really lossless?</b></summary>

Yes. You get the complete file back, including the date and camera settings stored in it. Fotarka compares it with the original before the `.fka` file is saved. For the [measurements](docs/savings.md), every packed file was
restored and compared, and all of them were identical. Fotarka is still new, so keep another backup of your originals until you have used it for a while.
</details>

<details>
<summary><b>What if Fotarka disappears one day?</b></summary>

Only Fotarka can open `.fka` files, so keep a copy of the installer with your archive. It needs no internet connection and no account. The source code is free, so anyone can build the program again.
</details>

<details>
<summary><b>Can it use my graphics card?</b></summary>

Yes, for R3D and ProRes videos, and for uncompressed or losslessly compressed RAW photos from most cameras. Switch it on in **Options > Processor and disk**. The card needs a driver that supports Vulkan 1.1. Graphics that are built into the processor work too.
To open photos packed this way, you need Fotarka 1.12 or newer. For videos, you need 1.15 or newer. You don't need a graphics card to open them. JPEG photos, other videos and all other files are still packed by the processor. [Measurements](docs/savings.md#with-the-graphics-card)
</details>

<details>
<summary><b>Can I delete my originals?</b></summary>

That is up to you. **Tools > Free up space** first tests that every original can be restored exactly, and then moves the originals to the Recycle Bin. Keep at least one other copy of photos that you can't replace.
</details>

<details>
<summary><b>Can Lightroom open <code>.fka</code> files?</b></summary>

Not directly. You can drag them onto Lightroom, and Fotarka restores them first. You can also use the [Lightroom Classic plug-in](docs/guide.md#lightroom-classic).
</details>

<details>
<summary><b>Why don't my photos get smaller?</b></summary>

Many cameras already compress their photos. If yours lets you choose between uncompressed and compressed RAW, Fotarka saves the most space with uncompressed files. HEIC photos and most videos can hardly be made any smaller.
</details>

<details>
<summary><b>Does it work on macOS or Linux?</b></summary>

There is [a beta for Ubuntu and Debian](#linux-beta), in which [a few things are missing](docs/guide.md#linux). There is no version for macOS to download yet, but you can [build the app and the command-line program](docs/building.md#macos).
</details>

<details>
<summary><b>Can I still open my <code>.arwz</code> files from ARW Packer?</b></summary>

Yes, they work as before. See [Coming from ARW Packer](docs/guide.md#coming-from-arw-packer).
</details>

## Documentation

| | |
|---|---|
| [Guide](docs/guide.md) | Everything the program can do, how to use the command line, and where files are stored |
| [What it saves](docs/savings.md) | Measurements by file type and camera brand |
| [Building](docs/building.md) | How to build the program and run the tests, and how the source code is organized |
| [Test report](docs/testing.md) | How the stability of version 1.17.2 was tested, what was found, and what was not tested |
| [Releases](https://github.com/fotarka-app/fotarka/releases) | What is new in each version |

## Help and contributing

Did you find a problem, or a camera whose files don't get smaller? [Open an issue](https://github.com/fotarka-app/fotarka/issues/new/choose) and mention the file type, the camera and the message you saw.
Please don't attach private photos. The text from "Copy the result" in **Test with your own photos** is very helpful, and it contains no file or folder names.

Code contributions are welcome too. [Building](docs/building.md) explains how to get started. You don't need any photos of your own to run the tests.

## License

Copyright (C) 2026 the Fotarka authors.

Fotarka is free software: you can redistribute it and modify it under the terms of the [GNU General Public License, version 3](LICENSE), as published by the Free Software Foundation. It comes without any warranty.

The methods for compressed RAW photos from Canon, Fujifilm, Panasonic, Olympus and Pentax cameras follow what [LibRaw](https://www.libraw.org) and [rawspeed](https://github.com/darktable-org/rawspeed) (both LGPL 2.1) show about these formats.
The method for PNG files from newer programs follows [zlib-ng](https://github.com/zlib-ng/zlib-ng) (zlib license).
The method for ProRes RAW builds on what the [FFmpeg](https://ffmpeg.org) decoder (LGPL 2.1 or later, by Paul B Mahol and Lynne) shows about this format.

The installer also contains Python, Tcl/Tk, Pillow, parts of PyInstaller and the Rust standard library, each under its own license. The license texts are in the `licenses` folder of the installed program.
RAW photos used for the measurements came from [raw.pixls.us](https://raw.pixls.us). Thank you to everyone who shares them.
