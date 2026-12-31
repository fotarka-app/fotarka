# What it saves

Measured in December 2026 with version 1.2.0 on about 1,300 files: 380 RAW photos of 289 cameras from [raw.pixls.us](https://raw.pixls.us),
499 photos and videos from one person's phones and cameras, and pictures and videos made from real camera files and
[public test clips](https://media.xiph.org/video/derf/). Every file that was packed was restored and compared: all were identical.

The tables below are from that version. Version 1.6.0 has better methods for PNG, small files and H.265 videos of Nikon Z cameras (see [below](#new-in-version-160)), and first methods for compressed RAW photos of
Canon CR3, Fujifilm RAF, Panasonic RW2, OM System ORF and Pentax PEF. Those could only be tested with generated files so far, so their old numbers are still here.

"Size left" is what remains: 45% means that a 50 MB photo becomes 22 MB. It includes the repair data. "Mostly" leaves out the best and the worst files.

## RAW photos

| Files | Size left, mostly | Typical | Files tested |
|---|---|---|---|
| Sony ARW, uncompressed | 30 to 53% | 45% | 9 cameras, and over 2,000 photos of one person |
| Sony ARW, compressed | 63 to 88% | 72% | 19 |
| Sony ARW, lossless compressed | 77 to 92% | 90% | 4 |
| Nikon NEF, uncompressed | 48 to 64% | 56% | 8 |
| Nikon NEF, lossless compressed | 73 to 81% | 76% | 8 |
| Nikon NEF, lossy compressed or high efficiency | 82 to 100% | 90% | 15 |
| Canon CR2 | 71 to 94% | 81% | 13 |
| Canon CR2, sRAW and mRAW | 92 to 100% | 94% | 16 |
| Canon CR3 | left as they are, with rare exceptions | 100% | 27 |
| Fujifilm RAF, uncompressed | 49 to 89% | 52% | 9 |
| Fujifilm RAF, compressed (lossless or lossy) | left as they are | 100% | 22 |
| Panasonic RW2 | 93 to 100% | 100% | 14 |
| Olympus and OM System ORF, ORI | 81 to 100%; OM System is left as it is | 100% | 16 |
| Pentax PEF | 85 to 97% | 94% | 12 |
| Samsung SRW | 73 to 100% | 100% | 11 |
| Hasselblad 3FR, uncompressed (X2D II 100C) | 32 to 61% | 53% | 9 photos of one person |
| Hasselblad, Phase One, Leaf (3FR, FFF, IIQ, MOS), already compressed | 81 to 100%: most are left as they are | 100% | 19 |
| DNG of phones | 25 to 87%: uncompressed ones about 35%, others about 85% | 40% | 26 |
| DNG of drones, action, 360° and cinema cameras | 31 to 76% | 38% | 15 |
| DNG of Leica | 47 to 85% | 64% | 15 |
| DNG of Pentax and Ricoh | 47 to 81% | 77% | 12 |
| DNG made by Lightroom Classic (one person's Sony photos), already compressed | 89 to 92% | 90% | 30 |

## Pictures and videos

| Files | Size left, mostly | Typical | Files tested |
|---|---|---|---|
| JPEG | 66 to 82% | 78% | 291, straight from cameras and phones |
| JPEG, progressive | 80 to 90% | 88% | 16 |
| PNG | 35 to 79% | 65% | 96 |
| TIFF, BMP, TGA, PPM without compression | 17 to 36% | 28% | 16 pictures, 4 formats |
| TIFF with LZW, with ZIP | 23 to 43%, 38 to 56% | 36%, 49% | 16 each |
| DPX, EXR | 12 to 31% | 21%, 28% | 16 each |
| GIF | 47 to 88%; some small ones are left as they are | 64% | 34 |
| HEIC, WebP, AVIF, JPEG 2000 | mostly left as they are | 100% | 124 |
| H.264 videos of phones and others (MOV, MP4) | 86 to 96% | 93% | 62 |
| H.265 videos of phones (MOV, MP4) | 92 to 95% | 93% | 22 |
| H.264 and H.265 with very high quality settings | left as they are | 100% | 8 (made with ffmpeg) |
| Apple ProRes: Proxy, LT, 422, HQ, 4444 | 56 to 84% | 68, 75, 78, 82, 82% | 4 clips each (made with ffmpeg) |
| Apple ProRes RAW (measured with version 1.5.0) | | 63% | 1 clip of a DJI camera, 8K |
| Motion JPEG (AVI) | 74 to 84% | 76% | 4 clips |
| Video without compression (AVI, MOV) | 25 to 54% | 28% | 4 clips, 2 formats |
| CineForm, DNxHR | 84 to 87%, 92 to 96% | 84%, 95% | 4 clips each |
| VP9 | left as they are | 100% | 4 clips |

## Compared with other programs

Measured in December 2026 with version 1.6.0. Every number is the average size left. Lower is better, and the best one is bold. Version 1.13.0 still makes files of the same size: checked with 44 files: Hasselblad 3FR, Sony ARW, DNG, JPEG, PNG and TIFF.

| Program | JPEG photos (24) | RAW without compression, Hasselblad 3FR (3) | Phone videos (8) | PNG (6) | TIFF without compression (6) |
|---|---|---|---|---|---|
| ZIP (7-Zip 26.06, `-mx9`) | 99.0% | 79.8% | 99.7% | 99.4% | 46.7% |
| Zstandard 1.6.0 (`--ultra -22 --long=27`) | 98.9% | 77.3% | 99.6% | 99.2% | 43.6% |
| Brotli (`-q 11 -w 24`) | 98.8% | 68.0% | 99.7% | 99.5% | 40.3% |
| 7-Zip 26.06 (LZMA2, `-mx9`, 256 MB) | 99.0% | 65.5% | 99.7% | 99.2% | 39.7% |
| RAR (WinRAR 7.13, `-m5 -md256m`) | 99.2% | 62.6% | 99.8% | 99.5% | 41.3% |
| ZPAQ 7.15 (`-m5`) | 96.3% | 54.8% | 99.6% | 98.5% | 31.3% |
| JPEG XL (`-j 1 -e 9`) | 79.9% | | | not the same file ¹ | |
| packJPG | 77.3% | | | | |
| **Fotarka 1.6.0** | 77.2% | **50.4%** | **91.0%** | **56.8%** | **23.2%** |
| **Fotarka 1.6.0, smallest files for JPEG** | 72.4% | | | | |
| paq8px 218 (`-7`) | **70.5%** | not tested ² | not tested ² | not tested ² | not tested ² |

¹ JPEG XL keeps the pixels of a PNG, but can't give back the same PNG file. Its files were 62.2% of the total size of these six.
² Too slow for files of this size: about 0.01 MB per second for JPEG. ZPAQ made about 0.3 MB per second, Fotarka with 4 threads 2.4 with JPEG photos, and 0.2 with the smallest setting. Restoring takes paq8px just as long.

- These are few files, from one person and a handful of devices. The PNG and TIFF files are photos that were saved in these formats. The large tables here have many more cameras, but only for Fotarka.
- Fotarka was measured without repair data, because the others have none. With it, its files are about 1.6% larger.
- Not compared here: the RAW photos of other brands, because no samples could be had for this measurement.


## Speed, compared with other programs

Measured in December 2026 with version 1.13.0, a Ryzen 7 7840HS with 16 threads and an NVIDIA GeForce RTX 5070 Laptop. "Size left" is of the whole set, and speeds are megabytes of originals per second.

| Program | RAW: pack | RAW: restore | RAW: size left | JPEG: pack | JPEG: restore | JPEG: size left |
|---|---|---|---|---|---|---|
| ZIP (7-Zip, `-mx9`) | 26 | 142 | 74.9% | 28 | 540 | 99.8% |
| 7-Zip (LZMA2, `-mx9`) | 4.8 | 95 | 61.7% | 16 | **727** | 99.8% |
| Zstandard (`--ultra -22 --long=27`) | 1.5 | **380** | 72.4% | | | |
| ZPAQ (`-m5`, 16 threads) | 2.7 | 2.7 | 53.3% | 1.2 | 1.4 | 98.3% |
| **Fotarka 1.13.0** | 74 | 122 | **51.6%** | 27 | 45 | **88.2%** |
| **Fotarka 1.13.0, graphics card** | **269** | 331 | 52.3% | | | |

- The RAW photos are 12 uncompressed ARW of one Sony A7 III (592 MB), the JPEG photos 27 of phones and cameras (356 MB). These are other files than in the comparison of sizes above.
- Fotarka restores and compares every photo while it packs, and adds repair data. The other programs were not asked to test their files, and add none. Its files here include that repair data, about 1.6%.
- Each time is the better of two runs, from start to end of the program and with writing to a fast SSD. Programs that needed more than 40 seconds ran once. The originals were in memory already.
- These settings are the strongest of each program. With weaker ones, the others are faster and their files larger.
- The graphics card doesn't pack JPEG photos. RAR, JPEG XL, packJPG and paq8px were not on this computer, so they are not in this table.

## With the graphics card

Measured in December 2026 with version 1.13.0, a Ryzen 7 7840HS with 16 threads and an NVIDIA GeForce RTX 5070 Laptop. All times are for the whole batch with repair data, and every file was compared with its original.

| | 27 photos of 100 MP, Hasselblad 3FR (5.7 GB) | 62 photos of 24 MP, Sony A7 III, uncompressed ARW (3.1 GB) |
|---|---|---|
| Pack, processor only | 78 s | 41.5 s |
| Pack, GeForce RTX 5070 Laptop | **10.8 s** (7.2 times as fast) | **7.0 s** (5.9 times as fast) |
| Pack, Radeon 780M, part of the processor | 49 s | 22 s |
| Restore the usual files, processor only | 45 s | 23.4 s |
| Restore the new files, processor only | 13.2 s | 9.0 s |
| Restore the new files, GeForce RTX 5070 Laptop | **5.4 s** (8.4 times as fast) | **3.7 s** (6.3 times as fast) |
| Size left, processor | 51.1% | 51.6% |
| Size left, graphics card | 51.6% | 52.2% |

- "Restore" is the check, which restores everything in memory: how fast a disk writes makes no difference here.
- Restoring is faster on every computer, because the new method also suits the processor better. "Restore the new files, processor only" shows that: the card has no part in it.
- The Hasselblad photos are nine photos of one person, three times each. All photos are real ones.
- Version 1.12.1 took 10.5 seconds for the Sony photos with the card, and 45.7 without it; version 1.12.0 took 14.4 for the Hasselblad photos, and 83 without. The files are exactly the same.
- For losslessly compressed RAW photos the difference is smaller: 11 generated DNG files of 24 MP took 2.9 seconds instead of 10.4 with version 1.12.0. They were 4% larger than with the processor.
- One photo of 100 MP takes 1.2 seconds instead of 3.6 (version 1.12.0). With one photo of 24 MP there is no difference.
- The card needs about 1.4 GB of its own memory for each photo of 100 MP, and works on up to three at once. Fotarka needs up to 7.5 GB of the computer's memory with photos of 100 MP, and 3.5 GB with 24 MP. If less is free, it works on fewer at once.

### R3D and ProRes videos

Measured in December 2026 with versions 1.15.0 and 1.16.0 on the same computer. Times are for one clip, from start to end of the program and with writing to a fast SSD; all were restored and compared with the original. Without repair data in both cases, which would add about 1.6%.

| | R3D of a V-RAPTOR, 8K, 3.5 GB | ProRes 4444 of a cinema camera, 3.1 GB | The first 0.7 GB of the R3D | ProRes HQ, 4K, 82 MB | ProRes 422, HD, 28 MB |
|---|---|---|---|---|---|
| Pack, usual method | 200 s | 233 s | 41.4 s | 10.9 s | 8.1 s |
| Pack, faster method, processor only | **49.9 s** (4.0 times as fast) | **47.0 s** (5.0 times as fast) | **12.1 s** | **2.9 s** | **2.5 s** |
| Pack, Radeon 780M, part of the processor | | | 11.9 s | | |
| Pack, GeForce RTX 5070 Laptop | **28.9 s** (6.9 times as fast) | **37.3 s** (6.2 times as fast) | **8.6 s** | **2.4 s** | **2.0 s** |
| Pack, both cards | | 35.8 s | 8.1 s | | |
| Restore, usual method | 101 s | 121 s | 21.3 s | 6.0 s | 4.0 s |
| Restore, faster method | **17.4 s** | **21.1 s** | **4.1 s** | **1.2 s** | **1.0 s** |
| Size left, usual method | **82.9%** | 84.9% | **83.1%** | **86.7%** | **80.7%** |
| Size left, faster method | 84.4% | **82.0%** | 84.5% | 88.0% | 82.7% |

- Most of the gain comes from the method, which also suits the processor better: the card itself adds about 1.3 to 1.7 times on top with long clips, and little with short ones. The processor takes the frames apart, checks everything and saves it.
- The faster method is only used when you switch it on, or the graphics card. Files that were packed with and without the card differ by a few hundredths of a percent in size.
- The card has no part in restoring these videos. It is as fast on a computer without one.
- The two short clips were made with ffmpeg, the others are of real cameras. These are few clips: others may differ. R3D of a KOMODO was not measured again.
- Fotarka used up to 15.5 GB of the computer's memory while it packed the 8K clip with the card, 8.8 GB without it, and 5.5 GB to restore it. It never plans with more than half of what is free: if there is less, it works on fewer parts at once, and is slower.

## New in version 1.6.0

| Files | Before | Version 1.6.0 |
|---|---|---|
| PNG of Windows 11 (made pictures) | 59% | 51% |
| PNG of programs with zlib-ng, fastest setting (made pictures) | 80% | 36% |
| H.265 of Nikon Z cameras (3 [clips from Nikon](https://www.nikonusa.com/content/Zcinema-raw-file-downloads), 100 to 490 MB) | 100%, left as they are | 95.4% |
| RED R3D of a KOMODO and of a Nikon ZR (one clip each, the first 600 MB) | | 95% |
| 526 very different test files of [FFmpeg](https://fate-suite.ffmpeg.org/), together in one archive | | 59.5% (7-Zip: 60.7%) |

All of these were restored and compared too: they were identical.

## Older measurements

Not measured again this time, so these numbers are from fewer files of earlier versions: RED R3D of KOMODO and V-RAPTOR about 80 to 83% (two clips), of older
cameras about 88 to 100%; HAP videos about 32 to 56%, and 1 to 18% where much of the picture stands still; ProRes 4444 with still parts, as in animations, about 0.1 to 17%.
DV, PSD, DDS, ICO, Radiance HDR and others are packed with a general method: it depends on the file. H.264 and H.265 with 4:4:4 colours and AV1 are left as they are.

## Measure your own files

- **Tools > Test with your own photos** packs copies, restores them, compares every byte, and shows the result per camera.
- **Tools > Estimate the savings** packs a few files of every kind from the list. For a whole folder, use **Tools > What isn't packed yet** and then "Measure the savings".

"Copy the result" in the first one gives a text without names of files or folders. You are welcome to post it in an [issue](https://github.com/fotarka-app/fotarka/issues), above all for a camera that is not here.
