# Fotarka guide

[Compress and restore](#compress-and-restore) · [Whole folders in one file](#whole-folders-in-one-file) · [Search all archives](#search-all-archives) · [Look at packed photos](#look-at-packed-photos) · [Use them in other programs](#use-them-in-other-programs) · [Lightroom Classic](#lightroom-classic) ·
[Keep the archive healthy](#keep-the-archive-healthy) · [Backup to a server or drive](#backup-to-a-server-or-drive) · [Receive from an iPhone or iPad](#receive-from-an-iphone-or-ipad) · [Receive from a camera](#receive-from-a-camera) · [Free up space](#free-up-space) · [Scheduled work](#scheduled-work) · [See what you save](#see-what-you-save) ·
[Command line](#command-line) · [Options](#options) · [Several versions](#several-versions) · [Speed](#speed) · [Where things are kept](#where-things-are-kept) · [Coming from ARW Packer](#coming-from-arw-packer)

## Compress and restore

![The main window](window-dark.png)

Drop photos, videos or whole folders onto the window and click **Compress**. Every file becomes one `.fka` file, such as `DSC01234.ARW.fka` or `trip.mov.fka`.
**Restore** gives you back exactly the original file.

- Every packed file is unpacked again and compared with the original before the `.fka` file is saved. Originals are never changed, and existing files are never overwritten.
- The line under "Save in" says where packed and restored files go. If that drive or server isn't connected, Fotarka tells you before it starts, and you can choose another folder.
- Files that would not get at least 3% smaller are left as they are, and no `.fka` file is made.
- If you select files in the list, Fotarka works only on those, and the button says so: "Compress selected (3)". Press <kbd>Esc</kbd> to clear the selection.
- If you choose a folder in "Save in", every folder you add keeps its name and its subfolders there. Restoring works the same way.
- **To get a complete folder**, switch on "Also copy files that don't get smaller" in the first setup or in **Options > Compressing**. It is off by default. Files that would not get 3% smaller are then copied unchanged, with their dates, to the folder in "Save in". Every copy is read again and compared, and a different file with the same name is never overwritten. Scheduled tasks that save to a folder do the same.
  Without this option, these files are not copied, and Fotarka says how many there are. Compress never copies files that are already packed. If you want a copy of everything, use [the backup](#backup-to-a-server-or-drive).
- The originals stay where they are, so you only gain disk space after you use [Free up space](#free-up-space). A button for it appears when the work is done.
- **Pause** interrupts the work. You can also close the window or restart the computer: the next time, Fotarka asks whether to continue with the remaining files.
- Files with a problem are counted until the problem is solved. "Show only problems" lists just those files. Point at a result to read the full text.
- Click a column heading to sort. Right-click a file to see everything you can do with it.
- You can change "Processor threads" while Fotarka is working.
- While Fotarka is working, reading or estimating, a small wheel turns next to the text. The speed is what was processed in the last ten seconds, in megabytes (MB) of the original files per second.

**Graphics card.** If you have many RAW photos, or R3D or ProRes videos, [the graphics card](#graphics-card) can do most of the work.

**Damaged originals.** While packing, Fotarka points out files that are empty, cut off or visibly broken, so that you can copy them again while they are still on the camera card.
It looks at the structure of the file, not at every pixel. If there is no message, that does not prove that a photo is fine.

**Right-click menu.** In Explorer, right-click photos, videos or folders and choose **Fotarka**. You can compress photos and videos one by one, or put the selected ones in one archive. For a folder, you can compress the photos and videos in it, archive it in one file, or check its `.fka` files. `.fka` files have a similar menu. In Windows 11, you find all of this under "Show more options".
Only a small window opens, and each right-click opens its own. It shows the time left, the speed, how much smaller the files are so far, and roughly how large everything will be in the end.

<img src="small-dark.png" width="547" alt="The small window at work">

- The estimate assumes that the remaining files are similar to those already done. It therefore moves around at the start and becomes more accurate over time.
- **Show the list** opens the large window with all the other features of Fotarka. The work continues.
- If you tick "Close this window if everything goes well", the window closes when the work is done, but never when something needs your attention.
- If you start several jobs at once, they share the processor, so each of them takes longer.

### The prediction view

![The prediction view of a photo](view-dark.png)

**Watch prediction** shows how files are predicted while they are packed or restored, at the speed at which it really happens. If Fotarka is not working on anything, it shows the file that is selected in the list: one photo, one frame of a video, or a part of any other file. Nothing is saved in that case.

- It works for **every kind of file**. Photos and videos are shown as pictures. H.264 and HEVC videos are shown as maps of their detail and movement. Everything else is shown byte by byte: text is blue, small numbers are green and large numbers are orange.
- One picture is large and the others are small. To enlarge another one, click it or press a key from 1 to 4:
  1. what has been packed so far
  2. what was predicted
  3. the difference, which is what has to be stored
  4. how much space each part needs
- On the right, you see how one place was predicted. Point at the picture to choose another place.
- The line under the file name says which method was used and, if a graphics card was used, which one. If a file is left as it is, the line says why.
- Before a large video or file can be shown, a part of it has to be packed. This can take several seconds.
- A modern processor packs a photo in less than half a second. To see more, choose a slower speed or drag the line at the bottom.
- The window plays a recording. During a long job, it shows one photo, frame or part after another, but not all of them. The packed files are the same with and without the view.
- The Windows method for repeated data does not reveal how it works inside, so the view searches for the repeats itself. The space shown is what the part really took, spread over its bytes.

## Whole folders in one file

![The contents of an archive of a folder](archive-dark.png)

Some folders are only useful as a whole. A project archive from DaVinci Resolve, for example, is a folder whose name ends in `.dra`. It contains the project and all of its media.
**Tools > Archive a whole folder** puts such a folder in one file, such as `My film.dra.fka`, and restoring it gives you the same folder again. In Explorer, right-click the folder and choose **Fotarka > Archive in one file**.

- **Everything is included:** files of any kind, hidden files, subfolders and empty folders, with their names, dates and attributes. Nothing is left out without telling you. If a file can't be read, no archive is made, and Fotarka tells you which file it was.
- Photos and videos in the folder are compressed with their usual methods, and everything else with a general one. Identical files take up space only once.
- **You can see how far it is:** each square in the map stands for an equal part of the folder. Orange parts are being packed, blue ones are packed, and green ones have been checked in the finished archive. The line above the map names the file in progress.

  <img src="progress-dark.png" width="760" alt="The window while a folder is being archived">

- **It is checked twice:** every compressed file is restored and compared while the archive is being made, and the finished archive is read back from the disk. The original folder is never changed or deleted.
- Nothing in the folder may change while the archive is being made. If a file does change, Fotarka stops and tells you. Close Resolve first.
- To see what is in an archive, double-click it or use **Tools > Open an archive of a folder**. You can restore everything, or only some of the files and folders.
- **View the photos:** the list shows small pictures, and the selected photo appears large next to it. Drag the line between them to make it larger. This does not restore anything to the disk. Videos have no picture. Untick **Pictures** to turn this off.
- **Compare the sizes:** click a heading to sort by name, size, size in the archive, or how much is left. Click it again to reverse the order. The bars show the size of each file and how much of it is left. The map below shows all files at once: the larger the block, the larger the original, and the bright part is what is left. Click a block to find the file in the list.
- **Drag files out:** drag files or folders from the list to Explorer or another program. When you let go, they are restored to a temporary folder and then handed over, so with large files the other program has to wait a moment. **Stop** cancels this.
- **Open a file:** double-click it. A temporary copy opens in its usual program. Changes that you make to this copy do not change the archive. To keep them, add the file to the archive again.
- When you close the window, Fotarka asks what to do with any temporary copies that are still there. Copies that you have changed are never deleted.
- **Archive selected files:** select photos or videos in Explorer, right-click them and choose **Fotarka > Put in one archive**. For other kinds of files, use **Tools > Put selected files in one archive**. The files are packed into one new archive, and the originals stay where they are.
- **Combine single `.fka` files:** select them in Explorer, right-click them and choose **Fotarka > Put in one archive**, or use **Tools > Put selected files in one archive**. In the archive, `photo.jpg.fka` becomes `photo.jpg`, and that is what you get when you restore it. Nothing is packed again, so this is quick, and the archive is about as large as the single files together. Each file is restored and compared first. If one of them is damaged beyond repair, Fotarka names it and makes no archive. The single files stay where they are. If you archive a folder or add files, and some of them are `.fka` files, Fotarka asks whether to store those as their originals too.
- **Add files later:** open the archive and drop files or folders onto its window, or click **Add files...** or **Add a folder...**. If a folder is selected in the list, you can add them to that folder. If a name already exists, you choose whether to replace the old file or keep it.
- **Add files from Explorer:** right-click files or a folder, choose **Fotarka > Add to an archive**, and pick the archive. You are asked to confirm before it is changed. In the main window, use **Tools > Put selected files in an existing archive**.
- **Delete parts:** select files or folders in the list and press <kbd>Delete</kbd>. The space they used is freed.
- **A change can't damage the archive:** the changed archive is written next to the old one and checked. Only then does it replace the old one, which goes to the Recycle Bin. If there is no Recycle Bin, for example on a server, you are asked whether to keep the old archive. This needs enough space for a second copy, and you can stop at any time.
- Checking, repairing and backing up work as they do for other `.fka` files. If an archive is damaged beyond repair, all files that are still good are restored to a folder with "(incomplete)" in its name.
- If you drop a `.dra` folder onto the window, Fotarka asks whether you want one archive or only the photos and videos in it.

Folders that contain links to other places are refused, because the files behind the links would be missing. Permissions and additional Windows data streams, such as the mark on downloaded files, are not kept.
This feature has been tested with folders that are built like a Resolve archive, but not in Resolve itself. Before you delete a project, restore its archive once and open it in Resolve.
Versions before 1.6 can't open these archives.

## Search all archives

![Search all archives](search-dark.png)

**Tools > Search all archives** finds a file in any archive that Fotarka knows, even when its drive is not connected.

- Type parts of a file, folder or archive name in any order, or a date such as `2026-12`. The date is when the file was last changed. For photos, that is usually the day they were taken.
- Click a result to see where its archive is. Double-click it to open the archive at that file. Results from archives that can't be reached are grey.
- Fotarka knows every archive that you make or open in its windows. To add others, use **Known archives > Find archives in a folder**. In that window, you can also remove an archive from the list.
- The lists of names, dates and checksums are stored with the settings on this computer. Nothing is sent anywhere.

## Look at packed photos

Double-click a `.fka` file in Explorer or in the Fotarka window. It is restored to a temporary folder and opens in your viewer.

- You can use the arrow keys to go through the whole folder, because the next photos are prepared in advance. This needs Windows 10 version 1809 or later and an NTFS disk. Otherwise, only the photo that you opened is restored.
- "Quick preview" shows the JPEG that the camera stored in the RAW file, which opens at once. Photos without such a JPEG, such as DNG files from the Sigma fp, always open in full.
- Explorer can show thumbnails of `.fka` files. There are none for videos, for archives of folders, and for JPEG photos over 3 MB that were packed with "Smallest files for JPEG photos", because reading those takes too long.
- The photos open as read-only copies, which are removed after you close the viewer.

## Use them in other programs

Drag `.fka` files or folders from Explorer, or from the list in Fotarka, onto Lightroom, Photoshop or another program. They are restored first, and the program receives the restored files.
A small text next to the mouse pointer shows the progress. Click it to stop.

- Restored files are kept in a folder named `Fotarka cache` next to the packed files. Don't delete them while a program is using them. If you have deleted them, drag the packed files again, and they are restored to the same place.
- Files in the cache that have been changed, for example by Lightroom, are never overwritten.
- **Tools > Cache manager** shows how much space these copies take up, and deletes the ones you choose.
- In the options, under "Other programs", you can set the location of the cache and the list of programs.
- A small helper program, `fotarka-drag.exe`, runs in the background for this. A program that was started as administrator can't receive files from normal programs, because Windows does not allow it.

## Lightroom Classic

Install the plug-in with **Tools > Lightroom plug-in**. It archives the photos you select and brings them back, while ratings, keywords and edits stay in the catalog.

> [!WARNING]
> Lightroom shows archived photos as missing. Don't let "Synchronize Folder" remove missing photos from the catalog, or you will lose their edits.

- Archived photos are in the collection "Archived (Fotarka)".
- When you bring photos back, their `.fka` files are kept. Delete them yourself if you don't want to keep both.
- If a photo looks damaged, its original is kept.
- The plug-in has been tested with JPEG, TIFF and PNG files, but not yet with RAW photos.

## Keep the archive healthy

**Check integrity** tests `.fka` files without writing anything.

**Repair data** is on by default. It makes every new `.fka` file slightly larger, by less than 2%. If a failing disk or a bad copy causes small damage, this data can fix it completely.

- A file with small damage can still be opened and restored. **Tools > Repair damaged .fka files** fixes the file itself.
- It can repair a damaged section of up to roughly half a percent of the file. If more is damaged, Fotarka refuses to repair the file and never guesses.
- A `.fka` file that has lost a little of its end, or that has extra data after its end, can be repaired too. The extra data is kept in a `.rest` file.
- **Tools > Add repair data to older files** adds this data to files that don't have it yet.

Only Fotarka can open `.fka` files, so keep a copy of the installer with your archive. The source code is freely available too.

## Backup to a server or drive

![The backup window](backup-dark.png)

**Tools > Backup to a server or drive** copies a folder to a network drive, a server or another disk, and shows which files are missing, different or damaged there.

| Button | What it does |
|---|---|
| Back up now | Copies everything that is missing from the backup |
| Copy to the backup | Copies only the missing files that you choose |
| Compare | Quickly shows the differences, based on size and date |
| Check every byte | Reads all files on both sides, and tests the `.fka` files |
| Bring back | Copies files that exist only in the backup to this computer |
| Replace with the good one | Replaces a damaged or older file after you confirm |

What it promises:

- Your files are never deleted or overwritten. If a file has to be replaced by a good one, it is moved to the folder `Fotarka replaced`.
- A copy only gets its final name after it has been read back and found identical to the original. The original is read twice as well.
- Damaged `.fka` files are not copied as if they were good. Fotarka names them so that you can repair them.
- If two copies of a file differ, Fotarka tells you which one is good, if it can. It uses the checksums in `.fka` files, or those that were saved when the backup was made.
- It stops if the server disconnects, if there is not enough space, or if the backup is suddenly empty.

The backup does not start by itself. One backup is not enough for things you can't replace. Keep another copy in a different place, and use "Check every byte" from time to time.

## Receive from an iPhone or iPad

**Tools > Receive from a phone or camera** gets photos, videos and other files from the Fotarka app, directly over your own network. Nothing goes over the internet, and no account is needed.

> [!NOTE]
> The app is an experiment and isn't in the App Store. Its source code is in the [iphone branch](https://github.com/fotarka-app/fotarka/tree/iphone/phone). To use it, you have to build and sign it with your own Apple developer account.

![The window that receives files](receive-dark.png)

**Pair a device once:**

1. Connect the iPhone or iPad to the same Wi-Fi as the computer, or connect the computer to its personal hotspot.
2. Open the window. If Windows asks whether networks may access this app, choose **Allow**. If you chose Cancel, or if Windows treats your Wi-Fi as a public network, the window says so and tells you what to change.
3. In the app, choose **Scan the code** and point the camera at the code. You can also copy the code as text and paste it there.

After that, choose what to send in the app. The window has to be open, or **Receive whenever Fotarka is open** switched on. Otherwise nothing listens.

**Where the files go:**

- **The main folder** is the one under "Save in" on the computer. **Favourites and recent** lists the folders that you marked and the last ten that you used, so you can change it with two clicks.
- **In the app, "Save in" chooses a folder in the main folder,** or makes a new one. Files then go exactly there. With "Automatic", the computer makes a folder for each device, and folders for the months or days. The app only sees the names of the folders in the main folder, and nothing outside it.
- If a file is already in another folder on the computer, the computer copies it to the folder that you chose. It isn't sent again. You can switch this off in the app.

**A second copy on a server:** choose a folder under **Also copy to**, for example on your server. The phone still sends each file only once, and the computer makes the copy.

- The copies go into a folder with the same name as the main folder, with the same folders in it. They are packed if the files on the computer are packed.
- Each copy is read again from the server and compared. Nothing on the server is ever overwritten or deleted.
- If the server is off, the files wait on a list. They are copied when the server is there again and this window is open, or Fotarka if it receives without the window.
- Files that were in the main folder before are only copied if you say yes when Fotarka asks.
- **The phone may only delete what is in both folders** is on at first. "Free up space here" in the app then also has the copy on the server read completely.

**How to send** is a choice in the app:

| Choice | What it does |
|---|---|
| Automatic | Measures the connection and the phone, and packs a file on the phone only if that gets it here sooner |
| Least data | Packs on the phone everything that gets smaller, before it is sent |
| Fastest for the phone | Sends the files as they are, and the computer packs them. This saves the battery |

Two switches can be combined with each of them. **Let the computer do the checking** saves time on the phone. If it is off, the phone also checks what it packed. **Skip what the computer already has** compares contents, so a file that you copied earlier under another name isn't sent again. With **Add a folder...**, Fotarka also looks for those files in other folders, and in `.fka` files. Several devices can send at the same time: a photo that is on both is then only sent by one of them.

- **Nothing counts as safe before it is checked.** The computer compares the checksum of every file that arrives. It restores a file that was packed on the phone, compares it with the checksum of the original, and only then tells the phone that it is safe. If the computer packs a file, the original stays until the `.fka` file is restored and compared.
- **Interrupted?** If the Wi-Fi fails or the app is closed, the transfer continues where it stopped, in the middle of a large video too.
- Existing files are never overwritten. A different file with the same name gets a number. The parts of one photo, such as HEIC and MOV or RAW and JPEG, get the same number.
- Photos arrive exactly as they are on the phone, in their original format, with their dates. Edited versions are sent as well, with "(edited)" in their name, unless you switch that off.
- **Free up space here**, in the app, deletes photos and videos from the phone that are on the computer. First, the computer reads each file again from the disk, completely. Then iOS asks you. They stay in "Recently Deleted" for 30 days.
- HEIC photos and most phone videos are already compressed so well that packing gains very little. ProRAW, RAW, JPEG, PNG and ProRes get noticeably smaller. Files that don't get smaller are sent and kept as they are.
- The connection is encrypted with TLS 1.3. The phone only talks to the computer whose code you scanned, and the computer only to devices that you paired. **Remove...** cuts a device off.
- It only works on the same network for now, not from elsewhere.

## Receive from a camera

Many cameras can send each photo over Wi-Fi as soon as it is taken. They call this FTP. Fotarka can receive those photos, so they are backed up while you take more.

Open **Tools > Receive from a phone or camera**, click **Camera...**, and switch **Receive photos from a camera** on. The window shows what you have to type in the camera: host name, port, user and password.

![What to type in the camera](camera-dark.png)

In a Sony A7 III:

1. Connect the camera to the same Wi-Fi as the computer: **MENU > Network > Wi-Fi Settings**.
2. Go to **MENU > Network > FTP Transfer Func. > Server Setting > Server 1**, and type what the window shows.
3. Switch **Secure Protocol** on, and set **Root Certificate Error** to **Connect**. The photos are encrypted then.
4. Switch **FTP Function** on, and the automatic transfer, called **Auto Trans When Shot** or **Automatic Transfer**.
5. If you take RAW and JPEG together, choose under **RAW+J Trans. Trgt.** which of them it sends.

Other cameras with FTP have similar menus.

- The photos go to the same main folder as those of a phone, into a folder with the name of the camera. They are packed, and copied to the second folder, if you chose that.
- **The computer has to be on and awake,** with the window open or **Receive whenever Fotarka is open** switched on. While a camera is connected, Fotarka keeps the computer awake.
- **Keep the photos on the card until they are on the computer.** If you switch the camera off before it has sent everything, send the rest with **FTP Transfer** in its menu. Photos that the computer has already aren't kept twice.
- FTP has no way to compare a photo with the one in the camera. Fotarka therefore checks whether the end of a photo is there, for RAW files based on TIFF (such as ARW, NEF and DNG), JPEG and HEIF. If a part is missing, it refuses the photo. It can't compare the middle of a photo, but with the encryption from step 3, changes on the way are noticed.
- Nothing is ever overwritten. Another photo with the same name gets a number.
- A camera can only send. It can't see, read, change or delete anything on the computer.
- With "Connect" in step 3, the camera doesn't check which computer it talks to. Use this in a network that you trust. The password is saved readably in Fotarka's settings, and protects nothing else.
- If the address of the computer changes, you have to change it in the camera too. Most routers can always give a computer the same address.
- Wi-Fi in cameras is slow, and RAW files are large. After a series of photos, it can take minutes until all of them have arrived.
- Sony cameras only send photos this way, no videos.


## Free up space

**Tools > Free up space** tests that every original has been packed and can be restored exactly. It then asks you, and moves the originals to the Recycle Bin. You gain the space when you empty the Recycle Bin.

- Fotarka first points out originals that look damaged.
- **A second copy first:** when you make an archive, choose a folder under "Copy to", ideally on another drive or a server. The archive is copied there, read back and compared. When you free up space, the originals are only moved if that copy exists and is identical. If the copy can't be made, all originals stay.
- **After you make an archive** of a folder or of selected files, click **Free up space...** in that window. Fotarka restores the whole archive from the disk and compares it with your originals. It then asks you before it moves them to the Recycle Bin. A folder is only moved as a whole: if anything in it is new or has changed, the entire folder stays. If you want to be asked every time, turn this on in that window, or for all archives in the options. It is off by default.
- **Tools > Find files that are already archived** searches a folder for files that are in one of your archives, even under a different name. It compares the contents of the files, and a single `.fka` file counts as its original. Before anything goes to the Recycle Bin, Fotarka restores those files from the archive as a test, and asks you. Files whose archives can't be reached stay where they are.
- Drives without a Recycle Bin, such as network drives and memory cards, are left alone.
- Lightroom shows photos as missing when their originals are gone. For photos in a catalog, use the plug-in instead.

## Scheduled work

In **Tools > Saved tasks**, you can save the folders that you check or pack again and again. To run a task, select it and click **Run now**.

> [!IMPORTANT]
> Since version 1.18.0, tasks no longer start by themselves. Older versions used scheduled tasks in Windows, but malware does that too, and Fotarka is not signed yet.
> Microsoft Defender therefore quarantined `Fotarka.exe` twice when scheduled tasks were used (`Behavior:Win32/Persistence.A!ml`, see the [test report](testing.md#scheduled-tasks-and-microsoft-defender)). Photos and `.fka` files were not touched.
> Scheduling may come back when Fotarka is signed.

- After an update, Fotarka removes the scheduled tasks that would start it, and tells you which ones. They stay in the list, so you can still run them yourself.
- Tasks that start an older version in another folder are not changed. If you remove them from the list, they are removed from Windows too.
- Tasks run in the background. You only see a message when something is wrong. Every run saves a report in `%APPDATA%\Fotarka\reports`.
- When you pack new photos, the packed files can also be copied to a second location. Every copy is read again and compared.

## See what you save

| Tools menu | What it shows |
|---|---|
| What isn't packed yet | How much of a folder is packed, how much isn't, and roughly how much you could still save |
| Estimate the savings | How much you would save with the files in the list. Fotarka packs a few files of each kind to find out. For a whole folder, use "Measure the savings" in "What isn't packed yet" |
| Statistics | What you have saved by camera, file type and month, and for every file |
| Test with your own photos | Whether files from your cameras are restored identically, and how small they get. Your files are only read, never changed |

[All measurements](savings.md) are in a separate document.

## Command line

Choose "fka on the command line" in the installer, or run `fka.exe` from its folder.

```powershell
fka pack D:\Photos\2026              # makes a .fka file next to every photo and video
fka pack -o E:\Archive D:\Photos     # saves them in another folder, with the same subfolders
fka check E:\Archive                 # restores the files in memory and compares the checksums
fka check --quick E:\Archive         # much faster: only reads files that have repair data
fka unpack -o D:\Restored E:\Archive # restores the exact files
fka repair E:\Archive                # fixes small damage
fka compare D:\Photos                # checks that these files are packed and can be restored exactly
fka archive -o E:\Archive "D:\My film.dra"    # puts a whole folder in one file
fka archive --convert D:\Photos\Trip          # the same, but stores .fka files in the folder as their originals
fka list "E:\Archive\My film.dra.fka"         # lists the contents of an archive
fka unpack --only "project.drp" "E:\Archive\My film.dra.fka"   # restores one file from an archive
fka join E:\Trip.fka D:\Photos\Trip           # combines single .fka files (a folder or a list of files) into one archive, as the originals
fka same "E:\Archive\My film.dra.fka" "D:\My film.dra"   # checks that the archive contains these originals as they are now and can be restored completely
fka same --anywhere "E:\Archive\My film.dra.fka" D:\Inbox\a.jpg   # the same for single files, wherever they are in the archive
fka add "E:\Archive\My film.dra.fka" D:\Music --into MediaFiles   # adds more files; if names already exist, choose --replace or --leave
fka remove "E:\Archive\My film.dra.fka" "MediaFiles\old.mov"      # deletes a part; the previous archive is kept as "My film.dra (before).fka"
fka estimate D:\Photos               # packs a few files to see how much you would save
```

| Option | What it does |
|---|---|
| `--gpu` | Lets [the graphics card](#graphics-card) pack RAW photos and R3D and ProRes videos, and restore the photos |
| `--card NAME` | Uses a certain graphics card. `fka cards` lists them all |
| `--fast-video` | Packs R3D and ProRes videos with [the faster method](#faster-r3d-and-prores) |
| `--copy` | Copies files that would not get smaller to the folder given with `-o`, unchanged |
| `--threads N` | Sets the number of processor threads (0 = all) |
| `--low` | Gives other programs priority |
| `--skip` | Skips files that are already done |
| `--no-repair` | Packs without repair data |
| `--smallest` | Packs H.264 and H.265 videos with the slower method, which makes them slightly smaller |
| `--smallest-jpeg` | Packs JPEG photos with the slowest method, which makes them smaller |
| `--types arw,jpg` | Takes only these file types from folders |

Run `fka` without arguments to see all commands and options.

### Linux

There is [a beta for Ubuntu and Debian](../README.md#linux-beta), with the window and the command line. On other systems, you have to [build it yourself](building.md#linux). It needs a 64-bit Intel or AMD processor. The window has been tested on Ubuntu 26.04 with GNOME, and the command line on Ubuntu 24.04 too. The files are the same as on Windows: what you pack on one system can be restored exactly on the other.

Missing in the window on Linux:

- dragging files out of the window. Use the buttons to restore them;
- the right-click menu in the file manager. Double-clicking `.fka` files works;
- the Lightroom plug-in, because Lightroom doesn't exist for Linux.
- In the beta 1.18.0 on **Ubuntu 24.04**, files that you drop on the window are refused. Use the buttons to add them. This will work in the next version for Linux.

Dropping files on the window needs the package `tkdnd`, which the package manager normally installs with Fotarka.

Also different on Linux:

- **Names:** Linux allows names that Windows doesn't, such as `a:b.jpg`, or `A.jpg` and `a.jpg` in the same folder. Single files with such names can be packed. Archives of folders can't contain them, because they couldn't be restored on Windows. Fotarka tells you which name is the problem, and makes no archive.
- **Dates:** the date of the last change is kept and restored. The date on which a file was created is stored in archives, but Linux can't set it.
- **Rights:** a read-only file is read-only again after restoring it from an archive. Other rights are not kept, such as the right to run a script. Links are refused.
- **Stopping:** press <kbd>Ctrl</kbd>+<kbd>C</kbd>. Fotarka removes what is unfinished and then ends. The exit code is 130.
- **Trash:** originals go to the Trash instead of the Recycle Bin. Files on servers, and on disks that can't have a Trash, stay where they are.
- The settings are in `~/.config/fotarka`.
- **The graphics card** uses Vulkan, as on Windows. This has not been tested with a real card on Linux yet.

### macOS

There is no version to download yet. You can [build the app and the command-line program yourself](building.md#macos), for Apple and Intel processors. They need macOS 11 or later on Apple processors, and 10.15 or later on Intel. The files are the same as on Windows and Linux: what you pack on one system can be restored exactly on the others.

The window has only been tested by programs, on macOS 26, and not yet by a person on their own Mac.

Missing in the window on macOS:

- dragging files out of the window. Use the buttons to restore them;
- a right-click menu and previews in the Finder. Double-clicking `.fka` files works, and so does dropping files on the window or on the icon in the Dock;
- the Lightroom plug-in;
- screen readers such as VoiceOver don't hear the names of buttons and lists.

What is different on macOS:

- **Names:** archives of folders can't contain names that Windows doesn't allow, such as `a:b.jpg`. Fotarka tells you which name is the problem, and makes no archive.
- **Dates:** the date of the last change and the date on which a file was created are both kept and restored.
- **Rights:** a read-only file is read-only again after restoring it from an archive. Other rights, tags and comments from the Finder are not kept. Links are refused.
- **Stopping:** press <kbd>Ctrl</kbd>+<kbd>C</kbd>. Fotarka removes what is unfinished and then ends. The exit code is 130.
- **Speed:** on Apple processors, Fotarka doesn't use their fastest instructions yet.
- **The graphics card** is not used.
- **Trash:** originals go to the Trash instead of the Recycle Bin, also on other disks. What can't go there stays where it is, such as files on many servers.
- **Permission:** macOS asks once whether Fotarka may read folders such as Desktop, Documents and Downloads, or other disks.
- The settings are in `~/Library/Application Support/Fotarka`.

## Options

- **Options...** sets the viewer, quick previews, how many photos are prepared in advance, thumbnails, processor use, disk space, the file types to take from folders, and light or dark colours.
- These options also apply when you double-click a `.fka` file in Explorer.
- If you move the program to another folder, select it again with **Tools > Versions and Windows**.
- **Tools > First setup** shows the most important choices in one window. It opens by itself the first time you start Fotarka. A tip also shows you once where to find Fotarka in the right-click menu. **Tools > Tip: the right-click menu** shows it again.
- **Tools > Look for a new version** opens the download page in your browser. Fotarka itself never goes online.
- **Screen readers:** buttons, lists, fields and messages have names, and nearly everything works with the keyboard. This has been tested with the interfaces that NVDA, JAWS and Narrator use,
  but not yet by someone who depends on a screen reader. Please tell us if something is missing.

## Several versions

If Fotarka is already installed, the installer asks what you want to do:

| Choice | What happens |
|---|---|
| Update it | The new version replaces the old one |
| Install separately | The new version gets its own folder, Start menu entry and uninstaller, for example "Fotarka 1.3.0". Windows keeps using the other version unless you choose otherwise |

Your options and statistics are kept either way, and all versions share them.

**Tools > Versions and Windows** sets which version Windows uses. You can choose separately for:

- double-clicking, thumbnails, the right-click menu and dragging from Explorer
- the `fka` command (PATH)

Good to know:

- If a version was added to the PATH for all users, Windows asks for administrator rights to change that.
- Make this choice in version 1.3.0 or later. If you open an older version while a newer one is installed, it takes over dragging until you sign in again. When it closes, it can also switch off the viewer in the shared options.
- The Lightroom plug-in keeps using the version in which you set it up. So do scheduled tasks of versions before 1.18.0.
- If you remove the version that Windows uses, choose another one there.
- Later installers update the normal installation, not one that was installed separately. Remove a separate version yourself when you no longer need it.
- For scripts: `/VERYSILENT` updates the installed version, and `/VERYSILENT /SEPARATE` installs the new one separately.

## Speed

For RAW and JPEG photos compared with other programs, see [What it saves](savings.md#speed-compared-with-other-programs). These are the times for videos and PNG files on a computer with 16 threads:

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

- Fotarka first tries five short parts of a long H.264 or H.265 video. If the video would not get 3% smaller, it is left as it is after a few seconds.
- **Smallest files for H.264 and H.265 videos** (Options > Compressing) uses the method of versions before 1.4. The files are 0.1 to 0.3% smaller, but packing takes about 1.4 times as long.
- H.264 and H.265 videos in MXF files, such as those from Sony XAVC cameras, are packed since version 1.18.0. Earlier versions left them as they are, but versions since 1.4 can open the packed files.
- Versions before 1.4 can't open H.264 and H.265 videos that were packed with the current, faster method. They say that a newer version is needed. Photos and other videos are not affected.
- **Smallest files for JPEG photos** (Options > Compressing) makes JPEG photos another 5 to 7% smaller. Packing takes about 10 times as long, and opening them is slow too: about one second per MB. Use it for photos that you want to keep but rarely look at.
- Versions before 1.5 can't open packed ProRes RAW videos, and they say so. Versions before 1.6 can't open files that use the methods introduced in 1.6:
  JPEG photos packed with the option above, many PNG files (such as those written by Windows 11), many small files, H.265 videos from Nikon Z cameras, compressed RAW photos from Canon (CR3), Fujifilm, Panasonic, OM System and Pentax cameras, and archives of folders.
- If Fotarka has no method for a certain kind of video, and general methods don't help either, the list says that it is **not supported yet**.
- Files that end in `.ts` are only accepted if they are videos, because source code often uses this ending as well. Fotarka does not pick up `.mod` videos from folders. To pack one, name the file on the command line.
- HAP Alpha, HAP Q and interlaced ProRes are packed with a general method.

### Faster R3D and ProRes

**Options > Processor and disk > Faster method for R3D and ProRes videos** does not need a graphics card. It is off until you switch it on. On the command line, use `--fast-video`.

- On the test computer, long videos were packed about 4 to 5 times as fast, and shorter ones about 3 times as fast. Restoring them took about a fifth of the time. [Measurements](savings.md#r3d-and-prores-videos)
- R3D and ProRes 422 files become one or two percentage points larger than with the usual method, and ProRes 4444 files become smaller.
- **Versions before 1.15 can't open these files**. They say that a newer version is needed.
- This is the same method that [the graphics card](#graphics-card) uses, and it works for the same videos. It does not work for ProRes RAW, interlaced ProRes and R3D files from the Nikon ZR. If the graphics card is switched on, R3D and ProRes videos are always packed with this method, and the card helps.
- It is just as safe: every part is restored and compared before it is saved.

### Graphics card

<img src="options-dark.png" width="612" alt="The options for the processor and the graphics card">

**Options > Processor and disk > Use the graphics card for RAW photos, R3D and ProRes** is off until you switch it on. Below it, you see which card was found. If there are several, each card has its own box.

**What it works for**

- **RAW photos** with the usual colour pattern (Bayer) and at least 4 megapixels, if they are uncompressed or losslessly compressed: Sony ARW, Hasselblad 3FR, Nikon NEF, Canon CR2 and CR3, Pentax PEF, Olympus ORF, Fujifilm RAF, Panasonic RW2, DNG and others. Only Hasselblad, Sony and DNG files have been tested with real photos. The others were tested with generated files.
- **R3D videos** from cameras such as the RED KOMODO and V-RAPTOR, and **ProRes videos** from Proxy to 4444 XQ, since version 1.15. It does not work for ProRes RAW, interlaced ProRes and R3D files from the Nikon ZR.
- All other files are packed by the processor, as before. This includes JPEG photos, other videos and pictures, Sony ARW and Nikon NEF files with lossy compression, Canon CR3 files with C-RAW, Fujifilm X-Trans photos, and some Panasonic RW2 files.
- Photos of more than 134 megapixels are packed by the card since version 1.13.

**Speed and size**

- On the test computer, a batch of such photos is packed about 6 to 7 times as fast. Checking and restoring are faster too. For a single photo, the difference is small. [Measurements](savings.md#with-the-graphics-card)
- A long R3D or ProRes video is packed about 6 to 7 times as fast on that computer, and restored 5 to 6 times as fast. Clips of less than 100 MB gain less: they are packed about 4 times as fast. [Measurements](savings.md#r3d-and-prores-videos)
- Photos end up about the same size: large ones range from slightly smaller to about 1% larger, and small ones are up to 5% larger. R3D and ProRes 422 videos become one or two percentage points larger, and ProRes 4444 videos become smaller.
- For videos, the card only helps with packing. Restoring them is faster too, on every computer, because the new method suits the processor better.
- DNG files from Lightroom's noise reduction ("Enhanced-NR") consist mostly of data that is already compressed. They get only about 3% smaller, and the card does not make them faster.

**Safety and compatibility**

- **It is just as safe:** the processor checks every file against your original before it is saved, and the repair data is the same. If the card can't do the work, or makes a mistake, the processor takes over.
- **Versions before 1.12 can't open photos that were packed this way, and versions before 1.15 can't open such R3D and ProRes videos.** They say that a newer version is needed. Newer versions open them on every computer, even without a graphics card.
- If you switched the card on for your photos before version 1.15, it now packs these videos too.
- Files that you have already packed stay as they are. Without this option, new files are the same as those of version 1.11, except that DNG and similar photos that store 12 or 14 bits in two bytes may get smaller.
- Version 1.12.0 did not use the card for photos that store 12 or 14 bits in two bytes, such as those from the Sony A7 III. Version 1.12.1 and later do. The files that 1.12.0 made from such photos are fine.
- It has been tested with an NVIDIA GeForce RTX 5070 Laptop and with the AMD Radeon 780M that is built into a Ryzen processor. Intel graphics have not been tested.

**How to see whether it is used**

- The list says "Compressed by the graphics card", and the line at the end says how many files the card packed.
- In Task Manager, the card is about half busy. Choose "Compute" above one of its graphs, or it may show only a few percent. The processor stays at or near 100%, because it reads, checks and saves every photo and packs the previews, and the card has to wait for that.
- Since version 1.13, the card works on up to three photos at once, and the processor needs about a third less time for its part. The files are the same as before.

**Several cards**

- At first, only the best card is ticked. A separate card is preferred to one that is built into the processor. Tick more cards to use them at the same time.
- Each photo is packed by one card. A slower card only gets a photo when too many are waiting for the faster ones. The line at the end says how many photos each card packed. If a card fails, another one takes over its photos.
- This helps most if you have two cards that are about equally fast. On the test computer, it did **not** help: 62 photos took 7.1 to 7.4 seconds with the GeForce and the Radeon together, and 6.9 to 7.9 seconds, mostly 7.0, with the GeForce alone. The processor has to check every photo, and a card that is built into it takes some of its power and memory. Two separate cards have not been tested.
- The files can differ in size by a few hundredths of a percent, depending on which card made them. They can all be restored exactly.
- On the command line, `fka cards` lists all cards, and `--card NAME` uses one of them. Repeat the option to use several.

## Where things are kept

| What | Where |
|---|---|
| Options | `%APPDATA%\Fotarka\settings.txt` |
| Paired phones, the password for cameras, and what was received | `%APPDATA%\Fotarka\phones.json` and files beginning with `phone_` |
| Reports of saved tasks | `%APPDATA%\Fotarka\reports` |
| Error log of the program window | `%APPDATA%\Fotarka\errors.txt` |
| Photos you opened | `%TEMP%\Fotarka View` |
| Files restored for other programs | `Fotarka cache` next to the packed files, or the location you chose |

## Coming from ARW Packer

Before version 1.0, Fotarka was called ARW Packer (v0.1 to v0.13).

- Files that end in `.arwz` still work as before. **Tools > Rename .arwz files to .fka** gives them the new ending if you like. Only the name changes.
- ARW Packer v0.13 can open new files if you rename them from `.fka` to `.arwz`. So can v0.11 and v0.12, if the files were packed without repair data. This does not apply to files that use a newer method.
- The first time you start Fotarka, it takes over the options, statistics and the list of tasks. Scheduled tasks of ARW Packer keep starting ARW Packer. ARW Packer itself stays installed until you remove it.
- An existing `ARWZ cache` folder stays in use, because the Lightroom catalog refers to the photos in it.
