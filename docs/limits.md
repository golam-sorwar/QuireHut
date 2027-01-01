# File limits

QuireHut has no quotas. Nothing is counted, sold or unlocked. The limits below protect your computer from very large or damaged files, or come from the file format itself. When you reach one, a message says what happened and what to do.

## Files and folders

| What                                  | Limit                                                           | If you need more                                   |
| ------------------------------------- | --------------------------------------------------------------- | -------------------------------------------------- |
| One file                              | 2 GB                                                            | Split the file first                               |
| Files in a batch                      | No limit                                                        | –                                                  |
| Files in one safe copy                | 1 million                                                       | Copy part of the folder, then the rest             |
| Folders inside folders in a safe copy | 100 levels                                                      | Copy the inner folder on its own                   |
| Quick look                            | Up to 25 rows and 12 columns, or about 8,000 characters of text | Open the file to read more                         |
| Private reading places                | 500 places per PDF, 300 characters per note                     | Remove a place you no longer need                  |
| Saved reading records                 | Up to 2,000 files and 4,194,304 bytes in total                  | Older positions without notes may be dropped first |
| Files kept in History                 | The last 200                                                    | Your saved files stay where they are               |

Large batches wait their turn. **Settings → General → Speed** decides how many files are worked on at once.

## Sheets, letters and notes

- **Edit as Word** reads up to 2,097,152 bytes of plain text, 10,000 paragraphs and 2 million text units. Some characters count twice. Split lines longer than 1,048,576 bytes first.
- A summary can show up to 400 row groups and 24 column groups. Filter the rows first if there are more.
- A sheet can have up to 100 saved views. Views that are not in a workbook are remembered for the last 200 spreadsheets.
- A sheet can have up to 8 slicers. A column needs 1,000 or fewer different values for one.
- **What uses this cell** lists up to 100 direct uses in the visible part of the current sheet. Check the message for skipped formulas or a partial search.
- QuireHut can remember up to 50 spreadsheet links per Word file. If the links cannot be saved, the Word copy still contains the displayed values.
- A linked table in a note can contain up to 200 cells, 50 rows, 16 columns and 16 KB of values.
- The answer to a request of up to 100,000 characters can go to a note. Open a longer one as a sheet, or save it as a file.
- A JSON recipe can reshape a list in up to eight steps and keep up to 32 fields. If a result grows beyond 2 MB, choose a smaller list.
- Write a footnote or endnote as one line of plain text up to 4,096 bytes. Long notes or notes with several paragraphs can stay read-only.
- Edit a Word copy up to 32 MB with up to 10,000 paragraphs and objects and 2,097,152 bytes of text. Very detailed formatting can reach the limit sooner. Split longer documents. Use up to 1,000 recipients per letter list.
- In Document Studio, the ruler lets you indent a paragraph by up to 4 inches. On a narrow page the mark can stop sooner to leave room for text.
- Bring in up to 2,000 notes and 32 MB at a time. Split larger exports. A table in an imported file keeps its first 1,000 rows and 50 columns, a footnote its first 4,096 letters, and one note takes up to 100 pictures. A note keeps up to 50 earlier versions for 30 days.

## JSON Studio

Use a text file up to 2,097,152 bytes with at most 100,000 values. For a larger file, work on a smaller part. The table and a CSV file fit up to 250,000 cells. A saved result can be up to 8,388,608 bytes.

For an editable spreadsheet, filter to at most 999 records, 52 columns and 10,000 cells including the headings. For **Paste a patch**, keep both the input and patch to 65,536 bytes each and use at most 256 operations. Values copied by the patch can total up to 65,536 bytes, even if a later step removes them.

In **Transform**, choose up to 32 fields. **Sample data** makes up to 1,000 examples with at most 25,000 values in all. Reduce the count if a sample is too large.

[Open the JSON Studio guide](developer-tools.md#json-studio)

## Developer Tools

- Whole numbers can have up to 4,096 digits and must fit in 4,096 bits, apart from the sign.
- [Text & Encoding](developer-tools.md#text-encoding) opens up to 2,097,152 bytes, both before and after the text is read as UTF-8. Text saves and filtered reports are limited to 8,388,608 bytes.
- [Log Filter](developer-tools.md#logs-env-compare) opens larger files in sections. An event with its stack must fit in 1,048,576 bytes. The event list shows 200 results at a time.
- [Regex](developer-tools.md#dev-utilities) accepts a pattern up to 512 characters and searches the first million characters. It lists up to 200 matches. If it stops after two seconds, shorten the search.
- [Check image](developer-tools.md#check-a-picture) accepts a PNG or JPEG up to 8,388,608 bytes and 4 million pixels. Each side must be between 8 and 8,192 pixels. Up to 32 results are shown. Crop around a code if the picture is too large.
- Code 39 holds up to 40 characters. Choose Code 128 for longer labels or lowercase letters.
- A ZIP can hold up to 5,000 code pictures. Together they must fit in 67,108,864 bytes before and after compression.
- [Batch](developer-tools.md#plan-a-batch) checks up to 500 records in at most 2 million characters. Split larger lists before export. A PDF holds up to 5,000 labels on up to 250 pages. Each record allows 1 to 100 copies and a single line of up to 128 characters for its caption. Each side of the paper can be 50 to 500 mm. Use up to 50 rows and 50 columns, with at least 10 mm on each side of a cell.

## Sample records and local requests

In **Live**, select up to 100 messages. Check up to 2,097,152 bytes of text at a time. A saved message file can use up to 8,388,608 bytes.

One request can protect up to 128 secret values totalling 65,536 bytes. A password and the longer text that contains it can count separately. If the request exceeds the limit, remove unnecessary credentials before trying again.

Use up to 100,000 sample rows and five million cells across all tables. A project can use up to 4,194,304 bytes and an imported collection up to 2,097,152 bytes. Keep typed bodies within 1,048,576 bytes. Each file and answer can use up to 104,857,600 bytes. You can run up to 10,000 requests with up to 50 rows at once. Set the wait between 1 and 300 seconds. Live keeps up to 10,000 messages or 33,554,432 bytes, whichever fills first. The console shows the last 200 requests. The mock server accepts up to 200 routes and shows the latest 200 requests.

For local tests run from the command line, choose a CSV, TSV or XLSX file up to 8,388,608 bytes with up to 256 columns. Give each column a different heading. Multiply the number of data rows by the number of requests in the project. Keep the total at or below 10,000. Split larger lists into separate runs.

## Email Sandbox

One mailbox can have up to 128 connections at a time. When your app controls Email Sandbox on this computer, each request body can be up to 1,048,576 bytes. A message can have up to 1,000 different recipients. QuireHut handles four messages larger than 1,048,576 bytes at once. If another large message waits longer than 30 seconds, the sender receives a temporary error and can try again.

One test message can be up to 52,428,800 bytes, including the message text and encoded attachments. The saved files can be smaller than the message that carried them. A message with a single line longer than 2,097,152 bytes is refused with an error your app can read.

Picture previews accept up to 8,388,608 bytes and PDF previews up to 20,971,520 bytes. Long text previews show the first 524,288 bytes. If a preview is unavailable, you can still save the attachment. [Inspect a message](developer-tools.md#inspect-a-message)

## QuireHut Computer Care

| Check                       | How much one review covers                                                                                                                                                                                                                                                                                                  |
| --------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Care Check                  | After five minutes, check the age of the reading. Confirm personal copies within five minutes. Optional history keeps 24 sets of totals. The ignore list holds 100 sources                                                                                                                                                  |
| Tidy Downloads              | Up to 4,096 entries and 256 choices in about three seconds. Confirm within five minutes. Up to 2,048 outstanding records                                                                                                                                                                                                    |
| Projects at rest            | Up to 25,000 entries in about five seconds. Confirm within five minutes                                                                                                                                                                                                                                                     |
| Review copies               | Up to 128 files including the keepers. Choose one keeper in each group                                                                                                                                                                                                                                                      |
| Watch an installation       | Checks about every 30 seconds for up to five minutes while open                                                                                                                                                                                                                                                             |
| Changes this session        | Up to 64 actions in this window                                                                                                                                                                                                                                                                                             |
| Space Map                   | Up to 50,000 entries in about 1.25 seconds on the first pass, then five million in about five minutes. Each area has its own limit of 5,000 then two million entries. The home folder counts as one area on the deeper personal check. Up to 24 large entries per area. Folder view keeps up to 1,024 entries ready to open |
| Large file selection        | Up to 32 files in the same folder. Pick that folder within ten minutes of the reading. A new reading or a change of access can invalidate the selection sooner                                                                                                                                                              |
| Permissions on a Mac        | Three personal folders and a separate check covering up to three protected folders. These results cannot verify all app data                                                                                                                                                                                                |
| Connected drives            | Up to 16 local drives when looking for apps. Locations vary by system                                                                                                                                                                                                                                                       |
| Folder sizes                | Up to 1,000,000 entries, 24 levels and about three minutes of active checking. Resume a pause within five minutes. The 100 largest top-level entries and five recent readings can be shown. Save up to 12 totals on this device                                                                                             |
| Matching files in Space     | Up to 100,000 entries in the first 30 seconds, for all folders together. 16 GB per file and 64 GB read in about 120 seconds. Up to 80 groups with 12 names each                                                                                                                                                             |
| Similar pictures and videos | Up to 256 previews of JPEG, PNG, WebP or HEIC pictures (up to 64 MB each) and up to 48 videos (up to 4 GB each)                                                                                                                                                                                                             |
| Check copies in Clean up    | Choose 2 to 128 files, each up to 16 GB. Comparisons can read 64 GB in total, counting both files of each pair                                                                                                                                                                                                              |
| Developer & AI tools        | Up to 4,096 entries and 32 model rows per source. About three seconds for all sources                                                                                                                                                                                                                                       |
| Trash on Mac and Linux      | Up to 20,000 entries and 24 levels in about five seconds                                                                                                                                                                                                                                                                    |
| Cache review                | Up to 100,000 entries in about 15 seconds. Browser files must be at least 7 days old, except a packed cache on Windows that moves as a whole. Other cache files must be at least 30 days old                                                                                                                                |
| Moves and Recovery          | Up to 32,768 items per batch, 64 batches and 65,536 held items in Recovery. Each record can use up to 8,388,608 bytes. Confirm separate previews within five minutes or check again                                                                                                                                         |
| Apps                        | Up to 48,000 entries in about eight seconds for the list. An app change uses a separate check of up to 6,000 entries in about 1.5 seconds. Compare up to eight apps at once                                                                                                                                                 |
| App removal                 | Up to 16 open reviews. Confirm one app within five minutes. Check its status in the same review within one hour                                                                                                                                                                                                             |
| App leftovers               | Eligible cache entries must be at least 30 days old. Eight named app layouts and a separate check for verified Flatpak installations are supported. Each move follows the same preview and Recovery limits. Permanent deletion is unavailable                                                                               |
| Recent list                 | Up to 200 entries including newer ones when undoing a clear. One cleared list can be restored during this session                                                                                                                                                                                                           |
| Running apps                | Each reading checks up to 16,384 processes. See ten top groups or search for a particular app                                                                                                                                                                                                                               |
| Performance                 | Up to 32 jobs and 256 files. Sampling takes up to 30 readings about two seconds apart                                                                                                                                                                                                                                       |
| Maintenance panel           | Refresh space estimates after five minutes. Check temporary space every 1, 5 or 15 minutes or weekly. The tab keeps the last 20 checks                                                                                                                                                                                      |
| Background checks           | Choose every 1, 5, 15, 30 or 60 minutes. Choose a low space warning, a CPU threshold of 10–100% or both. The last 20 checks stay in memory. The weekly check keeps up to 26 readings of free space                                                                                                                          |
| Automatic release           | Off, 7 or 30 days. It works in the background and waits until your clock has run steadily for 15 minutes. Opening Recovery deletes nothing                                                                                                                                                                                  |

A slow drive can take longer. If a review is partial, choose a smaller folder or fewer files. Leaving Performance or Maintenance stops its panel timer. Optional [background checks](help.md#get-warnings-while-quirehut-is-open) replace the Maintenance timer and run while QuireHut is open.

## Video editor

| What                                  | Limit        | If you need more               |
| ------------------------------------- | ------------ | ------------------------------ |
| Clips in one project                  | 200          | Make the video in parts        |
| Title cards in one project            | 200          | Make the video in parts        |
| Pictures laid over the video          | 50           | Make the video in parts        |
| Subtitle lines in one project         | 200          | Split the subtitles into parts |
| Width or height of the exported video | 4,096 pixels | Choose a smaller size          |

## PDFs

The reader keeps a small set of nearby pages ready. A large page can still be read in smaller pieces at the same sharpness. Older pages load again when you return.

| What                          | Limit                                         | If you need more                    |
| ----------------------------- | --------------------------------------------- | ----------------------------------- |
| Blank pages added in one step | 1 million                                     | Repeat the step                     |
| Page width or height          | About 5 metres                                | PDF readers refuse larger pages     |
| Password length               | 127 characters, fewer with accents or symbols | Choose a shorter password           |
| Sharpness of redacted pages   | 72 to 600 DPI                                 | 300 DPI is enough for most printing |
| Search results shown          | 100,000                                       | Search for a longer word or phrase  |
| Letters in a form field       | Set by whoever made the form                  | Ask them for a larger field         |

## Pictures

| What                    | Limit                | If you need more               |
| ----------------------- | -------------------- | ------------------------------ |
| Picture size            | About 400 megapixels | Make the picture smaller first |
| Longest side of a WebP  | 16,383 pixels        | Save as PNG or JPG             |
| Longest side of a JPG   | 65,500 pixels        | Save as PNG or TIFF            |
| Enlarging by percentage | 20 times the size    | Enter the size in pixels       |

A **Largest file allowed** that you set is never exceeded. If a picture can't be made that small, QuireHut tells you the smallest size it reached.

## Office files, spreadsheets and Markdown

| What                                                              | Limit                                                                                                                                                        | If you need more                                                |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------- |
| Editing cells                                                     | Up to 10,000 individual cell changes and 898,000 bytes of changes per sheet. Undo keeps up to 200 steps per sheet                                            | Save a copy and reopen it to continue                           |
| Saving several Excel sheets together                              | Up to 32 changed sheets and 900,000 bytes of changes in all. Large workbooks support changes to cells across sheets. Some layout changes need a smaller copy | Save and reopen a copy between groups                           |
| Filling a long formula column                                     | One column below the heading in an unsorted, unfiltered CSV or TSV. Use numbers from the same row, through row 1,048,576                                     | Restore the original order and clear filters first              |
| Reshaping tables                                                  | Up to 24 steps, 64 additional files, 1,024 columns, 2,100,000 cells and 50,331,648 bytes of text                                                             | Work in smaller groups                                          |
| Pictures on a sheet                                               | Up to 200 are shown. A new one can have 24 MB and 60 million pixels, and the workbook 31 MB with it                                                          | The others stay in the file. Make a large picture smaller first |
| Summary charts                                                    | Up to 12 groups with totals                                                                                                                                  | Narrow the summary first                                        |
| Decimals shown in a cell                                          | Up to 10                                                                                                                                                     | The cell keeps its full value                                   |
| Saving spreadsheet values as Excel                                | Up to 1,048,576 rows and 16,384 columns                                                                                                                      | Export smaller selections                                       |
| Printing a sheet                                                  | Up to 50,000 cells, 256 columns and 1,000 pages at once                                                                                                      | Print a smaller selection                                       |
| Paste special, splitting text and removing duplicates             | Up to 10,000 cells. A text can be split into up to 50 parts                                                                                                  | Work on fewer rows at a time                                    |
| Printing spreadsheet values to PDF                                | Up to 32 columns and 120,000 cells at a time                                                                                                                 | Choose fewer columns or split the rows                          |
| Colour rules on a sheet                                           | Shown for up to 1,000,000 cells of all rules together. Long texts count as several cells                                                                     | Use rules for fewer cells                                       |
| Checks on a sheet                                                 | 50,000 groups of cells                                                                                                                                       | Use one check for cells that stand together                     |
| Page breaks set by hand                                           | 1,000 on a sheet. A sheet with more keeps them, but they can't be changed                                                                                    | Change them in Excel                                            |
| Changes to rules, checks, names, protection, pages and new sheets | 200 in one workbook, or 1 GB of working copies                                                                                                               | Save a copy and go on there                                     |
| Tables in a Word copy                                             | Up to 100 rows, 16 columns, 1,000 cells and 524,288 bytes of text                                                                                            | Divide a long table                                             |
| Word page settings                                                | Paper from 13 to 558 mm wide and high, with at least 20 mm of room for text. 12 lines and 2,000 letters for a header or footer                               | Choose smaller margins, or shorten the header                   |
| Word pictures                                                     | Up to eight added pictures in one copy                                                                                                                       | Save the copy and open it to add more                           |
| Recovery for Word and spreadsheets                                | Up to 64 drafts together for seven days. A Word draft can use 8,388,608 bytes and a sheet draft 1,048,576 bytes                                              | Save a copy before closing                                      |
| Notebook backup                                                   | Up to 20,000 notes and 20,000 pictures, 134,217,728 bytes of each. Each picture can use up to 8,388,608 bytes                                                | Check which files were left out                                 |
| Differences sent to a note                                        | Up to 100 exceptions, 1,000 row references, identifiers and differences combined, and 131,072 bytes of text                                                  | Filter the list or save CSV exceptions                          |
| Saved searches                                                    | 64 per notebook                                                                                                                                              | Remove a search to make room                                    |
| Smaller spreadsheet previews                                      | 268,435,456 bytes and up to five million cells                                                                                                               | Split the workbook if it needs too much memory                  |
| Large CSV and TSV files                                           | Up to 1,073,741,824 bytes and five million rows, depending on available memory                                                                               | Open fewer rows                                                 |
| Private page notes                                                | 300 characters each                                                                                                                                          | Put longer text in a linked note                                |
| Task calendars                                                    | 2,097,152 bytes per file                                                                                                                                     | Split the calendar                                              |
| Notebook                                                          | 20,000 notes and 134,217,728 bytes                                                                                                                           | Move older notes to another folder                              |
| One note                                                          | 2,097,152 bytes of text                                                                                                                                      | Split the note                                                  |
| Pasted or dropped picture                                         | 8,388,608 bytes                                                                                                                                              | Reduce the picture first                                        |
| Reminders                                                         | 10,000                                                                                                                                                       | Reuse an existing reminder                                      |
| Spreadsheet used to fill forms                                    | 64 MB, about a million rows                                                                                                                                  | Split the file                                                  |
| Long numbers in Excel                                             | 15 digits                                                                                                                                                    | Longer ones are kept as text, so no digit is lost               |
| Name of an Excel sheet                                            | 31 letters                                                                                                                                                   | The name is shortened                                           |
| Markdown document                                                 | 32 MB                                                                                                                                                        | Divide it into chapters                                         |

If a file still doesn't open, see [troubleshooting](troubleshooting.md) or [what QuireHut can't do yet](limitations.md).

## Browser preview

These limits apply to [local Browser trials on Linux and Windows](help.md#browser-and-writing-assistant). Public releases after 1.3.1 disable Browser, including Reader Mode, on every system.

Reader Mode reads up to 1,048,576 bytes per web page and rejects unusually complex pages. Open larger pages in your usual browser. For writing, select up to 16,384 text units at a time. Some characters use two units. Suggestions can contain twice as many units. Choose a smaller passage if the limit is reached. These checks protect memory and keep editing responsive.

Reader sends a table to Markdown Studio as a list if filling in missing columns would make it more than eight times its original size in cells.

Browser can keep up to 8,388,608 bytes of sent article text across tabs for retries. If you reach the limit, save those articles in Studio and close their Browser tabs before sending more.

The Linux preview is not in the installers. It accepts local HTTP addresses with an explicit port of 1024 or higher. Some ports and routes are reserved for private services. If a server responds slowly or needs unsupported features, use your usual browser.

The Linux preview handles one download at a time per interactive tab. Finish or cancel it before starting another in that tab. The link must return an attachment within 30 seconds of the click. This protects against stale requests. The transfer itself has no countdown.

**Offer open tabs next time** keeps up to 32 tabs.

Browser memory targets are preferences. They never cap the number of open tabs. Only inactive reading pages with a safe address can unload. Live sites and development sessions can keep using memory above the target. For a very large text field, copy a shorter selection to the Browser draft.

With **Keep unfinished work** on, Browser can retain one draft of up to 1,048,576 bytes. Longer drafts cannot be recovered; copy important text before closing. Recovery does not include website fields or sign-ins.
