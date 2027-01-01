# PDF Studio {#pdf-studio}

[Features](../tools.md) / **PDF Studio** · Windows, macOS & Linux · On this computer

Open a PDF to edit it, or start with a task. Make a PDF smaller, combine documents, save selected pages or change format. Check the result before saving a copy.

<AvailabilityNotice min="1.8.0" note="In earlier versions, search All tools for the task, such as Compress PDF or Extract pages." />

In the desktop app, choose **All tools → Studios → PDF Studio**. If your PDF is already open, use the toolbar above the page.

<PageCards />

![PDF Studio with Open PDF, Create PDF and four task shortcuts](../screenshots/pdf-start.webp)

*Open a PDF to read it, start a new one or pick a task first.*

**Which save button should I use?** To keep the result of a task, choose **Save as…** under **Ready to save**. For several files, choose the button showing the number of copies or save one ZIP file. **Save draft copy** above the page saves the open PDF with your edits, without applying the task.

## Find another PDF task {#find-another-pdf-task}

| Menu | What you can do |
| --- | --- |
| [File](#convert-pdfs-and-office) | Create a PDF, change its title, [print](#print-documents) or repair it |
| [Edit](#edit-a-pdf) | Change text and pictures, find and replace words or add a watermark |
| [Pages](#merge-pdfs) | Merge, [split](#split-pdf), organise or number pages |
| [Forms](#fill-and-sign-a-pdf) | Fill in a form, create fields, export answers or sign |
| [Scan & read](images-scans.md#make-a-scan-searchable) | Recognise text, [scan paper](images-scans.md#scan-from-a-device), [find related passages or translate](../models.md) |
| [Review & protect](#check-and-protect) | Comment, [redact](#redact-a-pdf), compare, check or protect a copy |
| [Export](#compress-a-pdf-to-500-kb) | Compress, [convert](#convert-pdfs-and-office), make fields permanent or create an archive copy |

**Where did my old tool go?** Search for its old name. For example, “Extract pages” finds **Save selected pages as PDF**. In the studio, choose **Split → One PDF**.

**Will my original change?** QuireHut saves a copy unless you choose **Replace**. Signed originals stay untouched. Protected, redacted and repaired results always use new files. Undo changes the draft and leaves saved copies alone.

**What if the file is still too large?** Check the measured size. Try a different setting or [split the file](#split-pdf) if the recipient accepts several files.

**Why can’t I select text in a scan?** The words may be part of a picture. Choose **Scan & read → Recognise text** and select the languages on the page. [Check available languages](images-scans.md#make-a-scan-searchable) and review names and numbers afterwards.

## Compress a PDF to 500 KB {#compress-a-pdf-to-500-kb}

Choose **Compress → Size limit**. If the limit is 500 KB, check whether the form accepts exactly 500 KB. For a smaller copy without a fixed limit, use **Smaller file**.

1. With the PDF open, choose **500 KB**. Choose **At most** if 500 KB is allowed, or **Under** if the file must be smaller.
2. Run **Compress**. Check the measured size rather than relying on an estimate. Compare small print at **200%** with the divider or side by side.
3. At **Ready to save**, choose **Save as…** and pick a folder. Reopen it and check that the text and any form answers are readable.

![The Compress panel with the measured size of a PDF copy](../screenshots/pdf-compress.webp)

*Compare the actual size with the upload limit before saving.*

If no result fits, review **What you can do**. Rebuilding pages as images removes links, form fields and selectable text. Text recognition can make the new pictures searchable again. [More about Compress PDF](../help.md#compress-a-pdf)

## Merge PDFs {#merge-pdfs}

Choose **Merge** and add the PDFs or pictures. The open PDF is already in the list. Keep signed originals separately. Their signatures do not authenticate a newly combined file.

1. Move files into order with the arrows. Expand a file to leave out pages or move them. **Reset** restores the order and selection for that file.
2. Check the page count. Use **Start each file on a front page** only if you want blank pages added where needed for two-sided printing.
3. Choose **Merge**, check the page order and use **Save as…** to save one copy under a new name.

![The Merge panel with files in the order they will appear](../screenshots/pdf-merge.webp)

*The order of the files determines which document comes first.*

For a stack scanned in two passes, choose **Alternate front and back scans**. For one document, use **Pages → Organise pages** to reorder, rotate, crop or change the paper size. Cropping hides part of a page. Use [Redact](#redact-a-pdf) to remove private content.

## Split PDF {#split-pdf}

Choose **Split**, select the pages and choose **One PDF** or **Separate files**. Check the names and number of files.

- **One PDF** saves the selected pages together. Check the order, choose **Extract**, then **Save as…** for the copy.
- **Separate files** divides the PDF into parts. Choose how to split it, check where each part begins, then choose **Split**. Save the copies in the chosen folder or as one ZIP file.

![The Split panel with pages 2 and 4 selected for One PDF](../screenshots/pdf-split.webp)

*Check which pages will go into the copies. Change the selection if any are missing.*

Each part keeps files attached to the PDF. Check those before sharing. To remove pages from the draft, choose **Pages → Organise pages → Delete** instead.

## Convert PDFs and Office files {#convert-pdfs-and-office}

For Word to PDF, choose **Create PDF → Documents**. For PDF to Word, choose **Convert → Word**. Check the layout because it can change.

- **Create PDF** offers a blank page, pictures, documents, spreadsheets, slides, Markdown, web pages or text. For **Documents to PDF**, modern Word files, ODT and RTF work directly. Older DOC, XLS, PPT and ODP files need LibreOffice. Web pages lose scripts and remote content.
- **Convert PDF** offers Word, [Excel](#convert-a-pdf-table-to-excel), CSV, PowerPoint, plain text, Markdown, a web page or pictures. Choose **JPG pages**, **PNG pages** or **WebP pages** for whole pages. **Original pictures** saves pictures embedded in the PDF.
- **Export** also offers **Greyscale** and **Archive copy (PDF/A)**. Check any warnings before relying on an archive copy.

Review the options, choose **Convert** and use **Save as…** for a single result. Reopen the copy to check line breaks and tables. If the layout changed too much, try adjusting the source document and exporting it again. [Supported formats](../formats.md#documents)

![Convert PDF with Word, Excel, JPG pages, Plain text and eight other choices](../screenshots/pdf-convert.webp)

*Choose a format for the copy. The open PDF stays available.*

## Edit text and pages in a PDF {#edit-a-pdf}

Open a PDF to read and search it. **Find in document** searches the words on its pages. **Find a tool** looks for a task.

1. Choose **Edit → Edit text or pictures**. Click a paragraph to change words, or use **Select** to move, resize or delete text, pictures and shapes. For a new line or picture, use **Add text or pictures**.
2. Use **Find and replace** to inspect matches before changing words, or **Review & protect → Highlight and comment** to add notes.
3. Keep **Preserve** to leave other items in place, or switch to **Flexible** and review the preview before choosing **Apply**.
4. Choose **Save copy** and compare line endings, page breaks and fonts against your original.

![Editing text on a PDF page in PDF Studio](../screenshots/edit-pdf.webp)

*Check the position and spacing of your changes before saving a copy.*

For a watermark, choose **Edit → Watermark → Text** or **Image**. Under **Pages → Page numbering**, **On the page** adds printed page numbers. **In the page list** changes the labels used for navigation.

Vertical writing cannot be edited. Edit tables one cell at a time. [More about editing a PDF](../help.md#edit-a-pdf)

## Redact a PDF permanently {#redact-a-pdf}

Remove names, account numbers or private sections so nothing remains hidden underneath. A black shape or highlight does **not** remove underlying text — use **Redact**.

- **Mark areas by hand.** Open the PDF, select **Redact** and drag over each area you want to remove. Check the marks, choose **Remove marked content**, then **Save copy**.
- **Find words across pages.** Choose **Find and redact**, enter the words and select **Find places**. Review the matches and choose which ones to remove. Choose **Redact**, then **Save as…**.

QuireHut rebuilds every page of the copy as a picture and checks the result before saving it. Reopen the copy and inspect each marked area. Check for any information the search missed, especially in pictures and scans.

Because every page becomes a picture, text is no longer selectable anywhere in the copy unless you run [text recognition](images-scans.md#make-a-scan-searchable) afterwards. [Check hidden text and privacy](../privacy.md#share-a-file-safely)

## Fill and sign a PDF {#fill-and-sign-a-pdf}

Complete application forms without printing or scanning.

- **Tool:** Open PDF → **Fill & Sign**
- **Requirements:** An unsigned PDF with standard fillable fields (older XFA forms cannot be filled).

1. Select **Forms → Fill & Sign** and choose **Fill in**, type in the fields and press **Tab** to move between them.
2. Review any missing required fields and choose **Apply**.
3. For a visible mark, choose **Add a visual signature or initials**, then **Draw or type visual mark**. Draw or type your signature, select **Use signature**, place it on the page and choose **Add to page**.
4. Choose **Save copy** and reopen it to verify every answer and signature.

A visible mark does not verify identity. If the recipient requires a digital signature, use **Sign with a certificate** (`.p12` or `.pfx` file; system keychains are not used) as your final step. Use **Create form fields** to add fillable fields, **Fill forms from a spreadsheet** to populate a form from CSV, or **Export form answers** to export field values as CSV, JSON or XFDF. See [fill many forms from a spreadsheet](../help.md#fill-many-forms-from-a-spreadsheet).

![The name and news columns mapped to fields for two copies of a PDF form](../screenshots/forms.webp)

## Convert a PDF table or statement to Excel {#convert-a-pdf-table-to-excel}

Pull structured rows out of a PDF report or bank statement so you can check totals in Excel or [Spreadsheet Studio](spreadsheets.md).

- **Tool:** **Convert → Choose tables** (or **PDF to Excel** for bank statements)
- **Requirements:** A PDF with selectable text. For a scanned statement, [recognise the text first](images-scans.md#make-a-scan-searchable).

1. Open **Choose tables in a PDF**, add the file and choose **Find tables**.
2. If a table was missed, choose **Mark a table**, switch between **Columns** and **Rows** and drag lines onto cell edges.
3. Choose **Create Excel file**, save the workbook and inspect both the data sheet and the **To check** sheet for uncertain cells or running-balance warnings.

## Check, protect and compare PDFs {#check-and-protect}

Open **Review & protect** to check a file before sharing it.

- **Check document** looks for scans, hidden text and signatures. QuireHut checks the evidence in the file without going online. Missing information about a certificate stays unknown.
- **Compare PDFs** shows two files side by side. For Word copies, use [Document Studio](documents.md#letters-and-compare). Choose **Export comments** for a separate list of comments.
- **Password → Add** saves a copy with a password and permissions. A forgotten password cannot be recovered. **Password → Remove** saves an unlocked copy when you know the password. Search for **Add a PDF password** or the older name “Protect PDF”.
- **Clean before sharing** removes hidden details from a copy. To edit the title or author instead, choose **File → Title and details**.

Use **Export → Make fields and comments permanent** to turn them into page content. Keep an editable copy for changes. For a damaged file, try **File → Repair PDF**. Save the result separately and check for missing pages.

## Print and booklet presets {#print-documents}

Use **File → Print → Pages per sheet** to lay out several pages on one sheet. Choose **Print** for draft, booklet, poster or manual two-sided presets (**Turn the pile by hand**, on Mac and Linux), optional hidden form values and multi-file queues. On Windows, choose the printer and two-sided printing in the Windows print window. There, pages print as pictures. Check the first sheet before printing a batch. [Full print reference](../help.md#print)

---

**Related guides:** [Pictures, scans & OCR](images-scans.md) · [Spreadsheet Studio](spreadsheets.md) · [Supported formats](../formats.md) · [PDF limitations](../limitations.md#pdfs)
