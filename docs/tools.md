# Features and step-by-step guides

Browse every tool included in the current download (**v1.1.0**), or jump straight to a step-by-step task guide below. On **Home**, search for a tool by the name in bold, or press **Ctrl+K** (**⌘K** on Mac) from any open tab. [Find a saved result](help.md#save-and-find-a-copy) or [check a file format](formats.md).

<FeatureExplorer />

[PDFs and forms](#pdfs-and-forms) · [Pictures and scans](#pictures-and-scans) · [Data Studio](#data-studio) · [Markdown Studio](#markdown-studio) · [Video and capture](#capture-and-media) · [Computer Care](#quirehut-computer-care) · [Files and automation](#files-and-automation) · [Upcoming in 1.3.0](#upcoming-in-1-3-0)

## PDFs and forms

To correct a sentence in an existing PDF, [edit a paragraph in the PDF](help.md#change-what-is-already-on-the-page). Compare the saved copy with the original, especially line endings, page breaks and fonts.

### Compress a PDF to 500 KB

Shrink a PDF to meet a strict upload limit while keeping small print readable. Works offline on Windows, macOS and Linux.

- **Tool:** **All tools → Compress PDF**
- **Input / output:** Any PDF → a new compressed PDF copy (your original stays untouched)

1. Open **Compress PDF** and add your file. Review **What makes it large** to see whether pictures, scans or fonts use the most space.
2. Set **Compression** to **Custom target size**. Under **Size limit**, choose **500 KB**. Pick **At most** if 500 KB is allowed, or **Under** for a strict limit.
3. Choose **Compress**. Check the measured byte size and inspect small print at **200%** zoom using the divider or side-by-side preview.
4. Choose **Save as…**, then reopen the saved copy from disk to verify readability and final size before uploading.

If no result fits while keeping selectable text, review **What you can do**. [Rebuilding pages as images](help.md#compress-a-pdf) can reach smaller sizes, but removes links, form fields and searchable text unless you run text recognition afterwards.

### Fill and sign a PDF

Complete an application or contract form without printing it. Works on Windows, macOS and Linux.

- **Tool:** Open your PDF → **Fill & Sign**
- **Requirements:** An unsigned PDF with fillable fields (older XFA forms cannot be filled here). Check whether the recipient accepts a visible mark or requires a certificate signature.

1. Open the PDF and select **Fill & Sign → Fill in**. Type directly in the fields and press **Tab** to move between them.
2. Review any missing required answers and choose **Apply** with the number of entries shown.
3. Choose **Add a visual signature or initials**, then **Draw or type visual mark**. Draw or type your mark and select **Use signature**.
4. Drag a box where the signature belongs, choose **Add to page**, then **Save a copy**. Reopen the copy to check every answer and your signature.

A visible mark cannot verify identity. If the recipient requires a digital signature, use [Sign with a certificate](help.md#passwords-and-signatures) (`.p12` or `.pfx` file) as the final step. For repeated forms, [fill many copies from a spreadsheet](help.md#fill-many-forms-from-a-spreadsheet).

![The name and news columns mapped to fields for four copies of a PDF form](screenshots/forms.webp)

### Merge PDFs

Combine two or more PDFs into one file, such as a cover letter followed by supporting documents. Works on Windows, macOS and Linux.

- **Tool:** **All tools → Merge**
- **Input / output:** Two or more PDFs → one combined PDF

1. Open **Merge** and select **Choose files**.
2. Drag the files or use the up and down arrows to put them in order. Leave **Start each file on a front page** off unless you want duplex front pages.
3. Choose **Merge**, then **Save as…**. Open the combined PDF and verify every page is in the right order.

Keep digitally signed originals separately — their signatures do not authenticate the combined file. To reorder or rotate individual pages, use [Pages in the PDF editor](help.md#edit-a-pdf).

### Convert a PDF table to Excel

Extract tables or statements into an Excel workbook so you can check totals. Works on Windows, macOS and Linux.

- **Tool:** **All tools → Choose tables in a PDF** (or **PDF to Excel** for bank statements)
- **Requirements:** A PDF with selectable text. For a scanned statement, [make the scan searchable first](#make-a-scan-searchable).

1. Open **Choose tables in a PDF**, add the file and choose **Find tables**.
2. If a table was missed, choose **Mark a table**. Switch between **Columns** and **Rows** and drag misplaced lines onto cell boundaries.
3. Choose **Create Excel file** and save the workbook. Reopen it and compare its rows and totals against the original PDF.

Always inspect warnings and the **To check** sheet for missing text or uncertain cells. For automatic extraction across multi-page statements, try [PDF to Excel for bank statements](help.md#bank-statements-to-excel).

## Pictures and scans

### Make a scan searchable

Add a hidden text layer so you can search names, dates and amounts inside scanned letters or receipts. Works offline on Windows, macOS and Linux with 60 bundled languages.

- **Tool:** **All tools → Recognise text** (for a phone photo, run **Straighten a page photo** first; for scanner hardware, use **Scan from a device** on macOS or Linux with SANE — direct hardware scanning is not available on Windows yet)
- **Requirements:** Printed text (handwriting is not supported). Rarer languages can be added offline under **Settings → Text recognition**.

1. Open **Recognise text** and add your PDF (even if it was not suggested — mixed documents can contain both typed and scanned pages).
2. Select **Languages in the document**. Leave **Redo earlier recognition** off to process only pages that lack text.
3. Choose **Recognise text**, then **Save as…**. Open the new PDF and search for a word visible on a scanned page.

Text recognition can misread names and numbers, especially on small or shadowed print. Use **Check recognised text** to [review uncertain words](help.md#recognise-text-in-scans) before relying on them.

![Four corner handles around a photographed page before straightening](screenshots/scan.webp)

### Resize an image

Save a photo at exact pixel dimensions — for example, a 1200 × 630 web banner — without uploading it. Works on Windows, macOS and Linux.

- **Tool:** **All tools → Resize image**
- **Input / output:** JPG, PNG, WebP, AVIF, TIFF, GIF, BMP → a resized copy (Camera RAW is not supported; HEIC reading on Windows and macOS depends on system support)

1. Open **Resize image**, select your photo and choose **px**.
2. If width and height change together, click the link icon between **Width** and **Height** to unlock them, then enter both dimensions.
3. Choose **Fill and crop** to trim edges cleanly or **Add borders** to keep the entire picture. Check the preview and choose **Save a copy**.
4. Reopen the saved file or check its properties to verify the exact dimensions.

**Fit inside** can leave one side smaller than requested. To reduce file size without changing dimensions, use [Compress image](help.md#compress-a-picture).

### Prepare an application photo

Create a square JPG portrait under 200 KB for an online portal. Works on Windows, macOS and Linux.

- **Tool:** **All tools → Resize image**
- **Requirements:** A clear portrait large enough to crop cleanly. Always check the portal's official rules.

1. Open the photo in **Resize image**. Under **Ready-made sizes**, choose **ID photo upload, 600 × 600 px JPG under 200 KB**.
2. Adjust the crop framing. Under **Export**, confirm the format and **Size limit** (changing the format clears the size limit).
3. Choose **Save a copy**, then check that the saved JPG is 600 × 600 pixels and under 200 KB before uploading it.

The destination website decides whether to accept the photo. For custom multi-file rules, try [Prepare for upload](help.md#meet-the-rules-of-an-upload-form).

## Data Studio (spreadsheets) {#data-studio}

In **v1.1.0**, open **Data Studio** from **Home** or **All tools** to compare, filter, clean and join spreadsheets offline. *(In upcoming version 1.3.0, Data Studio is renamed **Spreadsheet Studio** and adds direct cell, formula and chart editing.)*

### Compare spreadsheets offline

Find missing payments, changed amounts or unexpected rows between two exports — for example, an orders table and a payments table — without uploading financial records. Works on Windows, macOS and Linux.

- **Tool:** **Home → Data Studio** (in upcoming 1.3.0: **Spreadsheet Studio → Compare two files**)
- **Input / output:** CSV, TSV, Excel (`.xlsx`), JSON, XML, HTML, Markdown or pasted cells → CSV exceptions or an Excel review report

1. Open **Data Studio** and load the earlier list (such as `orders.csv`) as the first table and the newer list (such as `payments.csv`) as the second table.
2. Choose **Match columns**. Pair the order number columns and tick **Identifies a row** on that pair. Check the other column pairs, and confirm date order (day/month vs month/day) if comparing dates.
3. Select **Compare tables**. Review rows marked changed, missing or unmatched. Inspect repeated order numbers against the originals before treating an order as unpaid.
4. Choose **Save results → Save Excel workbook** (or **Save CSV exceptions**) to keep a report with your review decisions.

A repeated key can make a match uncertain, and unclear amounts (such as `13,734`) are listed for you to verify rather than guessed. Always check currency totals manually when amounts mix currencies. See the [full Data Studio manual](help.md#data-studio).

## Markdown Studio

[Write and preview Markdown](help.md#markdown-studio) side by side with tables, formulas and [diagrams](diagrams.md), then publish to PDF, Word or web pages. Works on Windows, macOS and Linux.

![Garden plan in Markdown beside a preview of its table and flowchart](screenshots/markdown.webp)

### Convert Markdown to PDF

Turn a Markdown report and its local pictures or charts into a finished PDF with page numbers and a table of contents.

- **Tool:** **All tools → Markdown to PDF** (or **Markdown Studio → Save as PDF…**)
- **Input / output:** `.md`, `.markdown` or `.mdown` plus local pictures/data files → tagged PDF, Word (`.docx`), HTML or page images

1. Open **Markdown to PDF**, add your Markdown file and set **Make** to **PDF**.
2. Under **Pictures and sources the files refer to**, explicitly select the local pictures or data files the report needs. Choose the **Paper size** and whether to include a table of contents.
3. Choose **Convert to PDF**, review any warnings, then choose **Save as…**. Open the PDF to check page breaks, tables and drawings.

Remote web images are never fetched. If a diagram appears as source text, check [supported diagram syntax](diagrams.md) and [export settings](help.md#markdown-to-pdf).

## Capture and media

Take screenshots, record your screen or edit video and audio without installing separate tools. [Check platform recording notes](help.md#capture) before recording an important session.

![A picture open for inspection in Capture and record](screenshots/capture.webp)

### Capture screenshots and record your screen

Capture a screen region, scrolling page or walkthrough video with optional microphone narration.

- **Tool:** **All tools → Capture and record**
- **Platform notes:**
  - **Windows:** Offers **Record only an area** and **Record computer sound** alongside microphone capture *(these two options are not available on macOS or Linux and have not been verified on a real Windows machine yet)*.
  - **macOS:** Native live **Area**, **Window** and **Display** screenshots. Grant **Screen & System Audio Recording** and **Microphone** in **System Settings → Privacy & Security** when asked.
  - **Linux:** Recording requires the **GStreamer “bad” and “libav”** plug-ins and desktop screen sharing. Run **Repair video or audio** on Linux recordings before trimming or converting.

1. Open **Capture and record**. Choose **Take a screen picture** for a screenshot (or **Guided scrolling capture** for tall pages), or turn on **Record the microphone** and choose **Start recording** for video.
2. Record a short 5-second test first. Use **Pause**, **Mute mic** or **Stop** from the recording bar.
3. Wait for saving to finish, play the test back to verify framing and sound, then save a copy to your chosen folder.

If a capture is interrupted while **Keep unfinished work** is enabled, check **Recent captures** to recover or discard it.

### Convert video or extract audio

Change a video format, trim unwanted sections or extract the soundtrack to MP3 or WAV. Works offline on Windows, macOS and Linux.

- **Tool:** **All tools → Video Tools → Convert and compress video** or **Audio Tools → Convert and extract audio**
- **Input / output:** MP4, MOV, MKV, WebM, AVI, GIF, MP3, WAV, FLAC, AAC, OGG, Opus and more

1. Open **Convert and compress video** (or **Convert and extract audio** for sound alone) and add your file.
2. Under **Save as**, choose a target format such as MP4, WebM or MP3. Check the track summary below to see what is copied or converted, and use **Try 5 seconds** to preview quality and estimated size.
3. Choose **Process video** or **Process audio**, then **Save as…**. Play the finished copy to check audio sync and quality.

Videos from newer phones stored as HEVC can be copied with **Original** or have their audio extracted, but cannot be transcoded or trimmed yet. See [video and sound formats](formats.md#video-and-sound).

## QuireHut Computer Care

Open [QuireHut Computer Care](help.md#quirehut-computer-care) from **Home** without opening a document. It helps you see where storage went, review old caches and duplicates, and undo moves safely. Works on Windows, macOS and Linux (folder permissions vary by system).

| You want to | Start here |
| --- | --- |
| Check all six areas at once | **Overview → Check this computer** |
| Explain hard-to-find disk usage | [Space → Hidden space](help.md#understand-hidden-space) |
| Check or change what Computer Care may inspect | [Privacy → Permissions](help.md#choose-what-computer-care-can-check) |
| Sort files in Downloads by kind | **Space → All tools → Tidy Downloads** |
| Find matching files or similar photos | **Space → Another drive or folder**, then **Compare file contents** |
| Review older caches or move an extra copy | **Clean up → Check caches** or **Check copies** |
| Undo a move even after restarting | **Safety Net → Open Recovery** |
| Review an app before removing it or check leftover caches | [Remove an app](help.md#review-an-app-before-removing-it) in **Apps** |
| Investigate apps that open at sign-in | **Apps → What opens at login?** |
| Check browser caches or clear the recent list | **Privacy** |
| Find an app using a file or compare queue activity | **Speed → What is using this?** or **See what’s busy** |
| Check memory, processor, battery details or free space | **Device info** in the Computer Care header |
| Watch free space or CPU while using other tools | [Fix it → Background checks](help.md#get-warnings-while-quirehut-is-open) |

Moves stay on the same drive in **Recovery** and free no disk space until you review and confirm permanent deletion for eligible caches. [How to restore moved files](help.md#move-files-and-undo-a-move).

## Files and automation

[Preview changes to files](help.md#files) before renaming or copying, test a [batch operation](help.md#many-files) on a small sample first, and save a recipe to repeat the same steps later. Works on Windows, macOS and Linux.

![The original filenames and proposed names before a batch rename](screenshots/files.webp)

- **Bulk rename:** Preview every proposed filename first and use **Undo last rename** if needed.
- **Compare and sync folders:** Review conflicts and deletions before any file changes.
- **Safe file copy:** Open **Copy files safely** to copy from an SD card, USB drive or folder with read-back verification.
- **Archives:** Pack and open ZIP, TAR and TAR.GZ archives (7z is not supported).

Building software or managing computers? [Browse Developer Tools](developer-tools.md), [explore JSON](developer-tools.md#json-studio) or [test email locally](developer-tools.md#test-emails-locally).

## Upcoming in version 1.3.0 {#upcoming-in-1-3-0}

::: info Not yet in the v1.1.0 installers
The guides below are for studios in development on `main` for version 1.3.0. They are not included in the downloadable **v1.1.0** release yet.
:::

### Find an order and save one campus

*(Requires Spreadsheet Studio in upcoming 1.3.0.)*

1. Open a CSV, TSV or XLSX file. Press **Ctrl+F** (**⌘F** on Mac) and type the full order number, including any leading zeros.
2. Press **Escape**. With the grid in focus, press **Shift+Space** to select the row. Press **Ctrl+P** (**⌘P** on Mac) and check the number of rows before printing.
3. Filter the campus column to one value. Choose **Save a copy → Visible rows** and check the count. Pick Excel or CSV and a new file name.

### Read a letter and set a reminder

*(Requires Document Studio and Notes & Reminders in upcoming 1.3.0.)*

Search the [document preview](help.md#document-studio) for a date. Choose **New note**, write down the date and choose **Remind me**. Use **Pick a date** and **Save reminder**. The reminder opens your [note](help.md#notes-and-reminders).

See also the upcoming [request editor in Developer Tools](developer-tools.md#api-studio) and [Browser and Writing Assistant](help.md#browser-and-writing-assistant).
