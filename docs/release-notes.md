One free app for everyday files. Tools work without the internet unless connecting is their purpose, and nothing connects until you ask or turn it on. Your files stay on your computer unless you choose to send them. Results are saved as a copy unless you choose Replace. No account or usage tracking is required.

## New in 1.4.0

Take and mark pictures of your screen, do more in the studios and free more space with Computer Care. Version 1.3.3 was never published, so its repairs are here too.

**Screen pictures**

- **Take:** on a Mac, draw an area on a still picture of the screen, adjust its edges or take the whole screen. On Windows and Linux, you choose what to share in the picker of the system.
- **Mark:** add arrows, shapes, text and numbers, and change them later. Put a frame and background around a picture.
- **Cover:** hide private details by hand. Every copy you save or share leaves out what is covered. The original stays in your library until you choose **Remove hidden parts for good**.
- **Pin:** keep up to 20 pictures above other windows.
- **Library:** give pictures a title, tags and a star, and find them again. Bring back a discarded one for ten seconds.

**Studios**

- **Document Studio:** add footnotes, captions and cross-references to a Word copy. Letters can include a paragraph only for the people it concerns.
- **Spreadsheet Studio:** go to a range and check its cells before you fill or clear them. Find the formulas that use a cell.
- **Notes & Reminders:** see your week, filter tasks by tags and move a task with its subtasks. Back up notes and their pictures in a ZIP, which is not encrypted.
- **JSON Studio and API Studio:** check data against a saved schema, collect the pages of an answer in one table and replay mock answers in order.

**Computer Care**

- Open any folder from **Space** and move things from your own folders to Trash after you confirm.
- Find copies, similar photos and videos, old caches and project builds. On a Mac and for personal Flatpaks, also find files left by removed apps. You check everything first.
- Turn your own login items off and on. A **weekly check** of your drives is there if you turn it on, and it deletes nothing.

**Repairs**

- **Interrupted batches:** when you resume a batch from Home or the command line, earlier files and results stay as they are. If a name is taken, **Replace** saves a numbered copy instead. Finished and cancelled items are not repeated.
- **Recovered scans:** a scan that cannot open stays available, so you can try again.
- **Recovery copies:** if QuireHut cannot clear them, it warns you and tries to restore the previous setting. Some copies may already be gone.

**Before upgrading from 1.3.0 or 1.3.1:** Save important Browser drafts and any articles you sent to Markdown Studio as files, then close Browser before installing the update. Your Browser setting and saved bookmarks carry over across updates, and you can disable or re-enable Browser anytime in **Settings → Manage Features**.

## Download

Sizes below are approximate (those of 1.3.2). Verify the actual file size and checksum on the release page before installing.

| Your computer | Download | Approx. size | Then |
| --- | --- | --- | --- |
| **Windows 10 or 11** (not sure, or no internet) | [**Download Full offline** (.exe)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.4.0/QuireHut-windows-x64-setup.exe) | ~442 MB | Open the file |
| **Windows 11**, or 10 with WebView2 | [**Download Standard** (.exe)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.4.0/QuireHut-windows-x64-standard-setup.exe) | ~143 MB | Open the file |
| **Mac with Apple silicon** (M1 or later) | [**Download for Apple silicon** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.4.0/QuireHut-macos-apple-silicon.dmg) | ~136 MB | Drag the application to *Applications* |
| **Mac with Intel** | [**Download for Intel Mac** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.4.0/QuireHut-macos-intel.dmg) | ~146 MB | Drag the application to *Applications* |
| **Ubuntu 24.04, Debian 13** or later | [**Download for Ubuntu and Debian** (.deb)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.4.0/QuireHut-linux-x64.deb) | ~137 MB | `sudo apt install ./QuireHut-linux-x64.deb` |
| **Other recent Linux** | [**Download the AppImage**](https://github.com/golam-sorwar/QuireHut/releases/download/v1.4.0/QuireHut-linux-x64.AppImage) | ~233 MB | `chmod +x` the file and open it |
| Linux x64 with GTK 3 and Python 3 (PyGObject) | [Graphical setup (.tar.gz)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.4.0/QuireHut-linux-x64-setup.tar.gz) | ~233 MB | Extract the archive, then run `python3 QuireHut-Setup/install.py` |

Both Windows files install the same app. Standard uses the Microsoft WebView2 already on the PC. If it is missing, Standard says so and changes nothing.

Not sure which Mac you have? Open **Apple menu → About This Mac**. "Chip: Apple" means Apple silicon.

## Supporting files

The release has 18 files. Everyday users only need one installer above plus [SHA256SUMS.txt](https://github.com/golam-sorwar/QuireHut/releases/download/v1.4.0/SHA256SUMS.txt) to verify it. The release also includes:

- **Update packages and signatures** (`QuireHut-macos-apple-silicon.app.tar.gz`, `QuireHut-macos-intel.app.tar.gz`, `latest.json` and the six `.sig` files) used by **Settings → Updates**.
- **Source archive** (`QuireHut-media-source.tar`) containing the corresponding source for bundled media engines.

## The first start

Windows and macOS may display an unknown publisher warning. Keep your system's protections turned on and check the file's SHA-256 checksum against [SHA256SUMS.txt](https://github.com/golam-sorwar/QuireHut/releases/download/v1.4.0/SHA256SUMS.txt) from the same release before opening it.

- **Windows (PowerShell):** `Get-FileHash .\QuireHut-windows-x64-setup.exe -Algorithm SHA256` (or `QuireHut-windows-x64-standard-setup.exe`)
- **macOS (Terminal):** `shasum -a 256 QuireHut-macos-apple-silicon.dmg` (or `QuireHut-macos-intel.dmg`)
- **Linux (Terminal):** `sha256sum QuireHut-linux-x64.deb` (or the `.AppImage` / `.tar.gz` you downloaded)

Continue only if the checksum matches, you trust the source and your device policy allows it. Stop if your system detects malware or a damaged file.

- **Windows:** at *Windows protected your PC*, choose **More info**, then **Run anyway**.
- **Mac (disk image):** drag **QuireHut** into *Applications* and open it once. At *"QuireHut" Not Opened*, choose **Done** (not *Move to Trash*). Then open **System Settings → Privacy & Security**, scroll down and choose **Open Anyway**.

**When to stop:** do not open the file if its SHA-256 does not match `SHA256SUMS.txt`, if you downloaded it from an unfamiliar source, or if your system reports a different warning such as malware. See the [download safety guide](https://github.com/golam-sorwar/QuireHut/blob/main/docs/download-safety.md) and the [install guide](https://github.com/golam-sorwar/QuireHut#install).

## New in 1.3.2

**Before upgrading from 1.3.0 or 1.3.1:** Copy the addresses you need from Browser. Save important drafts and any articles you sent to Markdown Studio as files. Then close Browser before installing the update.

Versions 1.3.0 and 1.3.1 enabled Reader Mode by default. Public releases after 1.3.1 disable Browser, including Reader Mode, on every system. Your bookmarks, saved tab addresses and preferences stay on this device. You can’t manage them in Browser after the update, and they won’t transfer to another browser automatically.

- Browser drafts in 1.3.0 and 1.3.1 are temporary. This update cannot recover them. Writing Assistant remains available for offline edits in Markdown Studio.
- Choosing Quit a second time does not confirm **Close anyway**. With **Keep unfinished work** on, QuireHut offers retained recovery copies after an unexpected shutdown. If it cannot clear recovery copies, it tells you and keeps the previous setting.
- The webhook inbox requires a new token each time you start it. Use **Copy token** and send it in the **X-QuireHut-Token** header from your local test client. Local mail and mock services reject requests carrying browser information.

## New in 1.3.1

Repairs after a careful second look at 1.3.0. There are no new tools. If you have 1.3.0, this update is worth installing.

- **Your work:** text you are still typing in a cell stays in its own row. An open quick note is saved before an update or a Quit from a menu. If it can't be saved, QuireHut stays open and says so. Closing asks about unsaved work again after a note could not be saved.
- **Document Studio:** page numbers keep headers and footers on even pages, and keep how later sections count. A section break after a cover page can be saved. Editing a header keeps its content controls around words.
- **Spreadsheet Studio:** a new table in a sheet with buttons or tick boxes from Excel is written where the file format wants it. Making ordinary cells of a table also takes away its slicers and its link to a source. In a sheet with more than 20,000 groups, grouping rows keeps the later ones.
- **Notes & Reminders:** picture and link tools work from the keyboard. An import says when a long footnote was shortened or a moving picture stands still.
- **Email Sandbox:** a message with comments that never close no longer takes half a minute to open.
- **History:** **Clear history** says that saved spreadsheet views go too, and **Clear private notes** leaves them alone.

The repaired files were checked with LibreOffice and other readers, not with Word or Excel.

## New in 1.3.0

Write documents, work in spreadsheets and keep notes in the same offline app as your PDFs. This version has everything since 1.1.0. Version 1.2.0 was never published.

**Studios**

- **Document Studio:** write in Word files with page breaks, headers and footers in view. The first change makes a copy, and the original stays as it is. Start from a letter, report, minutes, CV or invoice.
- **Spreadsheet Studio:** edit Excel files with formulas, charts, tables, pictures, colour rules and filters. Check the pages before you print. CSV and ODS files open too.
- **Notes & Reminders:** keep Markdown notes in a folder you choose, with tasks, reminders, pictures and links. Import Word, Excel, PowerPoint, PDF, web and text files.
- **Send to** and **Add to note** move work between the tools.

**Browser and Writing Assistant**

- Read public web pages in **Reader Mode**, without site scripts or cookies. Use private tabs, bookmarks and two tabs side by side. Reading pages on Windows still needs a check on a real computer. Open sign-ins and interactive sites in your usual browser.
- Rephrase selected text with simple offline edits, or choose a local Ollama model you installed. You check every suggestion first.

**PDFs, pictures and batches**

- Read long and scanned PDFs more smoothly with less memory. Continue where you stopped and keep private notes that leave the PDF unchanged.
- Compare a compressed PDF with the original before you save it. Choose and reorder pages while merging.
- Press **Space** to preview a file. Try a batch on one file first and retry only the files that failed.
- Export large AVIF pictures faster.

**Developer Tools**

- **API Studio:** build, test and compare requests, run a mock server and catch webhooks on this computer. Requests to other servers stay off until you allow them.
- **Email Sandbox** queues large messages from several senders and reads more international names. Each tool loads when you choose it, so Developer Tools opens faster.

**Reliability and privacy**

- Unfinished documents and spreadsheet edits can be recovered. Saving waits for an edit that is still finishing.
- Previews of mail and designs can no longer lead away from the app.
- On Windows, choose the smaller Standard installer if the PC already has WebView2.

To update, open **Settings → Updates** or install over your existing version.

[Every change](https://github.com/golam-sorwar/QuireHut/blob/main/CHANGELOG.md)

## What it does

- **Edit PDFs:** rewrite paragraphs in their own fonts when available (or a similar font with a warning), and move, resize, restyle or delete text, pictures and shapes
- **Work with PDFs:** compress toward a target size, comment, fill forms, redact, merge, split, protect, sign, compare and extract tables to Excel
- **Scans and OCR:** straighten phone photos, clean scans and recognise text in 60 languages
- **Pictures:** resize, compress toward a target size, crop, adjust, remove backgrounds and convert
- **Documents, spreadsheets and notes:** write in Word copies, edit Excel files and keep Markdown notes with reminders
- **Conversion:** Office, web and Markdown files to PDF, and PDF to Office formats
- **Markdown:** write, check and publish documents with diagrams and formulas
- **Video and sound:** convert, trim, crop, compress, or save the sound of a video
- **Tables, folders and capture:** compare data and folders, and take pictures or recordings of the screen
- [Developer Tools](https://quirehut.golamsorwar.com/developer-tools.html) includes JSON Studio, text and web utilities, log and traffic inspection, local email testing and barcode creation.
- **Writing Assistant:** rephrase selected text in Markdown Studio with rules on this computer
- **Many files at once:** batches, recipes and a command line

## Good to know

This is an early version, tested most on Linux. On Windows and Mac, an automatic check installs it, converts files and opens it, but nobody has used it there by hand yet. The update feed and signed downloads are checked automatically. End-to-end updates on real Windows, Linux and macOS machines still need testing. Screen capture and the microphone have not been tried on real computers. HEIC pictures open on Linux; on Windows and Mac they need the codec of the system, which has not been tried yet. Interactive websites are not part of the installers. Spreadsheet and document copies keep parts they can’t edit, but check a saved copy in Excel or Word before you rely on it. Keep copies of important files, and see the [known limits](https://github.com/golam-sorwar/QuireHut/blob/main/docs/limitations.md).

[Help](https://github.com/golam-sorwar/QuireHut/blob/main/docs/help.md) · [Changes](https://github.com/golam-sorwar/QuireHut/blob/main/CHANGELOG.md) · [Report a problem](https://github.com/golam-sorwar/QuireHut/issues/new/choose)
