# What it saves

These measurements were made in December 2026 with version 1.2.0 on about 1,300 files: 380 RAW photos from 289 cameras, taken from [raw.pixls.us](https://raw.pixls.us),
499 photos and videos from one person's phones and cameras, and pictures and videos made from real camera files and
[public test clips](https://media.xiph.org/video/derf/). Every packed file was restored and compared, and all of them were identical.

The first two tables below are from that version. Version 1.6.0 introduced better methods for PNG files, small files and H.265 videos from Nikon Z cameras (see [below](#new-in-version-160)). It also introduced the first methods for the compressed RAW formats
Canon CR3, Fujifilm RAF, Panasonic RW2, OM System ORF and Pentax PEF. So far, those methods have only been tested with generated files, so the table still shows the old numbers for these formats.

"Size left" is the size of the packed file compared with the original: 45% means that a 50 MB photo becomes about 22 MB. It includes the repair data. "Usual range" leaves out the best and the worst files.

## RAW photos

| Files | Size left, usual range | Typical | Files tested |
|---|---|---|---|
| Sony ARW, uncompressed | 30 to 53% | 45% | 9 cameras, and over 2,000 photos from one person |
| Sony ARW, compressed | 63 to 88% | 72% | 19 |
| Sony ARW, losslessly compressed | 77 to 92% | 90% | 4 |
| Nikon NEF, uncompressed | 48 to 64% | 56% | 8 |
| Nikon NEF, losslessly compressed | 73 to 81% | 76% | 8 |
| Nikon NEF, lossy compression or High Efficiency | 82 to 100% | 90% | 15 |
| Canon CR2 | 71 to 94% | 81% | 13 |
| Canon CR2, sRAW and mRAW | 92 to 100% | 94% | 16 |
| Canon CR3 | left as they are, with rare exceptions | 100% | 27 |
| Fujifilm RAF, uncompressed | 49 to 89% | 52% | 9 |
| Fujifilm RAF, compressed (lossless or lossy) | left as they are | 100% | 22 |
| Panasonic RW2 | 93 to 100% | 100% | 14 |
| Olympus and OM System ORF, ORI | 81 to 100%; OM System files are left as they are | 100% | 16 |
| Pentax PEF | 85 to 97% | 94% | 12 |
| Samsung SRW | 73 to 100% | 100% | 11 |
| Hasselblad 3FR, uncompressed (X2D II 100C) | 32 to 61% | 53% | 9 photos from one person |
| Hasselblad, Phase One, Leaf (3FR, FFF, IIQ, MOS), already compressed | 81 to 100%; most are left as they are | 100% | 19 |
| DNG from phones | 25 to 87%; uncompressed files about 35%, others about 85% | 40% | 26 |
| DNG from drones and action, 360° and cinema cameras | 31 to 76% | 38% | 15 |
| DNG from Leica cameras | 47 to 85% | 64% | 15 |
| DNG from Pentax and Ricoh cameras | 47 to 81% | 77% | 12 |
| DNG made by Lightroom Classic (one person's Sony photos), already compressed | 89 to 92% | 90% | 30 |

## Pictures and videos

| Files | Size left, usual range | Typical | Files tested |
|---|---|---|---|
| JPEG | 66 to 82% | 78% | 291, straight from cameras and phones |
| JPEG, progressive | 80 to 90% | 88% | 16 |
| PNG | 35 to 79% | 65% | 96 |
| TIFF, BMP, TGA, PPM, uncompressed | 17 to 36% | 28% | 16 pictures, 4 formats |
| TIFF with LZW, TIFF with ZIP | 23 to 43%, 38 to 56% | 36%, 49% | 16 each |
| DPX, EXR | 12 to 31% | 21%, 28% | 16 each |
| GIF | 47 to 88%; some small files are left as they are | 64% | 34 |
| HEIC, WebP, AVIF, JPEG 2000 | mostly left as they are | 100% | 124 |
| H.264 videos from phones and other devices (MOV, MP4) | 86 to 96% | 93% | 62 |
| H.264 videos from a Sony camera (XAVC, MXF), measured with version 1.18.0 | 91 to 95% | 94% | 7 clips from one person |
| H.265 videos from phones (MOV, MP4) | 92 to 95% | 93% | 22 |
| H.264 and H.265 with very high quality settings | left as they are | 100% | 8 (made with ffmpeg) |
| Apple ProRes: Proxy, LT, 422, HQ, 4444 | 56 to 84% | 68, 75, 78, 82, 82% | 4 clips each (made with ffmpeg) |
| Apple ProRes RAW (measured with version 1.5.0) | | 63% | 1 clip from a DJI camera, 8K |
| Motion JPEG (AVI) | 74 to 84% | 76% | 4 clips |
| Uncompressed video (AVI, MOV) | 25 to 54% | 28% | 4 clips, 2 formats |
| CineForm, DNxHR | 84 to 87%, 92 to 96% | 84%, 95% | 4 clips each |
| VP9 | left as they are | 100% | 4 clips |

## Compared with other programs

These measurements were made in December 2026 with version 1.6.0. Every number is the average size left. Lower is better, and the best result in each column is bold. Version 1.13.0 still makes files of the same size. This was checked with 44 Hasselblad 3FR, Sony ARW, DNG, JPEG, PNG and TIFF files.

| Program | JPEG photos (24) | Uncompressed RAW, Hasselblad 3FR (3) | Phone videos (8) | PNG (6) | Uncompressed TIFF (6) |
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

¹ JPEG XL keeps the pixels of a PNG file, but it can't restore the same PNG file. Its files were 62.2% of the total size of these six.

² paq8px is too slow for files of this size: it packs about 0.01 MB of JPEG photos per second. ZPAQ reached about 0.3 MB per second. Fotarka with 4 threads reached 2.4 MB per second with JPEG photos, and 0.2 with the smallest setting. Restoring with paq8px takes just as long as packing.

- This is a small number of files, from one person and a handful of devices. The PNG and TIFF files are photos that were saved in these formats. The large tables above cover many more cameras, but only for Fotarka.
- Fotarka was measured without repair data, because the other programs don't add any. With repair data, its files are about 1.8% larger.
- RAW photos from other brands were not compared, because no samples were available for this measurement.

## Speed, compared with other programs

These measurements were made in December 2026 with version 1.13.0, on a Ryzen 7 7840HS with 16 threads and an NVIDIA GeForce RTX 5070 Laptop. "Size left" is for the whole set, and speeds are in megabytes of originals per second.

| Program | RAW: pack | RAW: restore | RAW: size left | JPEG: pack | JPEG: restore | JPEG: size left |
|---|---|---|---|---|---|---|
| ZIP (7-Zip, `-mx9`) | 26 | 142 | 74.9% | 28 | 540 | 99.8% |
| 7-Zip (LZMA2, `-mx9`) | 4.8 | 95 | 61.7% | 16 | **727** | 99.8% |
| Zstandard (`--ultra -22 --long=27`) | 1.5 | **380** | 72.4% | | | |
| ZPAQ (`-m5`, 16 threads) | 2.7 | 2.7 | 53.3% | 1.2 | 1.4 | 98.3% |
| **Fotarka 1.13.0** | 74 | 122 | **51.6%** | 27 | 45 | **88.2%** |
| **Fotarka 1.13.0, graphics card** | **269** | 331 | 52.3% | | | |

- The RAW photos are 12 uncompressed ARW files from one Sony A7 III (592 MB). The JPEG photos are 27 files from phones and cameras (356 MB). These are not the same files as in the size comparison above.
- Fotarka restores and compares every photo while it packs, and it adds repair data. The other programs were not asked to test their files, and they don't add repair data. The sizes for Fotarka include this data, which is about 1.6%.
- Each time is the better of two runs. It covers the whole run of the program, including writing to a fast SSD. Programs that took more than 40 seconds were run only once. The originals were already in memory.
- Each program was used with its strongest settings. With weaker settings, the other programs are faster, but their files are larger.
- The graphics card doesn't pack JPEG photos. RAR, JPEG XL, packJPG and paq8px were not installed on this computer, so they are not in this table.

## With the graphics card

These measurements were made in December 2026 with version 1.13.0, on a Ryzen 7 7840HS with 16 threads and an NVIDIA GeForce RTX 5070 Laptop. All times are for the whole batch with repair data, and every file was compared with its original.

| | 27 photos of 100 MP, Hasselblad 3FR (5.7 GB) | 62 photos of 24 MP, Sony A7 III, uncompressed ARW (3.1 GB) |
|---|---|---|
| Pack, processor only | 78 s | 41.5 s |
| Pack, GeForce RTX 5070 Laptop | **10.8 s** (7.2 times as fast) | **7.0 s** (5.9 times as fast) |
| Pack, Radeon 780M, built into the processor | 49 s | 22 s |
| Restore files packed by the processor, processor only | 45 s | 23.4 s |
| Restore files packed by the card, processor only | 13.2 s | 9.0 s |
| Restore files packed by the card, GeForce RTX 5070 Laptop | **5.4 s** (8.4 times as fast) | **3.7 s** (6.3 times as fast) |
| Size left, processor | 51.1% | 51.6% |
| Size left, graphics card | 51.6% | 52.2% |

- "Restore" is the time for "Check integrity", which restores everything in memory. The writing speed of the disk makes no difference here.
- Restoring is faster on every computer, because the new method also suits the processor better. The row "Restore files packed by the card, processor only" shows this: the card plays no part in it.
- The Hasselblad photos are nine photos from one person, used three times each. All photos are real.
- Version 1.12.1 took 10.5 seconds for the Sony photos with the card, and 45.7 without it. Version 1.12.0 took 14.4 seconds for the Hasselblad photos with the card, and 83 without it. The files are exactly the same.
- For losslessly compressed RAW photos, the difference is smaller: with version 1.12.0, 11 generated DNG files of 24 MP took 2.9 seconds instead of 10.4. They were 4% larger than with the processor.
- A single photo of 100 MP takes 1.2 seconds instead of 3.6 (version 1.12.0). For a single photo of 24 MP, there is no difference.
- The card needs about 1.4 GB of its own memory for each photo of 100 MP, and it works on up to three photos at once. Fotarka needs up to 7.5 GB of the computer's memory with photos of 100 MP, and 3.5 GB with photos of 24 MP. If less memory is free, it works on fewer photos at once.

### R3D and ProRes videos

These measurements were made in December 2026 with versions 1.15.0 and 1.16.0 on the same computer. Times are for one clip and cover the whole run of the program, including writing to a fast SSD. All clips were restored and compared with the original. They were packed without repair data, which would add about 1.6%.

| | R3D from a V-RAPTOR, 8K, 3.5 GB | ProRes 4444 from a cinema camera, 3.1 GB | The first 0.7 GB of the R3D | ProRes HQ, 4K, 82 MB | ProRes 422, HD, 28 MB |
|---|---|---|---|---|---|
| Pack, usual method | 200 s | 233 s | 41.4 s | 10.9 s | 8.1 s |
| Pack, faster method, processor only | **49.9 s** (4.0 times as fast) | **47.0 s** (5.0 times as fast) | **12.1 s** | **2.9 s** | **2.5 s** |
| Pack, Radeon 780M, built into the processor | | | 11.9 s | | |
| Pack, GeForce RTX 5070 Laptop | **28.9 s** (6.9 times as fast) | **37.3 s** (6.2 times as fast) | **8.6 s** | **2.4 s** | **2.0 s** |
| Pack, both cards | | 35.8 s | 8.1 s | | |
| Restore, usual method | 101 s | 121 s | 21.3 s | 6.0 s | 4.0 s |
| Restore, faster method | **17.4 s** | **21.1 s** | **4.1 s** | **1.2 s** | **1.0 s** |
| Size left, usual method | **82.9%** | 84.9% | **83.1%** | **86.7%** | **80.7%** |
| Size left, faster method | 84.4% | **82.0%** | 84.5% | 88.0% | 82.7% |

- Most of the gain comes from the method itself, which also suits the processor better. On top of that, the card makes packing long clips about 1.3 to 1.7 times as fast, but it makes little difference with short ones. The processor splits up the frames, checks everything and saves it.
- The faster method is only used if you switch on either this method or the graphics card. Files packed with and without the card differ in size by a few hundredths of a percent.
- The card plays no part in restoring these videos, so restoring them is just as fast on a computer without one.
- The two short clips were made with ffmpeg, and the others are from real cameras. Only a few clips were measured, so your results may differ. R3D files from a KOMODO were not measured again.
- Fotarka used up to 15.5 GB of the computer's memory while packing the 8K clip with the card, 8.8 GB without the card, and 5.5 GB while restoring it. It never plans to use more than half of the free memory. If less is free, it works on fewer parts at once and is slower.

## New in version 1.6.0

| Files | Before | Version 1.6.0 |
|---|---|---|
| PNG files written by Windows 11 (generated pictures) | 59% | 51% |
| PNG files from programs that use zlib-ng, fastest setting (generated pictures) | 80% | 36% |
| H.265 videos from Nikon Z cameras (3 [clips from Nikon](https://www.nikonusa.com/content/Zcinema-raw-file-downloads), 100 to 490 MB) | 100%, left as they were | 95.4% |
| RED R3D from a KOMODO and from a Nikon ZR (one clip each, the first 600 MB) | | 95% |
| 526 very different test files of [FFmpeg](https://fate-suite.ffmpeg.org/), together in one archive | | 59.5% (7-Zip: 60.7%) |

These files were also restored and compared, and all of them were identical.

## Older measurements

These numbers come from earlier versions and fewer files, and were not measured again:

- RED R3D: about 80 to 83% for the KOMODO and V-RAPTOR (two clips), and about 88 to 100% for older cameras.
- HAP videos: about 32 to 56%, or 1 to 18% if much of the picture stands still.
- ProRes 4444 with parts that stand still, as in animations: about 0.1 to 17%.
- DV, PSD, DDS, ICO, Radiance HDR and others are packed with a general method. The result depends on the file.
- H.264 and H.265 videos with 4:4:4 colour, and AV1 videos, are left as they are.

## Measure your own files

- **Tools > Test with your own photos** packs copies of your photos, restores them, compares every byte, and shows the result for each camera.
- **Tools > Estimate the savings** packs a few files of each kind from the list. For a whole folder, use **Tools > What isn't packed yet** and then "Measure the savings".

In the first window, "Copy the result" copies a text that contains no file or folder names. You are welcome to post it in an [issue](https://github.com/fotarka-app/fotarka/issues), especially for a camera that is not listed here.
