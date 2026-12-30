# What’s new in QuireHut

See what is included in the current public download (**v1.1.0**), compare it with earlier releases, and preview what is being built for **version 1.3.0** before it ships.

## Current public release: v1.1.0

Published **27 December 2026**. [Download v1.1.0 installers](start.md) · [Official GitHub release notes](https://github.com/golam-sorwar/QuireHut/releases/tag/v1.1.0) · [All previous releases](https://github.com/golam-sorwar/QuireHut/releases)

Everything below is included in the downloadable installers today for Windows 10/11 (x64), macOS 12+ (Apple silicon & Intel) and Linux (x64):

- **QuireHut Computer Care:** Map disk space and hidden storage, find exact duplicate files or similar photos, tidy Downloads, review installed apps and startup items, check browser caches and undo eligible moves in Safety Net Recovery. [Computer Care guide](tools.md#quirehut-computer-care)
- **PDF editing, forms & conversion:** Edit paragraphs directly on the page while keeping unchanged lines intact, compress to exact upload targets such as 500 KB, fill and sign forms, merge or reorder pages, redact permanently and pull tables or bank statements into Excel. [PDF guides](tools.md#pdfs-and-forms)
- **Pictures, scans & OCR:** Resize to exact pixel dimensions or ID upload rules, remove backgrounds offline, straighten photographed pages, scan directly on macOS and Linux (SANE) and make scans searchable in 60 bundled languages. [Picture and scan guides](tools.md#pictures-and-scans)
- **Data Studio:** Compare two spreadsheets (such as orders and payments), filter, clean and join CSV, TSV, Excel, JSON, XML, HTML and Markdown tables offline. [Data Studio guide](tools.md#data-studio)
- **Markdown Studio:** Side-by-side editing, live preview with tables, formulas and diagrams, and publishing to tagged PDF, Word, HTML or page images. [Markdown guide](tools.md#markdown-studio)
- **Video, audio & screen capture:** Convert, compress, trim, split, join, subtitle and extract audio locally, plus screenshots, guided scrolling capture and segmented screen recording. [Video and capture guides](tools.md#capture-and-media)
- **Files & automation:** Bulk rename with preview and undo, folder compare and sync, ZIP/TAR archives, safe file copying with read-back verification and repeatable batch recipes. [Files guide](tools.md#files-and-automation)
- **Eight Developer Tools & command line:** JSON Studio, Text & Encoding, Logs & `.env` Compare with secret masking, HAR & JWT Inspector, Email Sandbox for local test mail, QR & Barcodes with printable PDF label sheets, Design & Web Helpers, Dev Utilities and command-line automation. [Developer Tools](developer-tools.md)

## In development for version 1.3.0 (not yet downloadable) {#upcoming-1-3-0}

::: info Preview — not in the v1.1.0 installers
The features below are in active development on the main source branch for **version 1.3.0** *(version 1.2.0 was never published, so its work is folded into 1.3.0)*. They are **not** included in the v1.1.0 installers yet. You can read the [full development changelog on GitHub](https://github.com/golam-sorwar/QuireHut/blob/main/CHANGELOG.md).
:::

### Spreadsheet Studio (expanding Data Studio)

Renames **Data Studio** to **Spreadsheet Studio** and adds direct cell editing across multiple sheets, Excel formulas, dropdowns, tick boxes, colour rules, editable Excel charts, slicers, saved filter views and print layout with page breaks. [Preview manual](help.md#data-studio)

![A garden budget with totals and a chart in Spreadsheet Studio](screenshots/spreadsheet-studio.webp)

### Document Studio

Open and edit Word (`.docx`) copies with live page breaks, margin and paragraph ruler, headers, footers, page numbers, tables, pictures, mail-merge letters from a spreadsheet and PDF preview — while keeping your original Word file untouched. [Preview manual](help.md#document-studio)

![A garden report with a table and a numbered list on a page in Document Studio](screenshots/document-studio.webp)

### Notes & Reminders

Keep Markdown notes in a folder you choose with finished-look editing, checklists, Today / Board / Calendar task views, version history, document imports and local reminders while QuireHut is running. [Preview manual](help.md#notes-and-reminders)

![A garden plan with ticked tasks and a table beside the list of notes](screenshots/notes.webp)

### Request editor, Reader window & Windows Standard installer

- **Request editor (Developer Tools):** Local mock servers, webhook inbox, collection imports, response comparisons and opt-in requests to other servers. [Preview guide](developer-tools.md#api-studio)
- **Browser & Writing Assistant:** A separate window with script-free **Reader Mode**, optional local Ollama writing suggestions, and a Linux source-build preview for interactive tabs. [Preview manual](help.md#browser-and-writing-assistant)
- **Smaller Windows Standard installer:** A second Windows setup option using existing Microsoft WebView2 alongside the Full offline installer. [Install on Windows](start.md#install-on-windows)

## How to stay up to date

QuireHut never checks the internet automatically unless you ask. Inside the app, open **Settings → Updates → Check for updates** whenever you want to see whether a newer version has been published, or watch the [GitHub releases page](https://github.com/golam-sorwar/QuireHut/releases).
