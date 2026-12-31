One free app for everyday files. Tools work without the internet unless connecting is their purpose, and nothing connects until you ask or turn it on. Your files stay on your computer unless you choose to send them. Results are saved as a copy unless you choose Replace. No account or usage tracking is required.

## New in 1.5.0

Move work between the studios, check it before it changes and take it back afterwards.

**Studios**

- **Document Studio:** save one letter per person in a folder and go on after a stop. Keep your own templates and reusable text, place words around a picture and check a saved copy.
- **Spreadsheet Studio:** check every sheet of a workbook, find the formulas that use a cell on any sheet, print charts and put cells back from an earlier file.
- **Notes & Reminders:** restore a backup after seeing what would change, copy files into the notebook and make follow-up tasks from a table.
- **JSON Studio and API Studio:** check large JSON files, keep chosen replies and conversations, listen to GraphQL subscriptions and test signed webhooks.

**Between the studios**

- **Send to:** what you send is checked for its size first, and **Undo sending** takes it back.
- **Refresh:** bring new rows into a sheet, a document or a note. You see the difference first and can go back to earlier values.
- **Scans:** turn a scanned table into cells and correct them beside the page.

**Everywhere**

- Home can offer the tabs of your last day. Nothing opens by itself.
- Browser Reader Mode is back on Linux, Mac and Windows. It starts off for new users. After an update straight from 1.3.0 or 1.3.1, where it was on by default, it stays on. Reading pages on Windows and Mac still needs a check on a real computer.
- Menus show their shortcuts, and more can be done without dragging.

**Results you can rely on**

- **PDFs:** attached files stay when documents are joined, or the result names what is missing. PDF to Word, Excel and text reads tables, chapter headings and slightly tilted scans better.
- **Spreadsheets:** type below and beside the data. Formulas without saved results are calculated. Numbers of ODS files stay numbers.
- **After a crash:** picture edits and unfinished forms come back too.
- **ZIP files:** files keep their dates.

**Before upgrading from 1.3.0 or 1.3.1:** Save important Browser drafts and any articles you sent to Markdown Studio as files, then close Browser before installing the update. Your Browser setting and saved bookmarks carry over across updates, and you can disable or re-enable Browser anytime in **Settings → Manage Features**.

## Download

One file for each system. Check it against the checksum on this page before you open it.

| Your computer | Download | Size | Then |
| --- | --- | --- | --- |
| **Windows 10 or 11** | [**Download for Windows** (.exe)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.5.0/QuireHut-windows-x64-setup.exe) | about 443 MB | Open the file. Everything is included, and set-up needs no internet |
| **Mac with Apple silicon** (M1 or later) | [**Download for Apple silicon** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.5.0/QuireHut-macos-apple-silicon.dmg) | about 137 MB | Drag the application to *Applications* |
| **Mac with Intel** | [**Download for Intel Mac** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.5.0/QuireHut-macos-intel.dmg) | about 147 MB | Drag the application to *Applications* |
| **Linux** (recent, 64-bit) | [**Download for Linux** (.AppImage)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.5.0/QuireHut-linux-x64.AppImage) | about 235 MB | Allow the file to run under *Properties*, then open it |

Not sure which Mac you have? Open **Apple menu → About This Mac**. "Chip: Apple" means Apple silicon.

The other files in the list below are for updates and for checking. You don't need them.

## The first start

Windows and macOS may display an unknown publisher warning. Keep your system's protections turned on and check the file's SHA-256 checksum against [SHA256SUMS.txt](https://github.com/golam-sorwar/QuireHut/releases/download/v1.5.0/SHA256SUMS.txt) from the same release before opening it.

- **Windows (PowerShell):** `Get-FileHash .\QuireHut-windows-x64-setup.exe -Algorithm SHA256`
- **macOS (Terminal):** `shasum -a 256 QuireHut-macos-apple-silicon.dmg` (or `QuireHut-macos-intel.dmg`)
- **Linux (Terminal):** `sha256sum QuireHut-linux-x64.AppImage`

Continue only if the checksum matches, you trust the source and your device policy allows it. Stop if your system detects malware or a damaged file.

- **Windows:** at *Windows protected your PC*, choose **More info**, then **Run anyway**.
- **Mac (disk image):** drag **QuireHut** into *Applications* and open it once. At *"QuireHut" Not Opened*, choose **Done** (not *Move to Trash*). Then open **System Settings → Privacy & Security**, scroll down and choose **Open Anyway**.

**When to stop:** do not open the file if its SHA-256 does not match `SHA256SUMS.txt`, if you downloaded it from an unfamiliar source, or if your system reports a different warning such as malware. See the [download safety guide](https://github.com/golam-sorwar/QuireHut/blob/main/docs/download-safety.md) and the [install guide](https://github.com/golam-sorwar/QuireHut#install).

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
