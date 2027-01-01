<h1 align="center"><img src="docs/screenshots/quirehut.svg" alt="QuireHut — Offline tools for everyday files" width="100%"></h1>

<p align="center">
  <strong>Edit PDFs, shrink photos, compare spreadsheets and trim videos.</strong><br>
  Free and open source · No account · No file uploads · No usage tracking
</p>

<p align="center">
  <a href="#download"><strong>Download</strong></a> &nbsp; · &nbsp;
  <a href="#what-it-does">See&nbsp;the&nbsp;app</a> &nbsp; · &nbsp;
  <a href="#first-steps">First&nbsp;steps</a> &nbsp; · &nbsp;
  <a href="#for-developers-and-it">Developers</a> &nbsp; · &nbsp;
  <a href="https://quirehut.golamsorwar.com/">Website</a>
</p>

<a id="install"></a>

Work on PDFs, scans, pictures, video and sound. Edit workbooks in [Spreadsheet Studio](docs/help.md#data-studio), Word copies in [Document Studio](docs/help.md#document-studio) and your own notes in [Notes & Reminders](docs/help.md#notes-and-reminders). Test requests in [API Studio](docs/developer-tools.md#api-studio). [See what’s new](https://quirehut.golamsorwar.com/whats-new.html) in each version.

## Download

**Before upgrading from 1.3.0 or 1.3.1:** Copy the addresses you need from [Browser](docs/help.md#browser-and-writing-assistant). Save important drafts and any articles you sent to Markdown Studio as files, then close Browser before installing. Public releases after 1.3.1 disable Browser, including Reader Mode, on every system.

[**Help me choose an installer →**](https://quirehut.golamsorwar.com/start.html) or pick your computer below to download the [latest release](https://github.com/golam-sorwar/QuireHut/releases/latest).

| System                                        | Download                                                                                                                           | Approx. size |
| --------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | -----------: |
| **Windows** · PC with WebView2                | [Standard setup (.exe)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-windows-x64-standard-setup.exe) |       143 MB |
| **Windows** 10 or 11 · x64                    | [Full offline setup (.exe)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-windows-x64-setup.exe)      |       442 MB |
| **Mac** · macOS 12+                           | [Apple silicon](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-macos-apple-silicon.dmg)                |       136 MB |
| **Mac** · macOS 12+                           | [Intel](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-macos-intel.dmg)                                |       146 MB |
| **Linux** · Ubuntu 24.04+ or Debian 13+ · x64 | [Package (.deb)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64.deb)                         |       137 MB |
| **Linux** · Other recent versions · x64       | [AppImage](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64.AppImage)                          |       233 MB |
| **Linux** · Guided install · x64              | [Setup (.tar.gz)](https://github.com/golam-sorwar/QuireHut/releases/latest/download/QuireHut-linux-x64-setup.tar.gz)               |       233 MB |

**Which Windows installer?** There are two for the same app. **Standard** is smaller and needs Microsoft WebView2, which Windows 11 includes. **Full offline** brings everything along. If you aren’t sure, choose **Full offline**.

<a id="opening-it-on-a-mac"></a>

**Which Mac do I have?** Open the Apple menu → **About This Mac**. For an Apple M‑series chip, choose **Apple silicon**. For an Intel processor, choose **Intel**.

<details>
<summary><strong>Which Linux download should I use?</strong></summary>

Choose the Debian package for Ubuntu 24.04 or Debian 13 and later. On other recent distributions, start with the AppImage. The optional graphical setup needs GTK 3 and Python 3 with PyGObject. All three require a 64-bit Intel or AMD processor.

</details>

**Before opening the installer**, [check your download](docs/download-safety.md) against the [published checksums](https://github.com/golam-sorwar/QuireHut/releases/latest/download/SHA256SUMS.txt). The installers aren’t code-signed yet, so Windows or macOS may warn about an unknown publisher. Keep device protections on.

## What it does

<table>
  <tr>
    <td width="50%" valign="top">
      <strong><a href="docs/tools.md#pdfs-and-forms">Correct a PDF</a></strong><br>
      <img src="docs/screenshots/show-pdf.webp" alt="A report in the PDF editor with text selected above a table"><br>
      Rewrite a paragraph, reorder pages or fill in a form. Save a copy and keep the original.
    </td>
    <td width="50%" valign="top">
      <strong><a href="docs/tools.md#data-studio">Find missing payments</a></strong><br>
      <img src="docs/screenshots/data-studio.webp" alt="A comparison of two spreadsheets showing changed and missing rows"><br>
      Match two spreadsheets by order number and see which rows changed or went missing. Open tables from PDFs and JSON too.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong><a href="docs/tools.md#markdown-studio">Write with a live preview</a></strong><br>
      <img src="docs/screenshots/markdown.webp" alt="Markdown source beside a live preview of a garden plan"><br>
      Draft in Markdown Studio and share the result as a PDF, Word document or web page.
    </td>
    <td width="50%" valign="top">
      <strong><a href="docs/help.md#quirehut-computer-care">See where your space went</a></strong><br>
      <img src="docs/screenshots/computer-care.png" alt="Computer Care groups downloads by type and shows how much space each group uses"><br>
      Explore hidden storage in Computer Care. Review changes first and undo eligible moves in Safety Net.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong><a href="docs/help.md#document-studio">Write a Word document</a></strong><br>
      <img src="docs/screenshots/document-studio.webp" alt="A garden report with a table and a numbered list on a page in Document Studio"><br>
      See page breaks as you write. A Word file you open stays as it is, and your changes go to a copy.
    </td>
    <td width="50%" valign="top">
      <strong><a href="docs/help.md#data-studio">Work on a spreadsheet</a></strong><br>
      <img src="docs/screenshots/spreadsheet-studio.webp" alt="A garden budget with totals and a chart in Spreadsheet Studio"><br>
      Edit cells, formulas and charts in an Excel file. Check the pages before you print.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <strong><a href="docs/help.md#notes-and-reminders">Keep notes and tasks</a></strong><br>
      <img src="docs/screenshots/notes.webp" alt="A garden plan with ticked tasks and a table in Notes and Reminders"><br>
      Notes are Markdown files in a folder you choose. Reminders arrive while QuireHut is running.
    </td>
    <td width="50%" valign="top">
      <strong><a href="docs/developer-tools.md">Inspect JSON and test email</a></strong><br>
      <img src="docs/screenshots/json-studio.png" alt="Developer Tools showing JSON Studio formatting an order"><br>
      Nine Developer Tools, including JSON Studio, Email Sandbox and API Studio.
    </td>
  </tr>
</table>

**Working with many files?** Preview them, then [try a batch on one file](docs/tools.md#files-and-automation) before you run the rest.

[Resize photos and scan pages](docs/tools.md#pictures-and-scans) · [Edit video and audio](docs/tools.md#capture-and-media) · [Make a video from clips](docs/help.md#video-editor) · [Process a folder](docs/tools.md#files-and-automation) · [Explore hidden space](docs/help.md#understand-hidden-space)

### Browser and Writing Assistant

Versions 1.3.0 and 1.3.1 enabled Reader Mode by default. In both versions, Browser drafts last only until you close the window. After upgrading past 1.3.1, bookmarks, saved tab addresses and preferences stay on this device. You can’t manage them in Browser, and QuireHut won’t transfer them to your usual browser automatically.

Enable **Writing Assistant** in **Settings → Manage Features** for offline edits in Markdown Studio. Browser drafts and the optional local Ollama action also require **Browser** to be enabled in a compatible local trial on Linux or Windows. These trials are unavailable on Mac.

In a trial build, **Keep unfinished work** can retain one Browser draft. Check its recovery message or send it to Markdown Studio and save it. Website edits and temporary sign-ins are not recovered. Browser close review also applies before quitting, disabling Browser or resetting features; **Keep open** and **Send to Studio** cancel that action.

## First steps

**Need a PDF under 500 KB for an upload?** Try it with a sample file.

1. On **Home**, search for **Compress PDF** and add your file.
2. Set **Compression** to **Custom target size**. Under **Size limit**, choose **500 KB** and **Under**.
3. Choose **Compress** and check the measured size. If it fits, choose **Save as…** and check the small print in your copy.

Some PDFs can’t reach that size. [See your options](docs/tools.md#compress-a-pdf-to-500-kb) or press <kbd>Ctrl</kbd> + <kbd>K</kbd> (<kbd>⌘</kbd> + <kbd>K</kbd> on Mac) to find another tool.

[User guide](docs/help.md) · [Troubleshooting](docs/troubleshooting.md) · [Shortcuts](docs/shortcuts.md) · [Supported formats](docs/formats.md) · [Known limits](docs/limitations.md) · [Privacy](docs/privacy.md)

## For developers and IT

**Try the built-in tools.** Open **All tools → Developer Tools**. Choose **Load example** in [JSON Studio](https://quirehut.golamsorwar.com/developer-tools.html#json-studio) to explore two orders, or [test email locally](https://quirehut.golamsorwar.com/developer-tools.html#test-emails-locally) in Email Sandbox without delivering it. [Explore all Developer Tools](docs/developer-tools.md).

### Command line

[Find `quirehut-cli`](docs/cli.md#find-the-command) and add it to your path. Try a size limit on a sample PDF or turn Markdown notes into a PDF with a table of contents.

```sh
quirehut-cli compress --max 200KB scan.pdf -o out
quirehut-cli markdown notes.md --contents -o out
```

[Command line reference](docs/cli.md) · [Include pictures in a Markdown export](docs/cli.md#export-markdown)

### Build from source

QuireHut uses **Rust, Tauri and Vue**. Separate workers process files. PDFium draws pages, Tesseract reads scans and FFmpeg handles media.

Install the [prerequisites](CONTRIBUTING.md#set-up), then run these commands. On Windows, replace the last line with `scripts\dev.cmd`.

```sh
git clone https://github.com/golam-sorwar/QuireHut.git
cd QuireHut
node scripts/setup.mjs
pnpm --dir apps/desktop install --frozen-lockfile
scripts/dev.sh
```

[Architecture](docs/architecture.md) · [Security model](docs/security.md) · [Performance](docs/performance.md) · [Technical limits](docs/limits-reference.md)

## Contribute

Read the [contributor guide](CONTRIBUTING.md) and [changelog](CHANGELOG.md), [ask a question](https://github.com/golam-sorwar/QuireHut/discussions) or [report a bug](https://github.com/golam-sorwar/QuireHut/issues/new/choose). Without a GitHub account, email [info@golamsorwar.com](mailto:info@golamsorwar.com).

[Report security issues privately](https://github.com/golam-sorwar/QuireHut/security/advisories/new). Please use made-up examples and keep private files and credentials out of reports.

## Licence

[Apache 2.0](LICENSE) · [Notices](NOTICE) · [Third-party licences](THIRD_PARTY_NOTICES.md) · [Back to downloads ↑](#download)
