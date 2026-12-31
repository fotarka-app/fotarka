# Test report: stability of version 1.17.2

On December 31, 2026, Fotarka was tested for a day with one goal: to make it crash, lose data or stand still. This page says what was done, what was found, and what could not be tested.

> [!NOTE]
> The tests were written and run by the same AI (Claude) that wrote the program. They are thorough, but they don't replace an independent review. Keep another backup of files that you can't replace.

**Computer:** Windows 11, AMD Ryzen 7 7840HS with 16 threads, 62 GB of memory, NVIDIA GeForce RTX 5070 Laptop GPU and AMD Radeon 780M.

## In short

- The tests found **about 30 problems**, and 5 of them were serious. They are corrected in version 1.17.2, except the last one, a window that stays in memory. It is corrected in version 1.18.0.
- **Microsoft Defender blocks version 1.17.2 when it is used for scheduled tasks.** Version 1.18.0 no longer uses them. See [below](#scheduled-tasks-and-microsoft-defender).
- After the corrections, no test with the final version lost or damaged a file.
- In these tests, packing, restoring, archives and backups never changed an original. There was one exception, on the command line only: see the first serious problem below.

## Serious problems that were found

| Problem | When it happened | Now |
|---|---|---|
| `fka preview` and `fka watch` could replace or delete an existing file | Only on the command line, if you gave the name of an existing file as the place to write to | They refuse to do this |
| Making an archive could stand still for ever | Often with 1 to 3 processor threads, very rarely with more | It can't happen any more. 113 kinds of files and 17 kinds of work were repeated with a single thread |
| Files that had just been added to an archive could be missing | If another window added repair data to the same archive at the same moment. In a test made for this, it happened in 62 of 185 rounds | 0 of 1,357 rounds |
| Two names that differ only by a space or a dot at the end were mixed up | Only with files from other systems, such as a Mac. Windows programs can't make such names | Archives and backups keep both exactly |
| Packing with the graphics card could stand still for minutes | If a part of another program, such as the screen recorder OBS, got stuck in the graphics driver | Such parts are kept out. If the card doesn't answer, the processor does the work |

The [release notes of 1.17.2](https://github.com/fotarka-app/fotarka/releases/tag/v1.17.2) list the other corrections.

## What was tested

### Damaged files

Files of every supported kind were damaged at random: single bits, missing parts, wrong numbers in their headers. They were then packed, restored and compared. Packed files and archives were damaged in the same way and opened.

| Test | Amount | Result |
|---|---|---|
| Damaged photos, videos and other files, packed and restored | 9,140 files | Every packed file was restored exactly |
| Damaged `.fka` files and archives, opened, checked and restored | 15,088 files | Damage was reported. No wrong file was ever restored as a good one |
| Damaged files for the thumbnails in File Explorer | 1,788 files | No crash |

Of these, 3,030 files and 3,340 packed files were tested with the final code, half of them with the graphics card. The program that did this work also checked every calculation for overflow.

### Programs killed and disks that fail

| Test | Amount | Result |
|---|---|---|
| The engine, the window, backups and archive changes ended by force in the middle of their work | More than 500 times | No damaged file. Existing files were never affected |
| A disk that is full, disconnected, or returns wrong data while packing | 363 faults | Every fault was reported. No damaged file was left |
| The same while making a backup | 453 faults in 1,192 backups with the final version, 136 before | The same |

### Archives

| Test | Amount | Result |
|---|---|---|
| Long chains of random changes (add, replace, remove, add repair data, kill), compared with a list of what must be in the archive after every step | More than 400 archives | Always the same as the list |
| 2 to 6 programs that work on the same files or archive at the same moment | About 2,500 rounds | One problem, corrected as described above. None since then |

### Windows

A program clicked, typed and dropped files at random in every window, and sometimes ended the engine behind the window's back.

| Test | Amount | Result |
|---|---|---|
| Random use | 65,566 actions | No crash. One error message that was not needed, corrected |
| Lists with 100,000 photos, and statistics of 1,000,000 files | | Three places where the window stood still for seconds or minutes, corrected |
| Starting under bad conditions: settings that are missing, damaged or locked, no temporary folder, a server that doesn't exist | 28 cases | The program starts, or says what is wrong |
| 10,000 photos in one go, packed as an archive, compared and restored | 10,000 files | All identical, and the memory stayed at about 115 MB |
| One window that packs, restores and opens other windows again and again | 301 rounds in 25 minutes | In 1.17.2, every closed archive window stays in memory until the program is ended, about 2 MB each. With the correction in 1.18.0, the memory stays at 41 MB |
| Three real network drives that never answer | 5 cases | The window opens in about a second and doesn't freeze |

### Installer

| Test | Result |
|---|---|
| Installing and uninstalling, three times in a row | Exactly the right files, and nothing left afterwards |
| Updating from 1.0.0, 1.4.0, 1.9.0, 1.12.0 and 1.17.1 | Exactly the same files as a new installation |
| Setups and uninstallers that were ended by force at 6 different moments, and an installation with missing and damaged files | Running the setup again repairs everything |
| Uninstalling while Fotarka is open or Windows holds on to its files | It asks first, or removes everything |

### Real files

Copies of photos and videos from a real computer were packed, restored and compared. The originals were only read.

| Test | Amount | Result |
|---|---|---|
| Single files with 39 different file name extensions, up to 1.5 GB each | 1,649 files, 10.4 GB | 1,143 files were packed to 6.2 GB and restored exactly. The other 506 can't be made smaller and were left as they are |
| Whole folders packed as archives, compared, changed and restored | 16 folders, 5,566 files, 2.3 GB | 0.96 GB. All files identical |

### Test suites

The [test suites](../tests) of the project were run on the finished program. 29 of the 30 suites passed completely, 1,023 checks in all. The 30th one, for looking into archives, stood still at the test that drags files out: three network drives of the test computer never answer, and File Explorer's part of Windows waits for them. The same code had passed all 55 checks of that suite earlier on the same day. They use only generated files, so anybody can [run them](building.md).

### Scheduled tasks and Microsoft Defender

This was the last test. A copy of the program created four real scheduled tasks. When Windows started one of them, Microsoft Defender blocked the program (`Behavior:Win32/Persistence.A!ml`), and quarantined that copy and the four tasks. Afterwards it also marked other copies of exactly the same file. Photos and `.fka` files were not touched, and nothing was restored from quarantine.

The same had happened with version 1.1.1. Malware uses scheduled tasks too, and Fotarka is not signed, so Defender can't know that this one is wanted. **Since version 1.18.0, Fotarka therefore doesn't use scheduled tasks any more.** Tasks can still be saved and started by hand. If you have an older version, don't use its scheduled tasks.

## What was not tested

- **Installing for all users of a computer.** This needs administrator rights, which were not available. The installation for one user was tested.
- **Other computers.** Everything was tested on one computer, with one version of Windows.
- **Use by hand.** The windows of the final version were operated by test programs, not by a person.
- **The Lightroom plug-in in this version.** The plug-in of an older version still loads and shows its commands in Lightroom Classic. Archiving and bringing back photos was not repeated.
- **A real power failure.** Programs were ended by force instead, and disk faults were simulated.
