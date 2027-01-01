# QuireHut supported formats

[Pictures](#pictures) · [Documents](#documents) · [Markdown](#what-markdown-keeps) · [Video and sound](#video-and-sound) · [Files and Computer Care](#files-and-computer-care) · [File size limits](limits.md)

Check the input and output columns before choosing a [tool](tools.md). For a file that will not open, see [troubleshooting](troubleshooting.md#a-file-or-language-is-unavailable).

## Pictures

| Format     | Read                       | Write | Notes                                                                                                                                                      |
| ---------- | -------------------------- | ----- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| JPG        | Yes                        | Yes   | CMYK is converted and reported. Rotation is applied once                                                                                                   |
| PNG        | Yes                        | Yes   | 16-bit and animated PNG are kept                                                                                                                           |
| WebP       | Yes                        | Yes   | True lossless, and animation                                                                                                                               |
| AVIF       | Yes                        | Yes   | Animations are read with their times; stills are written, with up to 10 bits, HDR, Display P3 and BT.2020 colours                                          |
| HEIC       | If your system can open it | No    | Main picture only, without a Live Photo's movement or the extra brightness for HDR screens, which is said. Not tried yet in the macOS and Windows packages |
| TIFF       | Yes                        | Yes   | Every page goes into a PDF. Picture tools use the first page and say so                                                                                    |
| GIF        | Yes                        | Yes   | Animation is kept. Fewer colours, hard edges and rounded frame times are named before saving                                                               |
| BMP, ICO   | Yes                        | Yes   | ICO is written in several sizes                                                                                                                            |
| SVG        | Yes                        | No    | Drawn at the size you need. Scripts and linked files are ignored                                                                                           |
| PSD        | Composite image only       | No    | Requires a saved, flattened preview. Individual layers cannot be edited                                                                                    |
| Camera RAW | No                         | No    | Develop the photo in another program first                                                                                                                 |

You can open JFIF pictures as JPEGs. Icons can contain several sizes. QuireHut opens one picture from the icon. An icon containing a PNG without transparency opens when only one picture matches the selected size.

**What a picture keeps.** Review the warnings before saving. For upload forms, check [image dimensions](guides/images-scans.md#resize-an-image) as well as [file size](help.md#compress-a-picture).

|                  | JPG              | PNG    | WebP             | AVIF                                       | TIFF             | GIF, BMP, ICO                         |
| ---------------- | ---------------- | ------ | ---------------- | ------------------------------------------ | ---------------- | ------------------------------------- |
| More than 8 bits | No               | 16     | No               | 10                                         | 16               | No                                    |
| Colour profile   | Yes              | Yes    | Yes              | Display P3 and BT.2020, others become sRGB | Yes              | Becomes sRGB                          |
| HDR              | Becomes ordinary | Stills | Becomes ordinary | Yes                                        | Becomes ordinary | Becomes ordinary                      |
| Transparency     | Filled           | Yes    | Yes              | Yes                                        | Yes              | GIF: on or off. BMP: filled. ICO: yes |
| Animation        | First frame      | Yes    | Yes              | First frame                                | First frame      | GIF only                              |

## Documents

Use the conversions below for PDF, Office and Markdown files, or open files directly in **Spreadsheet Studio**, **Document Studio** and **Notes & Reminders**.

After checking a scanned PDF, send the current page as text or a small table. A table needs the same number of words on each line. Check the headings, keep identifiers as text and select the numbers you want to use in calculations.

| From                                                                                          | To                                                                                                          | How                                                                                                                                |
| --------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| Word (.docx), Excel (.xlsx), PowerPoint (.pptx), CSV, RTF, OpenDocument text and spreadsheets | PDF                                                                                                         | Built in. If LibreOffice is on the computer, it is used instead because it keeps more of the layout                                |
| Older .doc, .xls, .ppt, and OpenDocument presentations                                        | PDF                                                                                                         | Only where LibreOffice is on the computer                                                                                          |
| HTML                                                                                          | PDF                                                                                                         | Built in, or LibreOffice if present, after scripts and remote content are removed                                                  |
| Markdown (.md, .markdown, .mdown)                                                             | PDF                                                                                                         | Built in, with a tool of its own. Pictures, and sources in .bib or .json files, are used when you choose them                      |
| Markdown                                                                                      | Word (.docx), web page, web page with its files, Markdown with its files, PNG or JPG pages, drawings as SVG | Built in. [What each one keeps](#what-markdown-keeps) is said before anything is saved                                             |
| Markdown                                                                                      | Markdown                                                                                                    | Use **Open files…** or **Open with → QuireHut** to read and write in Markdown Studio. What you don't change stays exactly the same |
| Plain text                                                                                    | PDF                                                                                                         | Built in                                                                                                                           |
| Pictures, including multi-page TIFF                                                           | PDF                                                                                                         | Built in, with optional straightening, clean-up and text recognition                                                               |
| PDF                                                                                           | JPG, PNG, WebP, TIFF, AVIF, BMP                                                                             | Pages at a chosen resolution, or the pictures inside                                                                               |
| PDF                                                                                           | Word, PowerPoint                                                                                            | Editable text, tables and pictures. The layout is approximate                                                                      |
| PDF                                                                                           | Excel, CSV                                                                                                  | Tables that are found, and bank statements as one list of entries. Leading zeros and long numbers stay as written                  |
| PDF                                                                                           | Text, Markdown, HTML                                                                                        | In reading order                                                                                                                   |
| PDF                                                                                           | PDF/A-2b                                                                                                    | The main rules are checked built in, and all of them by veraPDF when installed                                                     |
| PDF forms                                                                                     | CSV, JSON, XFDF                                                                                             | And back, one finished form per row                                                                                                |

To [make a scanned PDF searchable](guides/images-scans.md#make-a-scan-searchable), select the languages in the document. Most common languages are included.

### Document Studio, Spreadsheet Studio and Notes

Notebook backups are ZIP files. Unpack the copy into a new folder and open it as a Markdown folder. Keep the pictures beside the notes in their original folder.

For a plain text file saved in UTF-8, **Edit as Word** starts a new DOCX copy with one paragraph per line. Keep the text file if its spacing matters.

[Document Studio](help.md#document-studio) can edit selected words in a DOCX copy, including words with different fonts or colours in the same paragraph. Add links, footnotes, nested lists, tables and pictures. You can edit regular Word tables and change the page settings, headers and footers of every section. In [page view](help.md#writing-across-pages), use the ruler to set margins and paragraph indents. The contents list updates its page numbers as you type. The Word copy saves the list as a field. Check columns and final page breaks in **PDF preview**.

Paste from Word or a web page to keep simple bold, italic and underlined text and supported links. If the formatting cannot be matched to the copied words, QuireHut uses plain text. Paste a block of spreadsheet cells to make a table.

Word copies contain the displayed spreadsheet values. Only QuireHut on this computer remembers how to refresh a linked table, with recent files on. Captions, cross-references and source lists added here are ordinary text.

Create letters from a CSV, TSV or XLSX list. Word and PDF letters keep the paper size, text styles, simple headers and footers, page numbers and logos in line with the text. Letters leave out review marks. Ordinary Word copies keep review comments and suggestions. PDF and text exports use the proposed words.

[Spreadsheet Studio](help.md#data-studio) opens CSV, TSV, XLSX, XLSM and ODS files. Start a blank workbook or edit cells directly. An edited CSV, TSV or single ODS sheet saves as a new XLSX workbook. For ODS, the copy contains the values and your changes. The original keeps its formulas, formatting and other sheets. Formatting you add to cells is saved in the Excel copy. For Excel files, **Save a copy** keeps supported workbook features and can preserve other sheets and charts. A macro workbook stays in XLSM format. QuireHut never runs macros.

**Export** saves the values from all rows and columns, the visible ones or selected cells. Choosing all includes hidden data. Choose CSV, Excel, JSON, Markdown, HTML, SQL or a PDF for printing. You can repeat headings and set page breaks in the PDF. Use **Save a copy** to keep formulas. A summary chart can be saved as an editable chart with its data in a new Excel workbook. Reshaping or joining tables produces a separate CSV copy.

[Document Studio](help.md#document-studio) previews DOCX, PPTX, ODT, RTF, plain text and local HTML. Older Word, PowerPoint and Excel files and ODP presentations need LibreOffice. Save a PDF copy or export plain text or Markdown.

[Notes & Reminders](help.md#notes-and-reminders) uses Markdown files and a separate folder for pictures. A note can be saved as PDF, Word, a web page or Markdown. Import accepts Word (.docx), Excel (.xlsx, .xlsm), OpenDocument sheets (.ods), CSV, TSV, PowerPoint (.pptx), PDF, HTML, plain text and Markdown files, also inside a ZIP file. It also accepts Evernote ENEX, Google Keep JSON and ZIP exports of Keep or Notion Markdown. Dated tasks can use calendar files ending in .ics. [API Studio](developer-tools.md#api-studio) uses JSON project files. It can import cURL, Postman 2.1, Insomnia, OpenAPI 3 in JSON or YAML, and HAR. Review skipped items before replacing a project. Sample rows can be saved as JSON, JSON Lines, CSV, Excel or SQL text.

A local request test can use rows from a CSV, TSV or XLSX file. Save the results as a JUnit report in XML. The report lists each row and request by number and leaves out addresses and message contents.

### JSON Studio

Use JSON Patch with add, remove, replace, test, move and copy, or use Merge Patch. Review the result before applying it. A list inside a JSON document can also open as a spreadsheet. Keep the original to preserve the difference between missing values, nulls and literal text.

JSON Studio opens UTF-8. [Text & Encoding](developer-tools.md#text-encoding), diagnostics and code batches also read UTF-16 LE and BE, Windows-1252 and ISO-8859-1. Text & Encoding can save in each of these formats. [Convert between JSON and YAML, TOML, simple XML, CSV or JSON Lines](developer-tools.md#convert-formats-or-generate-code). A table can be saved as CSV. Check the preview and warnings before saving.

### Test email and codes

In [Email Sandbox](developer-tools.md#mail-projects), import individual messages as EML files or export the mailbox as an MBOX snapshot. Use **Dev tools → Download EML…** for just the opened message.

[QR & Barcodes](developer-tools.md#qr-barcodes) saves QR codes, EAN-13, basic Code 39 and Code 128 as SVG or PNG pictures. Choose **Save SVG…** or **Save PNG…** beside the preview. The separate **Save…** action saves text. **Check image** reads PNG and JPEG pictures. Open or paste CSV or a JSON array in **Batch** to check rows and [export PDF labels](developer-tools.md#plan-a-batch) on A4, US Letter or custom paper.
You can also save a ZIP of SVG or PNG pictures without captions.

### What Markdown keeps

|                                            | Editing the source | Preview | PDF, PNG and JPG pages                                     | Word                                                                 | Web page                          |
| ------------------------------------------ | ------------------ | ------- | ---------------------------------------------------------- | -------------------------------------------------------------------- | --------------------------------- |
| Headings, lists, tasks, quotes, boxes      | Yes                | Yes     | Yes                                                        | Editable                                                             | Yes                               |
| Links in the document and to web addresses | Yes                | Yes     | PDF only, with bookmarks for headings                      | Yes                                                                  | Yes                               |
| Tables                                     | Yes, with commands | Yes     | Fitted, turned or divided, headings repeated               | Editable, headings repeated. Many columns are named                  | Yes                               |
| Code                                       | Colours            | Colours | Colours, line numbers, signs where a line or block goes on | Colours, without those signs                                         | Colours                           |
| Notes                                      | Yes                | Yes     | At the foot of their page, or after the text when chosen   | Real footnotes, or endnotes when chosen                              | At the end                        |
| Formulas                                   | Source             | Yes     | Lines and letters                                          | Picture                                                              | Vector picture                    |
| Drawings                                   | Source             | Yes     | Vectors                                                    | Vectors, with a picture for older programs                           | Vectors                           |
| Pictures with title                        | Yes                | Yes     | Yes                                                        | Yes                                                                  | Yes, inside the page or beside it |
| Cover, contents                            | –                  | –       | Yes, with page numbers                                     | Yes. Numbers are filled in when the word processor renews the fields | Yes, without page numbers         |
| Header, footer, margins, turned pages      | –                  | –       | Yes                                                        | Yes                                                                  | No                                |
| Template, font, size, code colours         | –                  | –       | Yes                                                        | Yes                                                                  | Yes                               |
| Your style file (.css)                     | –                  | –       | A safe part; the rest is named                             | No                                                                   | A safe part; the rest is named    |

A web page holds no scripts and loads nothing. A PDF says what each part is, for screen readers: headings, lists, tables with their headings, code, links, notes, and pictures with their descriptions, in the order of the document. A drawing brings a description of its own, and a formula its source.

## Video and sound

### Video and audio tools {#video-and-audio}

For split positions, use spaces or semicolons between times. A comma between digits marks a decimal fraction. For example, `1,5 1:15,5` means 1.5 and 75.5 seconds. Seconds in a clock time and the middle minutes in an hour time must be below 60.

The built-in [video and audio tools](guides/media-capture.md#convert-video-or-extract-audio) can save these formats. The names in the table are the ways picture and sound are packed. You only need them if someone asks for a particular one.

| Format                                    | Picture                                                                                            | Sound                                                        |
| ----------------------------------------- | -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| MP4, M4V                                  | H.264, or AV1 and VP9 when chosen. HEVC only on a Mac, or on Windows with a suitable graphics card | AAC                                                          |
| MOV, TS, FLV                              | H.264, or others the format can hold                                                               | AAC                                                          |
| MKV                                       | H.264, or any other when chosen                                                                    | AAC                                                          |
| WebM                                      | VP9, or VP8 and AV1 when chosen                                                                    | Opus                                                         |
| AVI                                       | MPEG-4                                                                                             | MP3                                                          |
| MPEG                                      | MPEG-2                                                                                             | MP2                                                          |
| GIF                                       | GIF                                                                                                | –                                                            |
| MP3, AAC, M4A, OGG, Opus, FLAC, WAV, AIFF | –                                                                                                  | The one the format is named after; AAC in M4A, Vorbis in OGG |

- **Videos from newer phones** may use HEVC. You can copy them into another format with **Original** or take out their sound. They can't be converted or trimmed yet.
- **A size limit** is met by measuring the finished file.
- **HDR** videos stay HDR in MP4, MKV and WebM, or become ordinary colours when you choose that.
- WAV, AIFF and FLAC keep 24 bits when the original has them.
- Transparent video can be saved as WebM or MOV.
- The Video editor can save a new video as MP4, WebM, MOV or GIF.
- Subtitles are read from SRT, WebVTT, ASS and SSA files and saved as SRT or WebVTT. Drawn ones use the fonts of the application, not the styles of the file.

Nothing else needs to be installed. If a file can't be saved in the format you chose, the application says so.

| Tool                       | Output formats                                    | Uses                                                   |
| -------------------------- | ------------------------------------------------- | ------------------------------------------------------ |
| Convert and compress video | MP4, MOV, MKV, AVI, WebM, M4V, MPEG, TS, FLV, GIF | Trim, change resolution, convert or target a file size |
| Convert and extract audio  | MP3, WAV, FLAC, AIFF, AAC, M4A, OGG, Opus         | Convert an audio file or extract sound from a video    |

Developers and IT can read about [video encoders on each system](limitations-reference.md#video-encoders).

## Files and Computer Care

[Computer Care](help.md#quirehut-computer-care) works with files of any format, because it reads their names, dates and sizes. These parts look inside a file:

- **Compare file contents** reads files of the same size to find exact copies.
- **Similar photos** checks the previews of JPEG, PNG and WebP pictures. A picture that only looks alike is never chosen for removal.
- **Compare with an archive** lists what is in an archive and can compare the contents too. **Space Map** counts an archive or a virtual disk as one file.
- **Make smaller** passes a file to the tool for its format. You choose the file again there.
- **Check before sharing** looks for hidden details in a PDF or a photo.
- **Check copies** compares files you choose, such as PDFs, photos and videos.

See [what each check can read](limits.md#quirehut-computer-care).

In **Files**, press Space on a file selected for renaming or packing. You can preview a picture, the first page of a PDF, DOCX, ODT, RTF, PPTX or ODP file, the first rows of a CSV, TSV, XLSX or XLSM file, or the start of a text file. See [preview limits](limits.md#files-and-folders).

## Browser preview

Public releases after 1.3.1 disable Browser, including Reader Mode, on every system. [Save your work before upgrading from 1.3.0 or 1.3.1](help.md#browser-and-writing-assistant). The formats below apply only to compatible local trials on Linux and Windows after you enable Browser in **Settings → Manage Features**.

Browser can read eligible bookmarks from an older list. If it hides any for privacy, the list stays read-only. An unreadable list stays untouched.

In those builds, Reader Mode accepts public HTTPS pages and plain text in UTF-8. It displays text and links without running site scripts. The [Linux development preview](help.md#test-a-local-project-on-linux) also opens interactive HTTPS pages and local web projects that allow access. It is not in public installers.

**Send to Studio** copies article tables as Markdown tables or, when a few rows are much wider than the others, as lists. Merged cells can change the layout.

In interactive HTTPS tabs on Linux, the new-tab menu accepts ordinary public HTTPS links. You can review the destination and open it with a separate sign-in or in Reader Mode.

Writing Assistant remains available for offline plain-text edits in Markdown Studio without Browser. A Browser draft requires an enabled trial build. With **Keep unfinished work** on, one Browser draft can be recovered locally. **Send to Studio** opens it as Markdown; check the receipt and save important text. If Browser loses contact with QuireHut, copy the text into a document instead. Website fields and sign-ins are not recovered. The Linux preview also offers rewriting in some website text boxes. For rich text, check the formatting after pasting a suggestion.
