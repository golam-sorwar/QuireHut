One free app for everyday files. Tools work without the internet unless connecting is their purpose, and nothing connects until you ask or turn it on. Your files stay on your computer unless you choose to send them. Results are saved as a copy unless you choose Replace. No account or usage tracking is required.

## New in 1.6.0

Computer Care shows what it would change, asks before anything moves and lets you take moves back.

**Clean up**

- **One page to review:** see what would move, what stays and why, and what needs the Trash. Then confirm once.
- **A result you can check:** it shows the free space measured before and after, apart from the size of the files.
- **Look at another tab:** a check, your choice and a running move in **Care Check**, and for caches, copies and Recovery in **Clean up**, stay. **Stop** ends a change before the next file.
- **Recovery** is the new name of Safety Net. Your held files and settings are the same.
- **Auto-release held caches** is off until you turn it on. It covers only what you move while it is on.

**Find more**

- Caches of a closed Firefox, and of a Chrome that crashed, are offered again. On Linux, browsers from Snap, Flatpak and other usual places are found too.
- Projects are found in **Documents** with hundreds of folders. A folder that stays is named with the reason.
- Large libraries are compared for copies in parts, the largest files first.
- See phone backups and Xcode support files by device. Nothing is removed.
- See the other files of an app before you remove it. They stay until you choose.

**Also fixed:** cells can be sent to a note right after a spreadsheet opens.

Computer Care was tried with made-up files on Linux. On Windows and Mac, automatic tests cover parts of it, but not finding a closed browser, and nobody has used these changes there by hand yet.

## Download

One file for each system. Check it against the checksum on this page before you open it.

| Your computer | Download | Size | Then |
| --- | --- | --- | --- |
| **Windows 10 or 11** | [**Download for Windows** (.exe)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.6.0/QuireHut-windows-x64-setup.exe) | about 444 MB | Open the file. Everything is included, and set-up needs no internet |
| **Mac with Apple silicon** (M1 or later) | [**Download for Apple silicon** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.6.0/QuireHut-macos-apple-silicon.dmg) | about 138 MB | Drag the application to *Applications* |
| **Mac with Intel** | [**Download for Intel Mac** (.dmg)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.6.0/QuireHut-macos-intel.dmg) | about 149 MB | Drag the application to *Applications* |
| **Linux** (recent, 64-bit) | [**Download for Linux** (.AppImage)](https://github.com/golam-sorwar/QuireHut/releases/download/v1.6.0/QuireHut-linux-x64.AppImage) | about 236 MB | Allow the file to run under *Properties*, then open it |

Not sure which Mac you have? Open **Apple menu → About This Mac**. "Chip: Apple" means Apple silicon.

The other files in the list below are for updates and for checking. You don't need them.

## The first start

Windows and macOS may display an unknown publisher warning. Keep your system's protections turned on and check the file's SHA-256 checksum against [SHA256SUMS.txt](https://github.com/golam-sorwar/QuireHut/releases/download/v1.6.0/SHA256SUMS.txt) from the same release before opening it.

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
