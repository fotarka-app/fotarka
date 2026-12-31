# Fotarka guide

[Compress and restore](#compress-and-restore) · [Whole folders in one file](#whole-folders-in-one-file) · [Search all archives](#search-all-archives) · [Look at packed photos](#look-at-packed-photos) · [Use them in other programs](#use-them-in-other-programs) · [Lightroom Classic](#lightroom-classic) ·
[Keep the archive healthy](#keep-the-archive-healthy) · [Backup to a server or drive](#backup-to-a-server-or-drive) · [Free up space](#free-up-space) · [Scheduled work](#scheduled-work) · [See what you save](#see-what-you-save) ·
[Command line](#command-line) · [Options](#options) · [Several versions](#several-versions) · [Speed](#speed) · [Where things are kept](#where-things-are-kept) · [Coming from ARW Packer](#coming-from-arw-packer)

## Compress and restore

![The main window](window-dark.png)

Drop photos, videos or whole folders on the window and click **Compress**. Every file becomes one `.fka` file, such as `DSC01234.ARW.fka` or `trip.mov.fka`.
**Restore** gives back exactly the original file.

- Every file is unpacked again and compared with the original before the `.fka` is saved. Originals are never changed, and existing files are never overwritten.
- The line under "Save in" says where packed and restored files go. If that drive or server isn't connected, Fotarka says so before it begins, and you can choose another folder.
- Files that would not get at least 3% smaller are left as they are, and no `.fka` is made.
- If you choose files in the list, only those are worked on, and the button says so: "Compress selected (3)". <kbd>Esc</kbd> chooses none.
- With a folder in "Save in", every imported folder keeps its name and its subfolders there. Restoring works the same way.
- **For a complete folder**, switch on "Copy files that don't get smaller" in the first setup or in **Options > Compressing**. It is off by default. Files that would not get 3% smaller are then copied to the folder in "Save in" unchanged, with their dates. Every copy is read again and compared, and a different file with the same name is never overwritten. Planned work with a folder does the same.
  Without this option they are not copied, and Fotarka says how many. Files that are packed already are never copied by Compress. For a copy of everything, use [the backup](#backup-to-a-server-or-drive).
- The originals stay, so the disk is only freer after [Free up space](#free-up-space). A button for that appears when the work is done.
- **Pause** holds the work. You can also close the window or restart the computer: Fotarka asks to go on with the rest.
- Files with a problem are counted until they are fine. "Show only problems" lists just those. Point at a result to read all of it.
- Click a heading to sort. Right-click a file for everything you can do with it.
- "Processor threads" can be changed while it works.

**Graphics card.** With many RAW photos, or with R3D and ProRes videos, [the graphics card](#graphics-card) can do most of the work.

**Damaged originals.** Files that are empty, cut off or broken in a visible way are named when they are packed, so you can copy them again while the camera card still has them.
This looks at how the file is built, not at every pixel: no message is no proof that a photo is fine.

**Right-click menu.** In Explorer, right-click photos, videos or folders and choose **Fotarka**. For photos and videos: compress each of them, or put the chosen ones in one archive. For a folder: compress the photos and videos in it, archive it in one file, or check its `.fka` files. A `.fka` file has such a menu too. In Windows 11 they are under "Show more options".
Only a small window opens, and each new right-click gets its own. It shows the time left, how much smaller the files are so far, and about how large everything will be when it is done.

<img src="small-dark.png" width="547" alt="The small window while it works">

- The estimate takes the rest to be like what is done already, so it moves at the start and gets better on the way.
- **Show the list** opens the large window, with everything else that Fotarka can do. The work goes on.
- With "Close this window when all went well" it disappears when it is done, but never when something needs your attention.
- Work that is started twice shares the processor, so both take longer.

### The prediction view

![The prediction view of a photo](view-dark.png)

**Watch prediction** shows how the files are predicted while they are packed or restored, at the speed at which it really happens. If nothing is being worked on, it shows the file that is chosen in the list: one photo, one frame of a video, or a part of anything else. Nothing is saved then.

- It works for **every kind of file**. Photos and videos are shown as pictures. H.264 and HEVC videos are shown as maps of their details and movements. Everything else is shown byte by byte: blue is text, green small numbers, orange large ones.
- One picture is large. A click on another one, or the keys 1 to 4, make that one large:
  1. what is packed so far
  2. what was predicted
  3. the difference, which is what has to be stored
  4. how much space each part needs
- On the right you see how one place was predicted. Point at the picture to choose another place.
- The line under the name of the file says which method was used, and on which graphics card, if it was one. If a file stays as it is, it says why.
- Before a large video or file can be shown, a part of it is packed first: that can take some seconds.
- A modern processor does a photo in less than half a second. Choose a slower speed to see more of it, or drag the line at the bottom.
- What comes to the window is a recording. During long work it shows one photo, frame or part after another, but not all of them. The packed files are the same with and without the view.
- Windows' method for repeats doesn't tell how it works inside, so the view searches the repeats again. The space is what the part really took, shared out over its bytes.

## Whole folders in one file

![The contents of an archive of a folder](archive-dark.png)

Some folders are only of use as a whole. A project archive of DaVinci Resolve, for example, is a folder that ends in `.dra`, with the project and all of its media.
**Tools > Archive a whole folder** puts such a folder in one file, such as `My film.dra.fka`, and restoring gives back the same folder. In Explorer, right-click the folder and choose **Fotarka > Archive in one file**.

- **Everything is in it:** files of any kind, hidden ones too, subfolders and empty folders, with their names, dates and attributes. Nothing is left out in silence: if a file can't be read, no archive is made, and you hear which file it was.
- Photos and videos in the folder are compressed with the same methods as always, everything else with a general one. Files that are there twice take space only once.
- **It is checked twice:** every compressed file is restored and compared while the archive is made, and the finished archive is read again from the disk. The original folder is never changed or deleted.
- The folder must stand still. If a file changes while the archive is made, Fotarka stops and tells you. Close Resolve first.
- Double-click the archive, or use **Tools > Open an archive of a folder**, to see what is in it. You can restore everything, or only some files or folders.
- **See the photos:** small pictures stand in the list, and the chosen photo is shown large beside it. Drag the line between them to make it larger. Nothing is restored on the disk for this. Videos have no picture. Untick **Pictures** to turn it off.
- **Compare the sizes:** click a heading to sort by name, size, size in the archive, or how much is left; click again for the other direction. The bars show the size of each file and what is left of it. The map below shows all files at once: the larger the block, the larger the original, and the bright part is what is left. Click a block to find the file in the list.
- **Drag files out:** drag files or folders from the list to Explorer or another program. When you let go, they are restored in a temporary folder and then handed over, so the other program waits a moment for large files. **Stop** ends it.
- **Open a file:** double-click it. A temporary copy opens in its usual program. What you change in that copy stays there: to keep it, add the file to the archive again.
- When you close the window, Fotarka asks what to do with temporary copies that are still there. Copies that you changed are never deleted.
- **From a few chosen files:** choose photos or videos in Explorer, right-click and choose **Fotarka > Put in one archive**. For files of any other kind too, use **Tools > Put chosen files in one archive**. They are packed into one new archive, and stay where they are.
- **From single `.fka` files:** choose them in Explorer, right-click and choose **Fotarka > Put in one archive**, or use **Tools > Put chosen files in one archive**. In the archive, `photo.jpg.fka` is `photo.jpg`, and that is what you get back. Nothing is packed again, so it is quick, and the archive is about as large as the single files together. Each file is restored and compared first: if one is damaged beyond repair, it is named and no archive is made. The single files stay where they are. When you archive a folder or add files that are `.fka` files, Fotarka asks whether they go in as the originals too.
- **Add files later:** open the archive and drop files or folders on its window, or click **Add files...** or **Add a folder...**. If a folder in the list is chosen, you can put them in there. If a name is there already, you choose: replace it, or leave it.
- **Add from Explorer:** right-click files or a folder, choose **Fotarka > Add to an archive**, and pick the archive. You are asked once more before it changes. In the window it is **Tools > Put chosen files in an archive that you have**.
- **Delete parts:** choose files or folders in the list and press <kbd>Delete</kbd>. Their space is free again.
- **A change can't hurt the archive:** the changed archive is written next to the old one and checked. Only then it takes its place, and the archive from before goes to the Recycle Bin. Without a Recycle Bin, such as on a server, you are asked whether to keep it. This needs room for a second copy, and you can stop at any time.
- Check, repair and the backup work as for other `.fka` files. If an archive is damaged beyond repair, all files that are still good are restored in a folder with "(incomplete)" in its name.
- Dropping a `.dra` folder on the window asks whether you want one archive or only its photos and videos.

Links to other places are refused, because what they lead to would be missing. Extra data streams of Windows, such as the mark on downloaded files, and permissions are not kept.
This was tested with folders that are built like a Resolve archive, not yet in Resolve itself: before you delete a project, restore its archive once and open it there.
Versions before 1.6 can't open these archives.

## Search all archives

![Search all archives](search-dark.png)

**Tools > Search all archives** finds a file in every archive that Fotarka knows, also when its drive is not connected.

- Type parts of a name, a folder or an archive, in any order, or a date such as `2026-12`. The date is when the file was last changed, which for photos is mostly the day they were taken.
- Click a result to see where its archive is, and double-click it to open the archive at that file. Results from archives that can't be reached are grey.
- Fotarka knows every archive that you make or open in its windows. For others, use **Known archives > Find archives in a folder**. That window can also forget one.
- The lists of names, dates and checksums are kept with the settings on this computer. Nothing is sent anywhere.

## Look at packed photos

Double-click a `.fka` file in Explorer or in the window. It is restored in a temporary folder and opens in your viewer.

- The arrow keys go through the whole folder, and the next photos are prepared in advance. This needs Windows 10 1809 or later and an NTFS disk; otherwise only the photo you opened is restored.
- "Quick preview" shows the JPEG that the camera put in the RAW file, which opens at once. Photos without one, such as DNG from the Sigma fp, always open in full.
- Explorer can show thumbnails of `.fka` files, but not of videos, of archives of folders, and of JPEG photos over 3 MB that were packed with "Smallest files for JPEG photos": reading those takes too long.
- Opened photos are read-only copies, and are removed after the viewer closes.

## Use them in other programs

Drag `.fka` files or folders from Explorer, or from the list in Fotarka, onto Lightroom, Photoshop or another program. They are restored first, and the program gets the restored files.
Small text next to the mouse shows how far it is; click it to stop.

- Restored files are kept in a folder named `Fotarka cache` next to the packed files. Don't delete them while a program uses them. If you did, drag the packed files again: they come back in the same place.
- Files in the cache that were changed, by Lightroom for example, are never overwritten.
- **Tools > Cache manager** shows how much these copies take, and deletes the ones you choose.
- Options, "Other programs" sets the place of the cache and the list of programs.
- A small helper, `fotarka-drag.exe`, waits in the background for this. A program that was started as administrator doesn't accept files from normal programs; Windows forbids it.

## Lightroom Classic

Install the plug-in with **Tools > Lightroom plug-in**. It archives chosen photos and brings them back, while ratings, keywords and edits stay in the catalog.

> [!WARNING]
> Lightroom calls archived photos missing. Don't let "Synchronize Folder" remove missing photos from the catalog, or their edits are lost.

- Archived photos are in the collection "Archived (Fotarka)".
- Bringing photos back keeps their `.fka` files. Delete those yourself if you don't want both.
- Photos that look damaged keep their original.
- It was tested with JPEG, TIFF and PNG, not yet with RAW photos.

## Keep the archive healthy

**Check integrity** tests `.fka` files without writing anything.

**Repair data** is on by default. Every new `.fka` gets a little extra, less than 2%, with which small damage by a bad disk or copy is put right completely.

- A damaged file still opens and restores. **Tools > Repair damaged .fka files** also mends the file itself.
- It covers a damaged stretch of roughly half a percent of the file. More than that is refused, never guessed.
- A `.fka` that lost a little of its end, or got something extra behind it, is repaired too. What was behind it is kept in a `.rest` file.
- **Tools > Add repair data to older files** does this for files that don't have it.

Only Fotarka can open `.fka` files, so keep a copy of the setup with your archive. The source code is free too.

## Backup to a server or drive

![The backup window](backup-dark.png)

**Tools > Backup to a server or drive** copies a folder to a network drive, a server or another disk, and shows what is missing, different or damaged there.

| Button | What it does |
|---|---|
| Back up now | Copies what is missing there |
| Copy to the backup | Copies only the missing files that you choose |
| Compare | Shows the differences, quickly, by size and date |
| Check every byte | Reads all files on both sides, and tests the `.fka` files |
| Bring back | Copies files that are only on the backup to this computer |
| Replace with the good one | Replaces a damaged or older file, after you say yes |

What it promises:

- Your files are never deleted or overwritten. A file that must make place for a good one moves to the folder `Fotarka replaced`.
- A copy gets its name only after it was read back and is the same as the original, which is read twice too.
- Damaged `.fka` files are not copied as if they were good. They are named, so that you can repair them.
- If two files differ, it says which one is good when it can tell: by the checksums in `.fka` files, or by those from when the backup was made.
- It stops when the server goes away, when there is not enough space, or when the backup is suddenly empty.

It doesn't start by itself. One backup is not enough for things you can't replace: keep another copy in another place, and use "Check every byte" now and then.

## Free up space

**Tools > Free up space** tests that every original is packed and restores exactly, then asks, and moves the originals to the Recycle Bin. The space is free when you empty it.

- Originals that look damaged are named first.
- **A second copy first:** choose a folder at "Copy to" when you make an archive, best on another drive or a server. The archive is copied there, read back and compared. When you free up space, the originals only go if that copy is there and the same. If it can't be made, all originals stay.
- **After making an archive** of a folder or of chosen files, click **Free up space...** in that window. The whole archive is restored from the disk and compared with your originals first. Then you are asked, and they go to the Recycle Bin. A folder goes only as a whole: if anything in it is new or was changed, all of it stays. To be asked every time, turn it on in the window, or for all archives in the options. It is off at first.
- **Tools > Find files that are already archived** looks through a folder for files that are in one of your archives, under any name. Files are compared by their contents, and a single `.fka` counts as its original. Before anything goes to the Recycle Bin, the archive restores those files as a test, and you are asked. Files in archives that can't be reached stay.
- Drives without a Recycle Bin, such as network drives and memory cards, are left alone.
- Lightroom shows photos as missing when their originals are gone. For photos in a catalog, use the plug-in instead.

## Scheduled work

**Tools > Schedule and watched folders** checks archives or packs new photos every day, week or month, and watched folders every hour too.

> [!WARNING]
> Fotarka is not signed yet, and creating a planned task is something that malware does too. On one computer Microsoft Defender moved `Fotarka.exe` to its quarantine right after
> the first task was made (`Behavior:Win32/Persistence.A!ml`). Photos and `.fka` files were not touched, but the program was gone. This is not solved. Everything else works without planned tasks.

- You need to be signed in to Windows. On a laptop, planned work waits until it is plugged in, unless you allow the battery.
- You only see a message when something is wrong. Every run leaves a report in `%APPDATA%\Fotarka\reports`.
- Watched folders can copy the packed files to a second place. Every copy is read again and compared.

## See what you save

| Tools menu | What it shows |
|---|---|
| What isn't packed yet | How much of a folder is packed, how much isn't, and roughly what you could still save |
| Estimate the savings | What the files in the list would give, by packing a few of every kind. For a whole folder, use "Measure the savings" in "What isn't packed yet" |
| Statistics | What you saved per camera, kind and month, and for every file |
| Test with your own photos | Whether files of your cameras come back identical, and how small they get. Your files are only read |

[All measurements](savings.md) are in their own document.

## Command line

Choose "fka on the command line" in the setup, or use `fka.exe` from its folder.

```powershell
fka pack D:\Photos\2026              # makes a .fka next to every photo and video
fka pack -o E:\Archive D:\Photos     # saves them in another folder, with the same subfolders
fka check E:\Archive                 # restores in memory and compares the checksums
fka check --quick E:\Archive         # much faster: only reads files that have repair data
fka unpack -o D:\Restored E:\Archive # restores the exact files
fka repair E:\Archive                # mends small damage
fka compare D:\Photos                # are they packed, and does that restore exactly these files?
fka archive -o E:\Archive "D:\My film.dra"    # a whole folder in one file
fka list "E:\Archive\My film.dra.fka"        # what is in it
fka unpack --only "project.drp" "E:\Archive\My film.dra.fka"   # restores one file from it
fka join E:\Trip.fka D:\Photos\Trip           # one archive from single .fka files (or a list of files), as the originals
fka same --anywhere "E:\Archive\My film.dra.fka" D:\Inbox\a.jpg   # the same, wherever it is in the archive
fka same "E:\Archive\My film.dra.fka" "D:\My film.dra"   # are the originals in it as they are now, and does all of it restore?
fka archive --convert D:\Photos\Trip          # the same for a whole folder, also with other files
fka add "E:\Archive\My film.dra.fka" D:\Music --into MediaFiles   # puts more in it: --replace or --leave says what to do with names that are there
fka remove "E:\Archive\My film.dra.fka" "MediaFiles\old.mov"     # deletes a part; the archive from before stays as "My film.dra (before).fka"
fka estimate D:\Photos               # packs a few files to see how much would be saved
```

`--gpu` lets [the graphics card](#graphics-card) pack RAW photos, R3D and ProRes videos, and restore the photos, and `--card NAME` a certain one; `fka cards` shows them all. `--copy` copies files that would not get smaller to the folder of `-o` as they are. `--threads N` sets the processor threads (0 = all), `--low` gives way to other programs, `--skip` leaves out files that are done, `--no-repair` packs without repair data,
`--smallest` packs H.264 and H.265 videos with the slower method, `--smallest-jpeg` does the same for JPEG photos,
and `--types arw,jpg` takes only these kinds from folders. Run `fka` without arguments for all of it.

## Options

- **Options...** sets the viewer, quick previews, how many photos are prepared in advance, thumbnails, processor use, disk space, the kinds of files to take from folders, and light or dark colours.
- They also apply to double-clicking a `.fka` in Explorer.
- If you move the program to another folder, choose it again with **Tools > Versions and Windows**.
- **Tools > First setup** shows the most important choices in one window. It opens by itself the first time. Once, a tip shows where Fotarka is in the right-click menu; **Tools > Tip: the right-click menu** shows it again.
- **Tools > Look for a new version** opens the download page in your browser. Fotarka itself never goes online.
- **Screen readers:** buttons, lists, fields and messages have names, and nearly everything works with the keyboard. This was tested with the interfaces that NVDA, JAWS and Narrator use,
  not yet by somebody who depends on one. Please tell us what is missing.

## Several versions

When the setup finds an installed Fotarka, it asks what you want:

| Choice | What happens |
|---|---|
| Update it | The new version takes the place of the old one |
| Install separately | The new version gets a folder, a Start menu entry and an uninstaller of its own, such as "Fotarka 1.3.0". Windows keeps using the other one, unless you tick something |

Options and statistics are kept either way, and all versions share them.

**Tools > Versions and Windows** chooses which version Windows uses, separately for:

- double-click, thumbnails, the right-click menu and dragging from Explorer
- the `fka` command (PATH)

Good to know:

- If a version was added to the PATH for all users, Windows asks for administrator rights to change that.
- Choose with version 1.3.0 or later. An older version that is opened next to it takes over dragging until you sign in again, and can switch off the viewer in the shared options when it closes.
- Planned work and the Lightroom plug-in stay with the version in which you set them up.
- If you remove the version that Windows uses, choose another one there.
- Later setups update the normal installation, not one that was installed separately. Remove that one yourself when you don't need it.
- For scripts: `/VERYSILENT` updates, and `/VERYSILENT /SEPARATE` installs separately.

## Speed

RAW and JPEG photos, compared with other programs: see [What it saves](savings.md#speed-compared-with-other-programs). Videos and PNG, measured on a computer with 16 threads:

| Files | Pack | Restore |
|---|---|---|
| RED R3D, 500 MB | about 1 minute | about 30 seconds |
| RED R3D, 3.5 GB | about 3.5 minutes | about 2 minutes |
| RED R3D, 3.5 GB, with [the faster method](#faster-r3d-and-prores) | about 50 seconds | about 20 seconds |
| RED R3D, 3.5 GB, with [the graphics card](#graphics-card) | about 30 seconds | about 20 seconds |
| HAP and ProRes, 1 GB | about 80 seconds | about 40 seconds |
| ProRes RAW 8K, 5.6 GB | about 15 minutes | about 7 minutes |
| H.264 and H.265, 200 MB | about 1 minute | about 25 seconds |
| PNG, 73 MB | 14 seconds | |

- A long H.264 or H.265 video that would not get 3% smaller is left as it is after a few seconds, because five short parts of it are tried first.
- **Smallest files for H.264 and H.265 videos** (Options > Compressing) uses the method of versions before 1.4: 0.1 to 0.3% smaller, but it takes about 1.4 times as long.
- Versions before 1.4 can't open videos that were packed with the faster method. They say that a newer version is needed. Photos and other videos are the same as before.
- **Smallest files for JPEG photos** (Options > Compressing) makes them 5 to 7% smaller still, but packing takes about 10 times as long, and opening them takes long too: about a second per MB. It is for photos that you keep but rarely look at.
- Versions before 1.5 can't open packed ProRes RAW videos, and say so too. Versions before 1.6 can't open what that version learned:
  JPEG photos with the option above, many PNG files (those written by Windows 11, for example), many small files, H.265 videos of Nikon Z cameras, compressed RAW photos of Canon CR3, Fujifilm, Panasonic, OM System and Pentax, and archives of folders.
- If Fotarka has no method for a kind of video, and general methods don't help either, the list says that it is **not supported yet**.
- Files that end in `.ts` are taken only if they are videos, because source code often has this name. `.mod` videos are not taken from folders; name the file on the command line.
- HAP Alpha, HAP Q and interlaced ProRes are packed with a general method.

### Faster R3D and ProRes

**Options > Processor and disk > Faster method for R3D and ProRes videos** needs no graphics card, and is off until you switch it on. On the command line it is `--fast-video`.

- Long videos are packed about 4 to 5 times as fast on the computer that was tested, and shorter ones about 3 times. Restoring them takes a fifth of the time. [Measurements](savings.md#r3d-and-prores-videos)
- R3D and ProRes 422 files get one or two points larger than with the usual method, ProRes 4444 smaller.
- **Versions before 1.15 can't open these files**, and say that they need a newer version.
- It is the method that [the graphics card](#graphics-card) uses, for the same videos: not for ProRes RAW, interlaced ProRes, and the R3D of the Nikon ZR. If the card is switched on as well, it helps, and R3D and ProRes take this way in any case.
- It is just as safe: every part is restored and compared before it is saved.

### Graphics card

<img src="options-dark.png" width="612" alt="The options for the processor and the graphics card">

**Options > Processor and disk > Use the graphics card for RAW photos, R3D and ProRes** is off until you switch it on. Below it you see which card was found, or a box for every card if there are several.

- It works for RAW photos with the usual colour pattern (Bayer) and at least 4 megapixels: Sony ARW, Hasselblad 3FR, Nikon NEF, Canon CR2 and CR3, Pentax PEF, Olympus ORF, Fujifilm RAF, Panasonic RW2, DNG and others, if they are uncompressed or losslessly compressed.
- Since version 1.15 it also works for **R3D videos** of cameras such as the RED KOMODO and V-RAPTOR, and for **ProRes videos** from Proxy to 4444 XQ. It does not for ProRes RAW, for interlaced ProRes, and for the R3D of the Nikon ZR.
- All other files are packed by the processor, as before: JPEG, other videos and pictures, Sony ARW and Nikon NEF with lossy compression, Canon CR3 with C-RAW, Fujifilm X-Trans, and some RW2 files of Panasonic. Only Hasselblad, Sony and DNG were tested with real photos, the others with generated files.
- A batch of such photos is packed about 6 to 7 times as fast on the computer that was tested, and checked and restored faster too. For a single photo the difference is small. [Measurements](savings.md#with-the-graphics-card)
- **To see whether it is used:** the list says "Compressed by the graphics card", and the line at the end how many files it packed. In the Task Manager the card is about half busy (choose "Compute" above one of its graphs, or it may show only a few percent), and the processor stays at or near 100%: it reads, checks and saves every photo, packs the previews, and the card waits for that.
- Since version 1.13 the card works on up to three photos at once, and the processor needs about a third less time for its part. The files are the same as before.
- Photos of more than 134 MP are packed by the card since version 1.13.
- Version 1.12.0 did not use the card for photos of 14 or 12 bits in two bytes, such as those of the Sony A7 III. Version 1.12.1 does. The files that 1.12.0 made of them are fine.
- DNG files of Lightroom's noise reduction ("Enhanced-NR") are mostly compressed data already. They get only about 3% smaller, and are not faster with the card.
- The files get about as small: from slightly smaller to about 1% larger with large photos, and up to 5% larger with small ones.
- **It is just as safe:** the processor checks every file against your original before it is saved, and the repair data is the same. If the card can't do it, or makes a mistake, the processor does the work.
- These files are of a new kind. **Versions before 1.12 can't open them**, and say that they need a newer version. Version 1.12 and later open them on every computer, also without a graphics card.
- Files that were packed before stay as they are. Without the option, new ones are the same as those of version 1.11, except that DNG and similar photos with 12 or 14 bits in two bytes may get smaller.
- A long R3D or ProRes video is packed about 6 to 7 times as fast on that computer, and restored 5 to 6 times as fast. Clips of less than 100 MB gain less, about 4 times. The size left is one or two points more for R3D and ProRes 422, and less for ProRes 4444. [Measurements](savings.md#r3d-and-prores-videos)
- **Versions before 1.15 can't open R3D and ProRes videos that were packed this way**, and say so. If you had switched the card on for your photos before, it now does these videos too.
- It was tested with an NVIDIA GeForce RTX 5070 Laptop and with the AMD Radeon 780M that is part of a Ryzen processor. Intel graphics were not tested.
- **Several cards:** at first only the best one is ticked, which is a separate card before one that is part of the processor. Tick more to use them at the same time.
  - Each photo is done by one card. A slower card only gets a photo when the faster ones have too many waiting. The line at the end says how many each of them did. If a card fails, another one does its photos.
  - This helps most with two cards that are about equally fast. On the computer that was tested it did **not** help: 62 photos took 7.1 to 7.4 seconds with the GeForce and the Radeon together, and 6.9 to 7.9, mostly 7.0, with the GeForce alone. The processor has to check every photo, and a card that is part of it takes some of its power and memory. Two separate cards were not tested.
  - The files can differ by a few hundredths of a percent in size depending on which card made them. They all restore exactly.
  - On the command line, `fka cards` shows all cards, and `--card NAME` uses one of them. Give it more than once for several.
- For videos the card has a part in packing only. Restoring them is faster too, on every computer, because their new method suits the processor better.

## Where things are kept

| What | Where |
|---|---|
| Options | `%APPDATA%\Fotarka\settings.txt` |
| Reports of scheduled work | `%APPDATA%\Fotarka\reports` |
| Errors of the window | `%APPDATA%\Fotarka\errors.txt` |
| Photos you opened | `%TEMP%\Fotarka View` |
| Files restored for other programs | `Fotarka cache` next to the packed files, or the place you chose |

## Coming from ARW Packer

ARW Packer (v0.1 to v0.13) was the name before 1.0.

- Files that end in `.arwz` keep working in the same way. **Tools > Rename .arwz files to .fka** gives them the new ending if you like; only the name changes.
- ARW Packer v0.13 can open new files after you rename them from `.fka` to `.arwz`. So can v0.11 and v0.12, if the files were packed without repair data.
- The first time, Fotarka takes over the options, statistics and planned work. ARW Packer itself stays installed until you remove it.
- An existing `ARWZ cache` folder stays in use, because Lightroom knows the photos by their place in it.
