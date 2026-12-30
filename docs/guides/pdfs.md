# PDFs, forms, redaction and tables

[Features](../tools.md) / **PDFs & forms** · Windows, macOS & Linux · 100% offline

Edit text directly on the page, shrink PDFs to exact upload limits, permanently remove sensitive information, fill and sign forms, merge pages, extract tables to Excel and print booklets — all without uploading your documents.

![QuireHut PDF editor showing page thumbnails, inline paragraph editing and font settings](../screenshots/show-pdf.webp)

## Compress a PDF to 500 KB {#compress-a-pdf-to-500-kb}

Shrink a PDF to meet a strict portal upload limit while checking that small print stays legible.

- **Tool:** **All tools → Compress PDF**
- **Input / output:** Any PDF → smaller PDF copy (original stays untouched)

1. Open **Compress PDF** and add your file. Check **What makes it large** to see whether pictures, scans or fonts use the most space.
2. Set **Compression** to **Custom target size**. Under **Size limit**, choose **500 KB** and pick **At most** (if 500 KB is allowed) or **Under** (strict limit).
3. Choose **Compress**. Check the measured byte size and inspect small print at **200%** zoom with the divider or side-by-side preview.
4. Choose **Save as…**, then reopen the saved copy from disk to verify readability and final size.

If no result fits while keeping selectable text, review **What you can do**. Rebuilding pages as images can reach smaller sizes, but removes links, form fields and searchable text unless you run text recognition afterwards. [Full compression reference](../help.md#compress-a-pdf)

## Edit text and pages in a PDF {#edit-a-pdf}

Correct a sentence or adjust layout without re-creating the document. Lines you do not change stay exactly as they were, with their own font.

- **Tools:** Open PDF → **Read and search**, **Edit**, **Add text and pictures**, **Highlight and comment**, **Find and replace text**, **Watermark PDF**, **Picture watermark for PDF**, **Page numbers**, **Page labels**

1. Open the PDF and choose **Edit → Type** to click into a paragraph, or **Select** to move, resize or delete text, pictures and shapes.
2. Use **Find and replace text** to inspect every match before changing words, or **Highlight and comment** to mark notes.
3. Keep **Layout: Preserve** to leave other items in place, or switch to **Flexible** and review the preview before clicking **Apply**.
4. Choose **Save a copy** and compare line endings, page breaks and fonts against your original.

Vertical writing cannot be edited, and tables edit one cell at a time. [Full PDF editor reference](../help.md#edit-a-pdf)

## Redact a PDF permanently {#redact-a-pdf}

Remove names, account numbers or private sections so nothing remains hidden underneath. A black shape or highlight does **not** remove underlying text — use **Redact**.

- **Tool:** Open PDF → **Redact** (or **All tools → Find and redact** to mark matching words across pages)

1. Open the PDF and select **Redact**. Drag over each area you want to remove (or use **Find and redact** to locate matching terms).
2. Choose **Remove marked content**. QuireHut rebuilds redacted pages as images and searches the result to verify the marked words are gone.
3. Choose **Save a copy** (signed or original files are never overwritten). Reopen the copy and try searching for a removed word to confirm it is gone.

Because redacted pages become images, text is no longer selectable unless you run [text recognition](images-scans.md#make-a-scan-searchable) afterwards. [Check hidden text and privacy](../privacy.md#share-a-file-safely)

## Fill and sign a PDF {#fill-and-sign-a-pdf}

Complete application forms without printing or scanning.

- **Tool:** Open PDF → **Fill & Sign**
- **Requirements:** An unsigned PDF with standard fillable fields (older XFA forms cannot be filled).

1. Select **Fill & Sign → Fill in**, type in the fields and press **Tab** to move between them.
2. Review any missing required fields and choose **Apply**.
3. For a visible mark, choose **Add a visual signature or initials**, then **Draw or type visual mark**. Draw or type your signature, select **Use signature**, place it on the page and choose **Add to page**.
4. Choose **Save a copy** and reopen it to verify every answer and signature.

A visible mark does not verify identity. If the recipient requires a digital signature, use **Sign with a certificate** (`.p12` or `.pfx` file; system keychains are not used) as your final step. Use **Build a form** to add fillable fields, **Fill many copies of a form** to populate a form from CSV, or **Form data to a file** to export field values as CSV, JSON or XFDF. See [fill many forms from a spreadsheet](../help.md#fill-many-forms-from-a-spreadsheet).

![The name and news columns mapped to fields for four copies of a PDF form](../screenshots/forms.webp)

## Merge, split and organise PDFs {#merge-pdfs}

Combine a cover letter with supporting documents, pair front-and-back scans, extract or remove specific pages, resize pages or put several pages on one sheet.

- **Tools:** **All tools → Merge**, **Combine front and back scans**, **Split**, **Extract pages**, **Remove pages**, **Rotate pages**, **Crop pages**, **Organise pages**, **Change page size**, **Several pages per sheet**, **New PDF**

1. Open **Merge** and choose your files. Drag files or use arrows to set the order.
2. Leave **Start each file on a front page** off unless you need duplex front pages.
3. Choose **Merge**, then **Save as…**, and verify page order in the combined copy.

Keep digitally signed originals separately — their signatures do not authenticate a newly combined file.

## Convert PDFs, Word, Excel, slides and web pages {#convert-pdfs-and-office}

Turn Office documents, web pages, plain text or pictures into PDFs, or convert an existing PDF into Word, PowerPoint, Markdown, plain text, HTML, images or archival PDF/A-2b — all locally on your computer.

- **To PDF:** **Documents to PDF** (Word `.docx`, `.odt`, `.rtf`), **Spreadsheet to PDF** (`.xlsx`, `.ods`, `.csv`), **Slides to PDF** (`.pptx`), **Web page or text to PDF**, **Images to PDF**, **PDF for archiving** (PDF/A-2b) and **PDF to greyscale**.
- **From PDF:** **PDF to Word**, **PDF to PowerPoint**, **PDF to Markdown**, **PDF to text**, **PDF to web page**, **PDF to JPG / PNG / WebP** and **Extract pictures**.
- **Requirements:** Modern formats (`.docx`, `.xlsx`, `.pptx`, `.odt`, `.rtf`, `.csv`, HTML, text) convert with built-in engines; older `.doc`, `.xls`, `.ppt` and `.odp` files require LibreOffice on your computer.

1. Open the conversion tool from **All tools** (for example, **PDF to Word** or **Documents to PDF**) and add your file(s).
2. Review format options and warnings (PDF-to-Word and PDF-to-PowerPoint layouts are approximate; scripts and remote assets are stripped from HTML).
3. Choose **Convert**, then **Save as…**, and reopen the new copy to verify layout. [Check all supported document formats](../formats.md#documents)

## Convert a PDF table or statement to Excel {#convert-a-pdf-table-to-excel}

Pull structured rows out of a PDF report or bank statement so you can check totals in Excel or [Spreadsheet Studio](spreadsheets.md).

- **Tool:** **All tools → Choose tables in a PDF** (or **PDF to Excel** for bank statements)
- **Requirements:** A PDF with selectable text. For a scanned statement, [recognise the text first](images-scans.md#make-a-scan-searchable).

1. Open **Choose tables in a PDF**, add the file and choose **Find tables**.
2. If a table was missed, choose **Mark a table**, switch between **Columns** and **Rows** and drag lines onto cell edges.
3. Choose **Create Excel file**, save the workbook and inspect both the data sheet and the **To check** sheet for uncertain cells or running-balance warnings.

## Check, protect and compare PDFs {#check-and-protect}

- **Protect PDF:** Encrypt a new PDF copy with an open password and permission settings. Passwords are never saved or logged — a forgotten password cannot be recovered.
- **Remove password:** Save an unlocked copy of a PDF whose password you know.
- **Clean before sharing & Title and details:** Strip metadata, comments and hidden details into a clean copy, or edit the document title and author fields.
- **Flatten & Repair PDF:** Flatten form fields and annotations into page content, or recover readable pages from a damaged PDF.
- **Check document & List comments:** Inspect every page for scans, hidden text (white, tiny, clipped or covered) and signatures, or export a list of comments.
- **Compare documents:** Compare two **PDF** files side by side to review text and visual changes. *(For comparing Word `.docx` copies, use [Document Studio](documents.md#letters-and-compare).)*

## Print and booklet presets {#print-documents}

Open a PDF and choose **Print** for draft, booklet, poster or manual two-sided presets (**Turn the pile by hand**, on Mac and Linux), optional hidden form values and multi-file queues. On Windows, choose the printer and two-sided printing in the Windows print window. There, pages print as pictures; check your printer output directly. [Full print reference](../help.md#print)

---

**Related guides:** [Pictures, scans & OCR](images-scans.md) · [Spreadsheet Studio](spreadsheets.md) · [Supported formats](../formats.md) · [PDF limitations](../limitations.md#pdfs)
