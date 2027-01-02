# Limits in the code

The [everyday page](limits.md) lists the limits people meet. This one names every limit with the file and the text that sets it.

`cargo test -p ff-broker --test limits` checks that this table matches the code.

## Kinds

- **User setting:** a value somebody chose. It is never exceeded, and never applied without being shown.
- **Format limit:** the file format or its readers can't store more.
- **Safety measure:** keeps one file from using up the memory or the disk of the computer. The message says how much is needed and what to do instead.
- **Concurrency:** how much happens at the same time. All of the work is still done.
- **Display:** how much is shown at once. The rest is counted and can be reached.

## Removed

| Was | Now |
| --- | --- |
| At most 20,000 files from a folder, and the rest left out without a message | Every file |
| At most 2,000 empty pages in a new document, and 1,000 inserted | A million in one step, because of memory |
| At most 5,000 forms filled from a data file | Any number |
| 10 × 10 pages on a sheet or contact sheet | As many as leave 2 mm for each |
| Posters of at most 20 × 20 sheets | Any number |
| Search stopped at 5,000 matches without a message | 100,000, and a message beyond that |
| Pages to pictures at 1,200 DPI at most, and 16,384 pixels on a side | As much as fits in memory |
| 50 key sentences | Any number |
| Six favourites | Any number |
| 1,000% in a batch | 2,000%, as elsewhere |

## Spreadsheet Studio, notes and API Studio

`apps/desktop/src/words/ImportText.vue` accepts up to 2 MiB of UTF-8, with 1 MiB per worker section. `apps/desktop/src/words/clean.ts` limits the copy to 10,000 paragraphs and 2,000,000 UTF-16 units. `apps/desktop/src/components/devtools/api/liveReview.ts` limits a selection to 100 messages, a check to 2 MiB and JSON Lines output to 8 MiB.

The reviewed scan table uses `apps/desktop/src/lib/review.ts` and the shared transfer check. A page must fit 100 rows, 16 columns, 1,000 cells and 128 Ki characters. Each word is limited to 32,767 characters. An uneven table is refused.

`apps/desktop/src/lib/studio/transform.ts` accepts 32 mappings. `apps/desktop/src/lib/studio/samples.ts` limits generation to 1,000 samples, 25,000 values and depth 16. `apps/desktop/src/lib/devtools/utilities.ts` bounds integer conversion to 4,096 digits and a 4,096-bit magnitude.

| Limit | Kind | Source | If you need more |
| --- | --- | --- | --- |
| Indexed cell windows up to 512 rows, 256 columns and 16,384 cells | display | `crates/worker/src/table.rs` `rr.len() > 512` | Request another window |
| 10,000 individual edits and 898,000 bytes of cell edits per sheet | safety measure | `crates/worker/src/table/changes.rs` `self.entries.len() > 10000` and `check_message(&edits, 898_000)` | Save and reopen a copy |
| 200 undo steps per sheet | display | `crates/worker/src/table/changes.rs` `KEPT: usize = 200` | Save intermediate copies |
| 128 layout steps and 512 links or comments per workbook save | safety measure | `crates/convert/src/workbook/edit/metadata.rs` `(&mut self.other, 128)` and `(&mut self.small, 512)` | Save intermediate copies |
| 32 changed sheets per batch | safety measure | `crates/convert/src/workbook/edit.rs` `batch.len() > 32` and `crates/convert/src/workbook/stream_save.rs` `sheets.len() > 32` | Save fewer sheets together |
| 32 MiB workbook input and 900,000 bytes of parameters for a regular edit | safety measure | `crates/convert/src/workbook/edit.rs` `data.len() > SIZE` and `len() > 900_000` | For large Excel files use streamed cell edits across up to 32 sheets |
| Streamed Excel row buffer up to 16 MiB | safety measure | `crates/convert/src/workbook/stream_save.rs` `MAX_ROW: usize = 16 << 20` | Split extremely wide rows |
| Dropdown list up to 255 UTF-16 units including separators | format limit | `crates/convert/src/workbook/edit/rules.rs` `joined.encode_utf16().count() > 255` | Use shorter choices |
| 1,000,000 cells for all colour rules of a sheet together | display | `crates/convert/src/workbook/aside.rs` `CELLS: usize = 1_000_000` | Later rules are kept in the file and not shown |
| 50,000 groups of cells for all checks of a sheet | safety measure | `crates/convert/src/workbook/aside.rs` `GROUPS: usize = 50_000` | Use one check for cells that stand together |
| 1,000 page breaks and 1,000 pages for a fitted print | safety measure | `crates/convert/src/workbook/edit/page.rs` `v.len() <= 1000` and `a <= 1000 && b <= 1000` | Change them in Excel. What was not changed stays as it is |
| 200 changes to rules, checks, names, protection, pages and new sheets, or 1 GiB of working copies | safety measure | `crates/worker/src/table/changes.rs` `STAGES: usize = 200` and `STAGED: u64 = 1 << 30` | Save a copy and go on there |
| Up to 50,000 cells and 1,000 pages in one print | safety measure | `apps/desktop/src/spreadsheet/paper.ts` `MOST = 50_000` and `apps/desktop/src/spreadsheet/pages.ts` `pages.length > 1000` | Print a smaller part |
| Paste special for up to 10,000 copied cells | safety measure | `apps/desktop/src/spreadsheet/LargeWorkbook.vue` `h * w > 10000` | Copy a smaller part |
| Split text and remove duplicates for up to 10,000 cells and 50 parts | safety measure | `apps/desktop/src/spreadsheet/TidyPanel.vue` `rows * props.columns > 10000` and `most > 50` | Choose fewer rows, or use Clean for a text table |
| 1,024 bytes per formula and up to 24 nested evaluations | safety measure | `crates/convert/src/workbook/edit/calculate.rs` `self.visiting.len() >= 24` and `expr.len() > 1024` | Shorten the expression or split the calculation |
| Up to 10 decimals in a cell format | safety measure | `crates/convert/src/workbook/edit/styles.rs` `places > 10` | The cell keeps its full value |
| Up to 10,000 cells in an array result | safety measure | `crates/convert/src/workbook/edit/calculate.rs` `input.items.len() > 10000` | Choose a smaller result range |
| Up to 1,000 individual formula warnings | display | `crates/convert/src/workbook/edit/calculate.rs` `.take(1000)` | Recalculate the workbook in Excel |
| Up to 12,000,000 cells read together to calculate formulas without results | safety measure | `crates/convert/src/workbook/edit/calculate/solve.rs` `const BUDGET: usize = 12_000_000;` | The other formulas stay empty and are named. Calculate them in Excel |
| Groups of rows and columns: 7 levels, 50,000 rows in one step, 2,000 groups of rows and as many of columns shown | format, safety measure | `crates/convert/src/workbook/outline.rs` `DEEPEST`, `GROUPS`; `crates/convert/src/workbook/edit/levels.rs` `50_000` | Group in smaller steps. A sheet with more groups shows none, and the file keeps them |
| Saved views: 100 for each sheet, 32 filters, 1,000 chosen values, 5 sort columns, names of 64 characters | safety measure | `crates/convert/src/workbook/views.rs` `VIEWS: usize = 100`, `FILTERS: usize = 32`, `VALUES: usize = 1_000` and `SORTS: usize = 5` | Delete a view or choose fewer values |
| Views on this computer for 200 spreadsheets, 256 KB each and 8 MB together | safety measure | `crates/broker/src/sheet/kept.rs` `FILES: usize = 200`, `ONE: usize = 256 << 10` and `ALL: usize = 8 << 20` | The spreadsheet used longest ago goes first |
| Slicers: 8 for each sheet, 1,000 different values in a column | safety measure | `crates/worker/src/table/slices.rs` `COLUMNS: usize = 8`, `crates/convert/src/workbook/views.rs` `VALUES: usize = 1_000`, `apps/desktop/src/spreadsheet/slicers.ts` `MOST_SLICERS` | Close a slicer, or use the filter |
| One large CSV or TSV formula fill up to worksheet row 1,048,576 and 64 MiB of result text | safety measure | `crates/convert/src/workbook/store/fill.rs` `end >= 1048576` and `self.bytes.len() > 64 << 20` | Split the input and keep original order |
| Clean copy up to 24 steps and 64 additional files | safety measure | `crates/worker/src/table/shape.rs` `steps.len() > 24` and `files.len() > 64` | Split the operation |
| Each additional source up to 64 MiB | safety measure | `crates/worker/src/table/shape.rs` `file.metadata()?.len() > 64 << 20` | Split the source |
| Reshape up to 1,024 columns, 2,100,000 cells and 48 MiB of values | safety measure | `crates/worker/src/table/shape.rs` `names.len() > 1024` and `row.len() > 2_100_000` | Filter before reshaping |
| 200 pictures shown on a sheet | safety measure | `crates/convert/src/workbook/edit/picture.rs` `MOST: usize = 200` | The others stay in the file |
| Pictures up to 24 MiB and 60 million pixels, shown or inserted on a sheet | safety measure | `crates/convert/src/workbook/photo.rs` `BYTES: u64 = 24 << 20` and `PIXELS: u64 = 60` | Make the picture smaller |
| New pictures on a sheet get up to 2,560 pixels and 4 MiB | safety measure | `crates/convert/src/workbook/photo.rs` `SIDE: u32 = 2560` and `KEPT: usize = 4 << 20` | Larger ones are made smaller |
| 64 MiB of new pictures in an open workbook, and 31 MiB for the workbook with them | safety measure | `crates/worker/src/table/changes/pictures.rs` `KEPT_BYTES: usize = 64 << 20` and `WORKBOOK: u64 = 31 << 20` | Save a copy and go on there |
| Up to 1,000 characters describe a picture on a sheet | safety measure | `crates/convert/src/workbook/edit/picture.rs` `WORDS: usize = 1000` | Write the rest in a cell |
| Up to 12 groups with totals in a summary chart | display | `apps/desktop/src/spreadsheet/SummaryChart.vue` `slice(0, 12)` | Filter the summary |
| Excel chart writer up to 1,000 labels and 12 series | safety measure | `crates/convert/src/workbook/edit/chart.rs` `!(1..=1000).contains(&n)` and `!(1..=12).contains(&series)` | Reduce the series or labels |
| Excel value export up to 1,048,576 rows and 16,384 columns | format limit | `crates/convert/src/workbook/give_back.rs` `self.cols.len() > 16384` and `self.rows.len() > 1048576` | Split the selection |
| Printable PDF up to 32 columns and 120,000 cells | safety measure | `crates/convert/src/workbook/give_back.rs` `rows.len().saturating_mul(cols.len()) > 120_000` | Export smaller selections |
| 64 local drafts shared by sheets and Word documents for up to seven days | safety measure | `crates/broker/src/sheet/draft.rs` `count >= 64` and `7 * 86400` | Save or discard earlier drafts |
| 1 MiB per sheet draft and 8 MiB per Word draft | safety measure | `crates/broker/src/sheet/draft.rs` `MAX_BYTES: usize = 8 << 20` and `MAX_BYTES } else { 1 << 20` | Save a copy if recovery is unavailable |
| Tables up to 100 rows, 16 columns, 1,000 cells and 512 KiB of text in a Word copy | safety measure | `crates/convert/src/words/table.rs` `cols * self.rows.len() > 1000` and `sum::<usize>() > 512 << 10` | Split the table |
| Up to 64 saved searches per notebook | safety measure | `crates/broker/src/notebook/preferences.rs` `searches.len() <= 64` | Remove a saved search |
| Response to sheet up to 100 MiB, 512 record fields and 50 million cells | safety measure | `crates/worker/src/api_table.rs` `LIMIT: usize = 100 << 20` and `columns.len().saturating_mul(count) > 50_000_000` | Choose fewer records |
| Indexed CSV and TSV input up to 1 GiB | safety measure | `crates/convert/src/workbook/store.rs` `MAX_BYTES: usize = 1 << 30` | Split the file |
| Up to 500 tables on one sheet, with headings of up to 255 letters | format limit for the headings, safety measure for the number | `crates/convert/src/workbook/tables.rs` `const LONGEST: usize = 255;` and `crates/convert/src/workbook/edit/tables.rs` `const MOST: usize = 500;` | Use another sheet or a shorter heading |
| Indexed tables up to five million rows | safety measure | `crates/convert/src/workbook/store.rs` `MAX_ROWS: usize = 5_000_000` | Split the input |
| Private page notes up to 300 characters | safety measure | `crates/broker/src/places.rs` `MAX_NOTE_CHARS: usize = 300` | Link a notebook entry |
| Calendar files up to 2 MiB | safety measure | `crates/worker/src/calendar.rs` `LIMIT: usize = 2 * 1024 * 1024` | Split the calendar |
| Standard spreadsheet preview up to 256 MiB | safety measure | `crates/convert/src/workbook.rs` `MAX_BYTES: usize = 256 << 20` | Split the workbook |
| Five million cells | safety measure | `crates/convert/src/workbook.rs` `MAX_CELLS: usize = 5_000_000` | Split the sheet |
| Word copy input up to 32 MiB | safety measure | `crates/convert/src/words.rs` `b.len() > 32 << 20` | Split the document |
| 12 MiB main XML part, 10,000 paragraphs and objects and 2 MiB of block text | safety measure | `crates/convert/src/words.rs` `src.len() > 12 << 20`, `blocks.len() > 10000` and `sum::<usize>() > 2 << 20` | Split the document |
| Up to 100,000 Word runs and 4 MiB of expanded link, footnote and endnote text | safety measure | `crates/convert/src/words/rich.rs` `count > 100_000` and `4usize << 20` | Reduce repeated links and notes |
| Up to 10,000 runs per rewritten paragraph | safety measure | `crates/convert/src/words/rich.rs` `block.runs.len() > 10000` | Split the paragraph |
| Links up to 2,048 bytes and footnotes or endnotes up to 4,096 bytes | safety measure | `crates/convert/src/words/rich.rs` `s.len() > 2048` and `crates/convert/src/words/notes.rs` `text.len() <= 4096` | Shorten the target or note |
| Nine list levels | format limit | `crates/convert/src/words/lists.rs` `list.level > 8` | Reduce nesting |
| Paragraph indents up to 4 inches on the ruler | format limit | `crates/convert/src/words/format.rs` `0..=5760` and `apps/desktop/src/words/ruler.ts` `MOST = 5760` | The ruler reserves space for text on narrow pages. Wider paper can make more of the four-inch range available. |
| Paper from 13 to 558 mm, with 20 mm of room for text | format limit: Word opens no other size | `crates/convert/src/words/page.rs` `LEAST` | Choose smaller margins or a larger paper |
| 8,000 letters per picture and 5,000 pictures for the search in notes | safety measure | `crates/broker/src/notebook/seen.rs` `LETTERS`, `PICTURES` | The oldest pictures are forgotten first. Open the note again to have them read |
| 12 lines and 2,000 letters in a header or footer | safety measure | `crates/convert/src/words/edges.rs` `LINES`, `LETTERS` | Shorten the text. A longer one in a file is kept as it is |
| 7 cm height for a new picture in a header or footer, and 12 pictures of the file shown while writing | safety measure | `crates/convert/src/words/edges.rs` `TALL`, `SHOWN` | Choose a smaller size. Pictures that are not shown stay in the file |
| Pictures of a Word file shown while writing: 4 MiB and 50 megapixels each, 500 files and 160 megapixels together, and 6 MiB of small copies | safety measure | `crates/convert/src/words/picture.rs` `LARGEST`, `DENSEST`, `MOST`, `PIXELS`, `ROOM` | Pictures that are not shown stay in the file and in the copy |
| Eight pictures added per Word copy | safety measure | `crates/convert/src/words.rs` `pictures > 8` | Open the saved copy to add more |
| 200 undo steps in the Word editor | display | `apps/desktop/src/words/editor.ts` `back.value.slice(-199)` | Save intermediate copies |
| Pasted text up to 2,000,000 UTF-16 units and 10,000 rows | safety measure | `apps/desktop/src/words/clean.ts` `text.length > 2_000_000` and `rows.length <= 10_000` | Paste in parts |
| Pasted formatting up to 524,288 UTF-16 units of HTML, 10,000 nodes, 48 levels and 4,096 text segments | safety measure | `apps/desktop/src/words/clipboard.ts` `html.length > 512 * 1024` | Larger fragments fall back to plain text |
| 1,000 letters per list | safety measure | `crates/convert/src/words/letters.rs` `table.rows.len() > 1000` | Use another list |
| 400 row groups per summary | display | `crates/convert/src/workbook/summary.rs` `convention), 400` | Filter the rows |
| 24 column groups per summary | display | `crates/convert/src/workbook/summary.rs` `WIDTH: usize = 24` | Choose fewer columns |
| 32 MiB note import | safety measure | `crates/convert/src/notes_import.rs` `MAX: usize = 32 << 20` | Split the export |
| 1,000 rows and 50 columns per table in an imported file | safety measure | `crates/convert/src/words/flow.rs` `ROWS: usize = 1_000` and `COLUMNS: usize = 50` | Open the file as a spreadsheet |
| 4,096 letters per footnote of an imported Word file | safety measure | `crates/convert/src/words/gather.rs` `NOTE: usize = 4_096` | Copy the rest of the footnote by hand |
| 2 MiB of text per imported file | safety measure | `crates/convert/src/words/flow.rs` `BODY: usize = 2 << 20` | Split the file |
| 12 MiB of Word text with its marks per imported file | safety measure | `crates/convert/src/words/gather.rs` `MAIN: usize = 12 << 20` | Split the file |
| 256 MiB per unpacked Office file and 1 GiB together per import | safety measure | `crates/convert/src/notes_import/files.rs` `UNPACKED: u64 = 256 << 20` and `ROOM: u64 = 1 << 30` | Import fewer files at a time |
| 1,000 PDF pages per imported file | safety measure | `crates/convert/src/notes_import/pdf.rs` `PAGES: usize = 1_000` | Split the PDF |
| 2,000 slides per imported file | safety measure | `crates/convert/src/notes_import/slides.rs` `SLIDES: usize = 2_000` | Split the presentation |
| 400 million points of pictures written again per import | safety measure | `crates/convert/src/notes_import/pictures.rs` `POINTS: u64 = 400_000_000` | Reduce the pictures first |
| 100 pictures per imported note | safety measure | `crates/convert/src/notes_import/files.rs` `d.pictures.len() >= 100` | Split the file |
| 2,000 imported notes | safety measure | `crates/convert/src/notes_import.rs` `COUNT: usize = 2_000` | Import several batches |
| 50 previous versions per note | safety measure | `crates/broker/src/notebook/versions.rs` `KEEP: usize = 50` | Keep a separate copy |
| 50 private spreadsheet links per Word copy | safety measure | `crates/broker/src/places.rs` `tables.len() > 50` | The values remain in the copy |
| 500 listed uses of a cell, 5,000,000 formulas per sheet, 500 input cells for steps | display | `crates/worker/src/table/whole.rs` `FORMULAS: usize = 5_000_000` and `INPUTS: usize = 500` | All uses are counted. The screen says when a sheet has more |
| 100,000,000 cells per sheet in Check workbook | safety measure | `crates/worker/src/table/whole.rs` `CELLS: usize = 100_000_000` | The screen says how many columns were checked |
| 10,000 listed differences, 64 MB per file, 32 sheets and 900 KB per step when cells are put back | safety measure | `crates/worker/src/table/earlier.rs` `LISTED: usize = 10_000` and `FILE: u64 = 64 << 20` | Put some back and compare again |
| 64 sheets and 8,000,000 cell reads when results are confirmed on saving | safety measure | `crates/convert/src/workbook/edit/calculate/settle.rs` `READS: usize = 8_000_000` and `SHEETS: usize = 64` | Other results keep their saved value and are counted |
| 100 refreshed links, 10 earlier values each, 10,000 cells per copy and 8 MiB together | safety measure | `crates/broker/src/linked_data.rs` `LINKS: usize = 100`, `EACH: usize = 10`, `CELLS: usize = 10_000` and `ALL: usize = 8 << 20` | The oldest go first |
| 50 tabs of the last day | display | `crates/broker/src/last_tabs.rs` `MOST: usize = 50` | Open other files from History |
| 64 MiB per attachment, 512 MiB of attachments, 1,000 API projects of 4 MiB in a notebook backup | safety measure | `crates/broker/src/notebook/backup.rs` `ATTACHED_BYTES: u64 = 512 << 20`, `PROJECT_FILES: usize = 1_000` and `PROJECT: usize = 4 << 20` | Copy larger files yourself |
| 1 GiB, 64 MiB per file and 100,000 entries when a backup is saved or restored | safety measure | `crates/broker/src/notebook/restore.rs` `max_total_bytes: 1 << 30` and `max_entries: 100_000` | Unpack a larger ZIP by hand |
| 200 cells per linked table | safety measure | `crates/worker/src/table.rs` `height * width > 200` | Link a smaller selection |
| 20,000 notes | safety measure | `crates/broker/src/notebook.rs` `NOTES: usize = 20_000` | Archive older notes |
| Notebook up to 128 MiB | safety measure | `crates/broker/src/notebook.rs` `BOOK_BYTES: u64 = 128 << 20` | Archive older notes |
| Note body up to 2 MiB | safety measure | `crates/broker/src/notebook.rs` `BODY: usize = 2 << 20` | Split the note |
| Pasted or dropped picture up to 8 MiB | safety measure | `crates/broker/src/notebook.rs` `PICTURE: usize = 8 << 20` | Scale down first |
| 10,000 reminders | safety measure | `crates/broker/src/reminders.rs` `MOST: usize = 10_000` | Edit a reminder |
| An API answer of 100,000 characters in a note | safety measure | `apps/desktop/src/components/devtools/api/answerText.ts` `most = 100_000` | Open it as a sheet or save it as a file |
| 100,000 sample rows | safety measure | `crates/convert/src/devtools/sample.rs` `MAX_ROWS: usize = 100_000` | Work in batches |
| Five million sample cells | safety measure | `crates/convert/src/devtools/sample.rs` `MAX_CELLS: usize = 5_000_000` | Use fewer fields |
| Sample input up to 2 MiB | safety measure | `crates/convert/src/devtools/sample.rs` `SHAPE_BYTES: usize = 2 << 20` | Select a shorter example |
| Project up to 4 MiB | safety measure | `crates/broker/src/api_studio.rs` `bytes.len() > 4 << 20` | Use smaller example bodies |
| 200 mock routes | safety measure | `crates/mail/src/mock.rs` `routes.len() > 200` | Split the project |
| 200 recent requests | display | `crates/mail/src/mock.rs` `activity.truncate(200)` | Check activity as you test |
| Typed request body up to 1 MiB | safety measure | `crates/mail/src/local_client.rs` `r.body.len() > 1 << 20` | Send a smaller example |
| Collection import up to 2 MiB | safety measure | `crates/worker/src/api_import.rs` `LIMIT: usize = 2 << 20` | Split the collection |
| File and response up to 100 MiB each | safety measure | `crates/broker/src/api_transfer.rs` `MAX: u64 = 100 << 20` | Transfer smaller parts |
| Up to 128 protected request values and 65,536 bytes in total, including credential components | safety measure | `crates/broker/src/api_transfer.rs` `request_secrets` | Remove unnecessary credentials or shorten them |
| 500 history entries | display | `crates/broker/src/api_history.rs` `LIMIT: usize = 500` | Save a report |
| 200 requests in the console | display | `apps/desktop/src/components/devtools/api/console.ts` `consoleLines = 200` | Turn on History for older ones |
| 10,000 requests and 50 concurrent rows | safety measure | `apps/desktop/src/components/devtools/api/runner.ts` `runLimit = 10000` | Split the input |
| Local CLI data file up to 8 MiB and 10,000 requests across all rows | safety measure | `crates/cli/src/api.rs` `input.path.metadata()?.len() > 8 << 20` and `saturating_mul(count) > 10000` | Use smaller batches |
| Up to 256 CLI data columns, 128 bytes per heading and 1 MiB per cell | safety measure | `crates/cli/src/api.rs` `names.len() > 256` and `cell.len() > 1 << 20` | Keep only needed columns and shorten large values |
| 10,000 live messages or 32 MiB | display | `apps/desktop/src-tauri/src/api_live.rs` `b.rows.len() > 10000` | Save messages before older ones expire |
| One live message up to 1 MiB | safety measure | `apps/desktop/src-tauri/src/api_live.rs` `MAX: usize = 1 << 20` | Send smaller messages |
| 50 kept replies, 2 MiB each and 16 MiB together | safety measure | `crates/broker/src/api_history.rs` `ANSWERS: usize = 50`, `ANSWER: usize = 2 << 20` and `ALL_ANSWERS: usize = 16 << 20` | Delete a kept reply |
| 50 saved conversations, each up to 100 messages and 256 KiB | safety measure | `apps/desktop/src/components/devtools/api/conversation.ts` `mostConversations = 50`, `mostMessages = 100` and `mostText = 256 * 1024` | Keep fewer messages |
| 20 inbox answers, each waiting up to 3 seconds | safety measure | `apps/desktop/src-tauri/src/api_send/webhook.rs` `replies.len() > 20` and `reply.delay > 3000` | Use fewer answers |

## Email Sandbox

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| SMTP message up to 50 MiB | safety measure | `crates/mail/src/smtp.rs` `MAX_MESSAGE_BYTES: usize = 50 << 20` | Allow for encoded attachments and headers |
| API request body up to 1 MiB | safety measure | `crates/mail/src/api.rs` `MAX_BODY_BYTES` | Send a smaller request body |
| Up to 128 connections per SMTP listener | safety measure | `crates/mail/src/smtp.rs` `MAX_CONNECTIONS` | Retry after another connection closes |
| Up to 1,000 distinct recipients per message | safety measure | `crates/mail/src/smtp.rs` `MAX_RECIPIENTS` | Split larger lists |
| Four messages over 1 MiB at once | safety measure | `crates/mail/src/smtp.rs` `MAX_LARGE_MESSAGES`, `LARGE_MESSAGE_BYTES`, `LARGE_WAIT` | Retry if a 30-second wait ends with SMTP 452 |
| One line of an SMTP message up to 2 MiB | safety measure | `crates/mail/src/smtp.rs` `MAX_DATA_LINE_BYTES: usize = 2 << 20` | The sender gets error 500 and the attempt is listed. Wrap long lines, as mail libraries do |
| Embedded image up to 2 MiB | safety measure | `crates/mail/src/store.rs` `MAX_INLINE_IMAGE_BYTES: usize = 2 << 20` | Use a smaller image |
| Embedded images up to 10 MiB combined | safety measure | `crates/mail/src/store.rs` `MAX_TOTAL_INLINE_BYTES: usize = 10 << 20` | Reduce image sizes |
| Up to 50 embedded images | safety measure | `crates/mail/src/store.rs` `MAX_INLINE_IMAGES: usize = 50` | Use fewer images |
| Image attachment preview up to 8 MiB | display | `crates/mail/src/store.rs` `MAX_IMAGE_PREVIEW_BYTES: usize = 8 << 20` | Save larger files separately |
| Image preview up to 10,000 pixels per side | display | `crates/mail/src/store.rs` `MAX_IMAGE_DIM: u32 = 10_000` | Reduce the dimensions |
| Image preview up to 40 megapixels | display | `crates/mail/src/store.rs` `MAX_IMAGE_PIXELS: u64 = 40_000_000` | Reduce the pixel count |
| PDF attachment preview up to 20 MiB | display | `crates/mail/src/store.rs` `MAX_PDF_PREVIEW_BYTES: usize = 20 << 20` | Save larger files separately |
| Text attachment preview up to 512 KiB | display | `crates/mail/src/store.rs` `MAX_TEXT_PREVIEW_BYTES: usize = 512 << 10` | Save to read the rest |

## QuireHut Computer Care

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| 256 Downloads choices | safety measure | `crates/broker/src/system_care/cleanup/tidy.rs` `MAX_ROWS: usize = 256` | Limit the reviewed set |
| 4,096 Downloads entries | safety measure | `crates/broker/src/system_care/cleanup/tidy.rs` `MAX_CHECKED: usize = 4096` | Top level only, about three seconds |
| 2,048 Downloads records | safety measure | `crates/broker/src/system_care/cleanup/tidy.rs` `MAX_RECORDS: usize = 2048` | Outstanding undo records, up to 4 MiB |
| 25,000 project entries | safety measure | `crates/broker/src/system_care/cleanup/catalog/project.rs` `let mut left = 25_000` | Stop after about five seconds |
| 40 archive examples | safety measure | `crates/broker/src/system_care/duplicates/archive.rs` `EXAMPLES: usize = 40` | Review partial comparisons separately |
| Three seconds for native observations | safety measure | `crates/broker/src/system_care/insight.rs` `Duration::from_secs(3)` | An unanswered query remains unknown |
| 64 recent actions | safety measure | `apps/desktop/src/lib/system-care/timeline.ts` `slice(0, 63)` | Window only |
| 20,000 entries for private work or the home Trash | safety measure | `crates/broker/src/system_care/mod.rs` `MAX_ENTRIES: usize = 20_000` | Each has its own budget. Windows uses a system bin query |
| 50,000 entries on the first pass, 5,000,000 on the deeper pass | safety measure | `crates/broker/src/system_care/space.rs` `left: if deep { 5_000_000 } else { 50_000 }` | The deeper pass replaces the first. Neither grants file access |
| 5,000 entries per area at first, 2,000,000 on the deeper pass | safety measure | `crates/broker/src/system_care/space.rs` `let mut local = if self.deep { 2_000_000 } else { 5_000 }` | The deeper personal walk counts the home tree as one area. Other areas can still appear |
| 1.25 seconds at first and five minutes on the deeper pass | safety measure | `crates/broker/src/system_care/space.rs` `Duration::from_millis(1250)` and `Duration::from_secs(300)` | Time checked between entries |
| 24 large entries per area with names enabled | display | `crates/broker/src/system_care/space.rs` `top(&mut largest, 24)` | Requires a choice to include the area |
| 24 large file candidates per category | display | `crates/broker/src/system_care/space/selection.rs` `candidates.truncate(24)` | Only eligible visible files receive a temporary selection identifier |
| 32 files from one folder and ten minutes per selection session | safety measure | `crates/broker/src/system_care/space/selection.rs` `tokens.len() > 32` and `Duration::from_secs(600)` | The current map and picker grant must agree. Recheck changed files |
| Three personal and three protected folder probes | safety measure | `crates/broker/src/system_care/permissions.rs` `check` and `probe` | Separate scopes. Each directory access check asks for the first entry, if present |
| 16 local drive roots | safety measure | `crates/broker/src/system_care/apps/discovery.rs` `volumes.iter().take(16)` | Display only. The inventory budget remains shared |
| 1,024 precomputed child entries | display | `crates/broker/src/system_care/mod.rs` `let mut preview_slots = 1024` | Other folders need a fresh walk |
| 1,000,000 entries and 180 active seconds per selected folder | safety measure | `crates/broker/src/system_care/mod.rs` `left: 1_000_000` and `Duration::from_secs(180)` | An explicit review can run longer than an automatic reading |
| Five minutes per pause | safety measure | `crates/broker/src/system_care/scan.rs` `Duration::from_secs(300)` | Resume in time or review the partial result |
| 24 dated Care Check totals and 100 ignored sources | user setting | `crates/broker/src/settings.rs` `care_totals.len() <= 24` and `care_ignored.len() <= 100` | History is opt-in. Only recognised source labels can be ignored |
| 4,096 entries per extra source, 32 models and three seconds in total | safety measure | `crates/broker/src/system_care/cleanup/catalog/extra.rs` `PER_SOURCE`, `MODEL_LIMIT` and `Duration::from_secs(3)` | Metadata review only |
| 24 nested folders | safety measure | `crates/broker/src/system_care/mod.rs` `MAX_DEPTH: usize = 24` | Limit open directory readers |
| Five seconds for the private workspace or home Trash | safety measure | `crates/broker/src/system_care/mod.rs` `Duration::from_secs(5)` | An operating system call may take longer |
| 100 top-level rows | display | `crates/broker/src/system_care/mod.rs` `MAX_ROWS: usize = 100` | Totals can include more rows than shown |
| 180 characters per name | display | `crates/broker/src/system_care/mod.rs` `.take(180)` | Labels cannot identify an object |
| Four running and 16 waiting reviews, 16 folder grants per broker | concurrency | `crates/broker/src/system_care/mod.rs` `MAX_RUNNING: usize = 4` and `MAX_WAITING: usize = 16` | First come, first served. Stop or close a review first |
| Five recent readings | display | `apps/desktop/src/lib/system-care/storage/model.ts` | Retained for the current scope in memory |
| 12 saved storage readings | user setting | `apps/desktop/src/components/system-care/storage/SavedReadings.vue` `keep.length >= 12` | Remove a reading before saving another |
| 32 jobs and 256 files | display | `apps/desktop/src/lib/system-care/performance/model.ts` | Limit the visible queue review |
| 100,000 content candidates, 32 MiB for names and 30 seconds to discover candidates | safety measure | `crates/broker/src/system_care/duplicates.rs` `left: 100_000` and `remaining_names = 32 << 20` | One allowance for all folders of **Check allowed folders**. Stop early when the candidates fill the path budget |
| 16 GiB per content candidate | safety measure | `crates/broker/src/system_care/duplicates.rs` `FILE_LIMIT: u64 = 16 << 30` | Larger files are skipped in Storage |
| 64 GiB of candidate reads | safety measure | `crates/broker/src/system_care/duplicates.rs` `READ_LIMIT: u64 = 64 << 30` | Two-stage partial hashing avoids full reads of non-matching large files |
| 120 seconds for one part of a content review | safety measure | `crates/broker/src/system_care/duplicates.rs` `Duration::from_secs(120)` | Continue with the next part. Photos keep half of the time. A blocking filesystem call can take longer |
| 80 exact groups per part | display | `crates/broker/src/system_care/duplicates.rs` `GROUPS: usize = 80` | The next part continues with smaller files. Groups of one size beyond 80 are counted |
| 12 names per group | display | `crates/broker/src/system_care/duplicates.rs` `LABELS: usize = 12` | Use a smaller folder to narrow results |
| 64 MiB per photo, 4 GiB per video | safety measure | `crates/broker/src/system_care/duplicates.rs` `PHOTO_LIMIT` and `VIDEO_LIMIT` | Skip oversized media previews |
| 256 photo attempts, 48 video attempts per part | safety measure | `crates/broker/src/system_care/duplicates.rs` `PHOTOS` and `VIDEOS` | Covers JPEG, PNG, WebP, HEIC and common video containers |
| 128 pixels per preview side | display | `crates/broker/src/system_care/duplicates.rs` `SIDE: u32 = 128` | Uses colour grids and rotation-invariant 8 × 8 dHash; videos compare five moments |
| 2 to 128 selected copies | safety measure | `crates/broker/src/system_care/cleanup/mod.rs` `MAX_COPIES: usize = 128` | Choose files together in the native picker or exact review |
| 16 GiB per selected copy | safety measure | `crates/broker/src/system_care/duplicates.rs` `COPY_MOVE_LIMIT: u64 = 16 << 30` | Larger files are excluded from moves |
| 64 GiB for copy comparisons | safety measure | `crates/broker/src/system_care/cleanup/mod.rs` `MAX_COPY_BYTES: u64 = 64 << 30` | Counts both sides of each preview comparison |
| 2,000,000 entries and 60 seconds for one folder in **Browse folders** | safety measure | `crates/broker/src/system_care/space/fast_walk.rs` `scan_tree` | The amount then shows **At least** |
| 200 listed items and 100 places that always stay | display and safety measure | `crates/broker/src/system_care/space/fast_walk.rs` `ENTRIES` and `LEFT` | Smaller items are counted |
| 100,000 cache entries in about 15 seconds | safety measure | `crates/broker/src/system_care/cleanup/catalog.rs` `count >= 100_000` | The scanner takes turns across recognised sources within one budget |
| 100,000 entries per Chromium split-cache layout check | safety measure | `crates/broker/src/system_care/cleanup/catalog.rs` `unmixed` | A partial directory check cannot rule out a second cache format, so the cache stays in place |
| 8 MiB per Go or golangci-lint data file | safety measure | `crates/broker/src/system_care/cleanup/catalog/rules.rs` `build_entry` | Larger files stay in place so verifying a single digest does not hold up Stop |
| 12 profiles per browser | safety measure | `crates/broker/src/system_care/cleanup/catalog/profiles.rs` `PROFILES: usize = 12` | Clear other profiles in the browser |
| 300,000 entries per whole build or cache folder | safety measure | `crates/broker/src/system_care/cleanup/catalog/rules.rs` `FOLDER_ENTRIES: usize = 300_000` | The folder stays and is named as too large |
| 5,000 folders and 15 seconds to find projects | safety measure | `crates/broker/src/system_care/cleanup/catalog/rules.rs` `PROJECT_VISITS: usize = 5_000` and `PROJECT_TIME: Duration = Duration::from_secs(15)` | Starting folders take turns. The source is then marked as partly checked |
| 64 phone backups or support folders and 2,000,000 entries | display and safety measure | `crates/broker/src/system_care/phones.rs` `MAX_ROWS: usize = 64` and `MAX_ENTRIES: usize = 2_000_000` | The size then shows **At least** |
| 7 days for browser caches, 7, 14 or 30 days for other sources | safety measure | `crates/broker/src/system_care/cleanup/catalog.rs` `kind.days()` and `crates/broker/src/system_care/cleanup/catalog/rules.rs` `min_days` | Minimum age by modification time. A packed block-file cache folder has no age limit |
| 32,768 cache items per plan | safety measure | `crates/broker/src/system_care/cleanup/mod.rs` `MAX_ITEMS: usize = 32_768` | Review another batch separately |
| Eight active nonempty plans | concurrency | `crates/broker/src/system_care/cleanup/mod.rs` `plans.len() >= 8` | Close or finish an earlier review |
| Five minutes per personal copy plan | safety measure | `crates/broker/src/system_care/cleanup/mod.rs` `COPY_LIFETIME: Duration = Duration::from_secs(300)` | A new copy comparison is required after expiry. Cache entries are checked individually again at use |
| 64 Recovery batches | safety measure | `crates/broker/src/system_care/cleanup/mod.rs` `MAX_BATCHES: usize = 64` | Restore earlier batches before adding more |
| 65,536 held items in total | safety measure | `crates/broker/src/system_care/cleanup/mod.rs` `MAX_HELD: usize = 65_536` | Restore earlier items before moving more |
| 8 MiB per local receipt | safety measure | `crates/broker/src/system_care/cleanup/mod.rs` `MAX_RECEIPT: usize = 8 << 20` | A missing or invalid receipt prevents normal recovery |
| 512 entries per app source for action checks | safety measure | `crates/broker/src/system_care/apps.rs` `PER_SOURCE: usize = 512` | Separate from display discovery |
| 6,000 entries per app action review | safety measure | `crates/broker/src/system_care/apps.rs` `TOTAL: usize = 6_000` | Includes skipped names and data candidates |
| 1.5 seconds per app action review | safety measure | `crates/broker/src/system_care/apps.rs` `Duration::from_millis(1500)` | Checked between entries |
| 48,000 entries, 8,192 per source and eight seconds for app discovery | safety measure | `crates/broker/src/system_care/apps.rs` `scan.left = 48000` and `Duration::from_secs(8)` | Display only. A source may have a lower limit |
| Six folder levels for recursive app discovery | safety measure | `crates/broker/src/system_care/apps/discovery.rs` `depth >= 6` | No recursion through links |
| Eight app measurements per request | safety measure | `crates/broker/src/system_care/apps/facts.rs` `tokens.len() > 8` | Up to 80,000 entries and 650 ms per request. Each app has at most 150 ms |
| Fifteen minutes to request an app observation | safety measure | `crates/broker/src/system_care/apps/facts.rs` `Duration::from_secs(900)` | A new inventory replaces the previous references |
| 512 bytes per presentation label | display | `crates/broker/src/system_care/apps/discovery.rs` `s.len() <= 512` | Broader names never grant removal |
| 160 UTF-8 bytes per action label | display | `crates/broker/src/system_care/apps.rs` `s.len() <= 160` | Reject unsupported labels and overlong names |
| Eight apps per comparison | display | `apps/desktop/src/lib/system-care/apps/insights.ts` `comparisonLimit = 8` | Removal remains limited to one app per review |
| 24 icons per request, 48 pixels per side | display | `crates/broker/src/system_care/icons.rs` `LIMIT` and `SIDE` | Unavailable icons use a fallback |
| 512 KiB per Linux icon | safety measure | `crates/broker/src/system_care/icons.rs` `m.len() > 512 * 1024` | Only eligible system PNG files reach a worker |
| 16 open removal reviews | concurrency | `crates/broker/src/system_care/removal.rs` `MAX_REVIEWS: usize = 16` | Close another review before starting a new one |
| Five minutes to request removal | safety measure | `crates/broker/src/system_care/removal.rs` `CONFIRM: Duration = Duration::from_secs(300)` | A confirmation authorises one request for the named app |
| One hour per removal review | safety measure | `crates/broker/src/system_care/removal.rs` `REVIEW: Duration = Duration::from_secs(3_600)` | Verify the result and request any leftover review while the removal review is still open |
| 64 entries in the Mac executable directory | safety measure | `crates/broker/src/system_care/bundle.rs` `index >= 64` | Larger or ambiguous bundles require manual review |
| 2,048 Windows Installer enumeration calls | safety measure | `crates/broker/src/system_care/packages.rs` `for index in 0..2048` | Incomplete enumeration prevents a direct request |
| 512 KiB per Flatpak query | safety measure | `crates/broker/src/system_care/packages.rs` `LIMIT: u64 = 512 * 1024` | Read-only checks have a two-second wait budget. A removal may still run after the five-second wait |
| Eight named app layouts and an isolated Flatpak profile check | safety measure | `crates/broker/src/system_care/cleanup/leftovers.rs` `PRODUCTS` and `isolated_profile` | An exact Flatpak ID must match one indexed cache. Only eligible records enter a separate five-minute plan. No permanent deletion |
| 160 bytes per processor description | display | `crates/broker/src/system_care/device.rs` `raw.len() > 160` | Omit unrecognised or unsafe descriptions |
| 200 recent entries after undo | safety measure | `crates/broker/src/history.rs` `MOST: usize = 200` | Preserve newer entries and refuse a merge over the limit |
| Two app readings in memory | display | `apps/desktop/src/components/system-care/apps/AppInventoryReview.vue` `before.value = now.value` | Cleared on refresh or leaving the panel |
| 16,384 processes per observation, ten groups shown | safety measure | `crates/broker/src/system_care/activity.rs` `MAX_PROCESSES` and `apps/desktop/src/components/system-care/performance/RunningApps.vue` `list.slice(0, 10)` | A display limit is independent of sample coverage |
| 30 queue readings at two-second intervals | display | `apps/desktop/src/lib/system-care/performance/monitor.ts` `sampleLimit = 30` | Sampling stops when hidden or refreshed |
| Five minutes for space estimates | safety measure | `apps/desktop/src/lib/system-care/maintenance/model.ts` `freshness = 5 * 60_000` | Refresh expired measurements |
| 1, 5 or 15 minutes or weekly | user setting | `apps/desktop/src/lib/system-care/maintenance/monitor.ts` `type Interval` | The panel must stay visible. A deferred check retries after one minute |
| 53 elapsed weeks for a weekly preview | safety measure | `apps/desktop/src/lib/system-care/maintenance/model.ts` `week < 53` | Choose a more recent starting date |
| 20 recent space checks | display | `apps/desktop/src/lib/system-care/maintenance/monitor.ts` `historyLimit = 20` | Repeated deferrals of the same check can share a row |
| 1, 5, 15, 30 or 60 minutes while the app runs | user setting | `crates/broker/src/system_care/monitor.rs` `interval_minutes` | One optional schedule across tabs. Quiet hours run from 22:00 to 07:00 local time |
| 1–16,384 GiB and 10–100% CPU | user setting | `crates/broker/src/system_care/monitor.rs` `fn valid` | Zero disables one signal. At least one threshold must be active to enable checks |
| 20 recent background readings | display | `crates/broker/src/system_care/monitor.rs` `HISTORY: usize = 20` | Cleared on changing settings, stopping or quitting |
| 5 minutes before the first weekly decision | safety measure | `crates/broker/src/system_care/monitor.rs` `SETTLE_MS: u64 = 5 * 60_000` | After the start and after saving the options |
| 15 minutes of an even clock after a jump | safety measure | `crates/broker/src/system_care/monitor.rs` `STEADY_MS: u64 = 15 * 60_000` | For the weekly check, also after sleep of more than a day. The automatic release of held caches waits as long after every start, sleep or clock change of over a minute |
| Every 5 minutes, a look for expired held caches | safety measure | `crates/broker/src/system_care/release.rs` `EVERY: Duration` | Only while automatic release is on, with or without background checks. Opening Recovery releases nothing |
| 26 saved readings of home drive space, one a day | safety measure | `crates/broker/src/system_care/monitor.rs` `POINTS: usize = 26` | Only while the weekly check is on. An estimate needs 4 over 14 days |

## Files and jobs

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| Up to 500 reading places per PDF | safety measure | `crates/broker/src/places.rs` `const MAX_PLACES: usize = 500` | Remove a place before adding another |
| Up to 300 characters per reading note | safety measure | `crates/broker/src/places.rs` `const MAX_NOTE_CHARS: usize = 300` | Shorten the note |
| Kept settings of one unsaved picture or form: 2 MB | safety measure | `crates/broker/src/recovery/work.rs` `const MOST: usize = 2 << 20` | Save a copy sooner |
| Up to 2,000 reading records | safety measure | `crates/broker/src/places.rs` `const MAX_REFS: usize = 2_000` | Drop older positions without notes first |
| Up to 20 pinned pictures | safety measure | `apps/desktop/src-tauri/src/capture/pins.rs` `pub const MAX_PINS: usize = 20` | Close one before pinning another |
| Up to 3 capture cards | display | `apps/desktop/src-tauri/src/capture/card.rs` `pub const MAX_CARDS: usize = 3` | The oldest card closes. Its picture stays in the library |
| Saved reading records up to 4 MiB | safety measure | `crates/broker/src/places.rs` `const MAX_BYTES: usize = 4 << 20` | Remove unneeded notes |
| Quick look shows 25 rows by 12 columns or 8,000 UTF-16 code units | display | `apps/desktop/src/components/QuickLook.vue` | Open the file for more |
| Code image input up to 8 MiB and 4 million pixels, each side 8 to 8,192 pixels | safety measure | `crates/worker/src/codes.rs` `const MAX_BYTES: u64 = 8 << 20` | Use a smaller PNG or JPEG |
| Code image inspection lists up to 32 results | display | `crates/worker/src/codes.rs` `.take(32)` | Check a smaller region |
| Basic Code 39 holds up to 40 characters | safety measure | `crates/convert/src/devtools/codes.rs` `const CODE39_MAX: usize = 40` | Keeps the saved PNG within the reader's pixel limit |
| Code picture ZIP up to 5,000 images and 64 MiB before and after compression | safety measure | `crates/convert/src/devtools/codes.rs` `const LIMIT: u64 = 64 << 20` and `total > 5000` | Use fewer rows or copies |
| Log sections target 256 KiB or 2,000 lines. A complete event must fit in 1 MiB | safety measure | `crates/worker/src/text_files.rs` `const MAX_RECORD: usize = 1 << 20` | Split oversized events. Section boundaries keep recognised stack frames together |
| Text input and decoded UTF-8 up to 2 MiB. Encoded output up to 8 MiB including the mark | safety measure | `crates/worker/src/text_files.rs` `data.len() > 8 << 20` | Use smaller source files or filter logs before export |
| Printable batches up to 500 records, 1–100 copies each, 5,000 labels and 250 pages | safety measure | `crates/convert/src/devtools/labels.rs` `const MAX_LABELS: usize = 5000` | Split large batches. A single-line caption must fit at 6 pt or larger and contain at most 128 characters |
| Sheet sides 50–500 mm, 1–50 rows or columns, margins and gaps 0–250 mm, cells at least 10 mm per side | safety measure | `crates/convert/src/devtools/labels.rs` `module < 0.2` | Enlarge cells to keep each module at least 0.2 mm. The payload must fit its code type and 4,096 bytes |
| Code batch preview checks 500 records and accepts up to 2 million characters | safety measure | `apps/desktop/src/lib/devtools/codes.ts` `parseBatchInput` | Split the list and check the row count |
| Regex pattern up to 512 characters, input up to 1 million characters, 200 matches, 2 seconds | safety measure | `apps/desktop/src/lib/regex.ts` `testRegexBounded` and `lookRegex` | Simplify the pattern or use a shorter excerpt |
| JSON Studio reads 2 MiB of UTF-8 text per input and saves up to 8 MiB | safety measure | `crates/worker/src/tools.rs` `text.len() > 2 << 20` | Choose a smaller source or selection |
| JSON Studio indexes 100,000 values, with at most 256 container levels | safety measure | `apps/desktop/src/lib/studio/document.ts` and `apps/desktop/src/lib/exact_json.ts` | Select a smaller document. XML is limited to 128 levels |
| JSON recipes allow eight steps, 32 output fields, 300,000 field checks and 100,000 values. Each intermediate result must fit 2 MiB | safety measure | `apps/desktop/src/lib/studio/transform.ts` `stepLimit = 8`, `recipe.fields.length > 32`, `budget = 300000`, `100000` and `apps/desktop/src/lib/studio/document.ts` `limit = 2 * 1024 * 1024` | Select fewer records or remove fields before expanding a list |
| Table and CSV accept 250,000 cells. Table shows up to 1,024 columns | safety measure | `apps/desktop/src/lib/studio/transform.ts` | Choose fewer columns or records |
| Editable JSON handoff: 999 records, 52 columns, 10,000 cells including headings | editor capacity | `apps/desktop/src/components/studio/Grid.vue` | Filter rows or hide columns. A larger result opens for review |
| Pasted patch and input: 64 KiB UTF-8 each, up to 256 operations and 64 KiB of cumulative compact UTF-8 copies | safety measure | `apps/desktop/src/lib/studio/patch.ts` | Split the change and review each result |
| Repair reviews 131,072 text units. Schema input accepts 65,536 text units, 64 nested levels, 32 local reference hops and 250,000 checks. Up to 50 issues appear | safety measure | `apps/desktop/src/lib/studio/document.ts` and `schema.ts` | Use a smaller selection. Units are UTF-16 code units |
| Run report preview: 100 groups and 1,000 detailed attempts | display | `apps/desktop/src/components/devtools/api/report.ts` | Save the full table for all attempts |
| Tree pages contain 180 nodes. Graph pages contain 60 plus ancestors, up to 320 in total | display | `apps/desktop/src/components/studio/Explorer.vue` | Narrow the search or open another page |
| One input file: 2 GB | safety measure | `crates/worker/src/pipeline.rs` `const FILE_LIMIT: u64 = 2 << 30` | A PDF or picture is held in memory while it changes. Split the file first |
| Memory of one task on Linux: 6 GB of addresses | safety measure | `crates/worker/src/sandbox.rs` `const ADDRESS_SPACE: u64 = 6 << 30` | A damaged file ends its own task, not the application |
| Memory of one task on Windows: 4 GB | safety measure | `crates/jobs/src/process.rs` `const MEMORY: usize = 4 << 30` | The same |
| Tasks at the same time: 1, 2 or up to 6 | concurrency | `crates/jobs/src/profile.rs` `(c.cores / 2).clamp(2, 6)` | Settings, then Speed. Any number of files can wait |
| A request of an open document: 30 minutes | safety measure | `crates/jobs/src/viewer.rs` `const LONG: u64 = 30 * 60_000` | Ends a stuck reader. Tasks in the queue have no time limit |
| Drawing a page: 2 minutes | safety measure | `crates/jobs/src/viewer.rs` `const HANG: u64 = 120_000` | The same |
| Notebook backup scans 100,000 entries, up to 20,000 notes and 20,000 pictures, 128 MiB per group, 8 MiB per picture | safety measure | `crates/broker/src/notebook/backup.rs` `snapshot`, `crates/broker/src/notebook.rs` `NOTES`, `BOOK_BYTES`, `PICTURE` | Inspect omissions and choose a new destination |
| Comparison note up to 100 exceptions, 1,000 component items, 128 KiB of text | safety measure | `apps/desktop/src/lib/comparisonNote.ts` `comparisonNote`, `maxText` | Filter first or export CSV |
| Structured comparison reports fit the same 64 MiB message budget | safety measure | `crates/core/src/protocol.rs` `pub const JSON_LIMIT: u32 = 64 << 20;` | Report an oversized reply before sending it |
| A message between processes: 64 MiB of text, 1 GiB of pixels | safety measure | `crates/core/src/protocol.rs` `j > JSON_LIMIT \|\| d > LIMIT` | A broken worker can't fill the memory |
| Files in one safe copy: 1,000,000 | safety measure | `crates/export/src/transfer.rs` `const MOST: usize = 1_000_000` | The list is held in memory. Copy part of the folder |
| Folders inside each other in a safe copy: 100 | safety measure | `crates/export/src/transfer.rs` `const DEPTH: usize = 100` | Deeper ones are named and left out. Copy the inner folder on its own |
| Entries named as left out: 1,000 | safety measure | `crates/export/src/transfer.rs` `const NAMED: usize = 1000` | The others are counted |
| Space that stays free for temporary files: 32 MB | safety measure | `crates/jobs/src/queue.rs` `const SPARE: u64 = 32 << 20` | A full system disk troubles every program |
| Numbered copies of one name: 100,000 | safety measure | `crates/export/src/publish.rs` `for k in 1..100_000` | Ends a search for a free name. Choose another folder |
| Length of a file name: 200 bytes and the ending | format limit | `crates/export/src/names.rs` `while s.len() > 200` | File systems allow 255 bytes |
| A recipe file: 1 MB | safety measure | `crates/core/src/recipe.rs` `json.len() > 1 << 20` | Recipes come from other people. A normal one has about 1 KB |
| Settings and folder rules: 4 MB | safety measure | `crates/broker/src/settings.rs` `read_up_to(path, 4 << 20)` | A damaged file can't stop the start |
| Recipe name: 80 bytes | format limit | `crates/broker/src/settings.rs` `n.len() > 80` | It becomes a file name |
| Rows of a list drawn at first: 150 | display | `apps/desktop/src/lib/some.ts` `const PORTION = 150` | More are drawn while scrolling, and every file is worked on |
| History: 200 files | display | `crates/broker/src/history.rs` `MOST` | A private list that can be cleared or turned off |

## PDF

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| New pages in one step: 1,000,000 | safety measure | `crates/pdf/src/pages.rs` `const NEW_PAGES: usize = 1_000_000` | About 1 GB of memory. Repeat the step for more |
| Page width and height: 3 to 14,400 points | format limit | `crates/pdf/src/pages.rs` `(3.0..=14_400.0).contains(&w)` | Readers refuse larger pages |
| Pages of a document: 2,000,000 | safety measure | `crates/pdf/src/doc.rs` `seen.len() > 2_000_000` | A page tree that refers to itself never ends |
| Files attached to one PDF when merging: 10,000 | safety measure | `crates/pdf/src/attachments.rs` `pub const MOST: usize = 10_000` | Above this the pages are joined without the attached files, and the result names them |
| One stream after unpacking: 512 MB | safety measure | `crates/pdf/src/doc.rs` `STREAM_LIMIT: usize = 512 << 20` | A small file can unpack to a huge one |
| Steps to read one page: 5,000,000 | safety measure | `crates/pdf/src/walk.rs` `budget: 5_000_000` | Forms can contain each other |
| Shapes looked at for tables: 1,500 | safety measure | `crates/pdf/src/block.rs` `const MOST_SHAPES: usize = 1500` | Maps have more, and no tables. Their text stays editable |
| Letters in one paragraph: 100,000 | safety measure | `crates/pdf/src/reflow.rs` `text.chars().count() > 100_000` | Setting a paragraph takes longer than it is long |
| One drawn page: 1,536 MB | safety measure | `crates/pdf/src/render.rs` `const PIXELS_MIB: u64 = 1536` | A4 at more than 2,000 DPI. Choose a lower resolution |
| Redaction: 72 to 600 DPI | safety measure | `crates/pdf/src/redact.rs` `(72.0..=600.0).contains(&dpi)` | Normally, only marked pages become pictures at the chosen resolution. Check the other pages before sharing. They usually keep their text |
| Password: 127 bytes | format limit | `crates/pdf/src/protect.rs` `user.len() > 127` | AES-256 in PDF 2.0 |
| Letters in a form field | format limit | `crates/pdf/src/forms.rs` `holds at most {n} characters` | Set by the author of the form |
| Text size: 1 to 1,000 points | safety measure | `crates/pdf/src/draw.rs` `(1.0..=1000.0).contains(&size)` | Larger letters leave the page |
| Matches of a search: 100,000 | safety measure | `crates/worker/src/view.rs` `const MOST_HITS: usize = 100_000` | They travel in one message. Search for a longer text |
| Up to three rendered scan pages and 24 MiB of pixels per viewer | display | `crates/worker/src/view.rs` `Sheets` | Larger pages and pages over 4,096 pixels on either side use direct tiles |
| Up to 96 cached tiles and 64 MiB of pixels | display | `apps/desktop/src/lib/tiles.ts` `budget` | Evict least recently used tiles. Mounted canvases and pending draws can use additional memory |
| Up to eight offscreen pages and 8,192 records | display | `apps/desktop/src/lib/editor.ts` `trimPages` | Retain mounted pages, the current page and active selections and edits separately |
| A drawn part of a page: 4,096 pixels | display | `crates/worker/src/view.rs` `w > 4096 \|\| h > 4096` | The page is put together from parts, at any zoom |
| Steps kept ready for undo: 6 | display | `crates/worker/src/view.rs` `const SNAPSHOTS: usize = 6` | Earlier steps take longer. None is lost |

## Pictures

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| Pixels in memory: 1,536 MB | safety measure | `crates/imaging/src/lib.rs` `DEFAULT_BUDGET_MIB: u64 = 1536` | About 400 megapixels. Small files can claim to be huge |
| WebP: 16,383 pixels on a side | format limit | `crates/imaging/src/codec.rs` `at most 16383 pixels` | Choose another format |
| JPG: 65,500 pixels on a side | format limit | `crates/imaging/src/codec.rs` `at most 65500 pixels` | Choose PNG or TIFF |
| Enlarging: 2,000% | safety measure | `crates/imaging/src/geometry.rs` `above 0 and at most 2000` | Give the size in pixels instead |
| Print density: 1 to 10,000 PPI | format limit | `crates/imaging/src/lib.rs` `(1.0..=10_000.0).contains(ppi)` | Stored as a small whole number |
| Quality: 1 to 100 | format limit | `crates/imaging/src/solve.rs` `quality must be 1 to 100` | The scale of the formats |
| Largest file, lowest quality | user setting | `crates/imaging/src/solve.rs` `b.len() as u64 <= max` | Never exceeded. The result fails instead, with the smallest size reached |

## Conversion

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| An Office file after unpacking: 2 GB | safety measure | `crates/convert/src/office.rs` `total > 2 << 30` | A small archive can unpack to a huge one |
| A data file for forms: 64 MB | safety measure | `crates/convert/src/formdata.rs` `const LIMIT: usize = 64 << 20` | About a million rows. Split the file |
| Digits of a number in Excel: 15 | format limit | `crates/convert/src/values.rs` `whole.len() + part.len() > 15` | Longer ones stay text, so none is rounded |
| Name of a sheet in Excel: 31 letters | format limit | `crates/convert/src/ooxml.rs` `.take(31)` | Excel refuses more |
| Sentences compared with each other: 3,000 | safety measure | `crates/convert/src/digest.rs` `const COMPARED: usize = 3000` | Longer documents are compared by an even spread, and the result says so |

## Browser preview

- `apps/desktop/src-tauri/src/browser/navigation.rs` accepts up to 8,192 bytes per address command. `address.rs` sends up to 2,048 bytes of typed words to a search engine and asks first when they look private. An address or a usual name of a local device is refused when it is typed alone. A bare name such as `myserver` cannot be told from a word and is searched for. `mod.rs` accepts single-line Find text of up to 1,024 UTF-16 units.
- `apps/desktop/src-tauri/src/browser/article.rs` turns at most 8 MiB of page source into Markdown, with at most 200,000 tags nested up to 250 deep. The conversion runs on a thread of its own. A larger page is refused with a reason.
- In `article.rs`, `append_rows` parses nonempty spans as unsigned 16-bit numbers. It clamps `colspan` to 1–1,000. A `rowspan` of zero covers the rest of the row group. Overlaps, invalid spans or more than seven added gaps per source cell in total within a row group stop the conversion. `append_markdown` sends a table as a list if its widest row multiplied by its row count exceeds eight times the original cell count. Added gaps do not increase that allowance.
- `apps/desktop/src-tauri/src/browser/library.rs` bounds bookmarks to 256 KiB. Session history retains up to 100 distinct addresses per profile. Saved history holds up to 20,000 distinct addresses or 8 MiB per profile. `readers.rs` retains up to 20 eligible closed addresses for this session.
- `apps/desktop/src-tauri/src/writing.rs` bounds selections to 16,384 UTF-16 units, model names to 128 ASCII bytes, language names to 64 UTF-16 units, custom instructions to 1,024 UTF-16 units and complete replies to 512 KiB with at most 32,768 UTF-16 units of suggestion text. Local connect and response deadlines are 2 and 60 seconds. There are no automatic retries.
- `apps/desktop/src-tauri/src/features.rs` uses a fixed 512-byte header and a bounded 64 KiB local record. The Browser guide is compared with the embedded text before use. Migration requires an exact match to a known earlier guide, including the one shared by 1.3.0 and 1.3.1. A removed guide stays removed.
- `apps/desktop/src-tauri/src/browser/resources.rs` stores at most 256 bytes of local preferences. There is no limit on open tabs. The memory shown on Linux is the process-tree proportional set size (PSS), measured in MiB.
- `apps/desktop/src-tauri/src/browser/choices.rs` keeps tab preferences in up to 32 KiB.
- `apps/desktop/src-tauri/src/browser/groups.rs` keeps up to 32 groups for each profile, with up to 64 tabs each, in 256 KiB.
- `crates/web-engine/src/mac/export.rs` and `browser/downloads.rs` limit pictures to 40 million pixels and 30,000 pixels on a side. Linux captures only the visible area. A line from Browser that opens a file in QuireHut holds up to 8 KiB.
- `apps/desktop/src-tauri/src/browser/session.rs` saves at most 32 open tabs in 32 KiB when the person opts in. `site_prefs.rs` keeps up to 256 sites for each choice in 32 KiB. `profiles.rs` keeps up to 8 profiles with names of up to 32 characters in 16 KiB.
- `apps/desktop/src-tauri/src/browser_process.rs` passes up to 8 MiB to Markdown Studio in one handoff, which leaves room for a 1 MiB page with its Markdown signs. A longer text is refused with a reason. During close preparation, three seconds without a matching reply or prompt heartbeat offers Wait, Force close Browser and Cancel. After commit, the parent allows three seconds each for acknowledgement and exit. No timeout authorises discard.
- `apps/desktop/src-tauri/src/browser/studio.rs` keeps the last text sent from each tab until another one is sent or the tab closes. After 30 seconds without confirmation it can be sent again. `writing.html` offers the same retry interval for drafts.
- For in-memory Markdown comparisons, `crates/jobs/src/viewer.rs` limits the combined request data to 64 MiB. `crates/worker/src/view.rs` checks each side against the 32 MiB document limit. This does not increase the Browser handoff limit.
- `apps/desktop/src-tauri/src/browser/draft.rs` retains one non-private draft of at most 1 MiB when recovery is enabled. The JSON record read is bounded to six times that size plus 256 bytes for escapes and metadata. `writing.html` schedules saves after 750 ms of inactivity or four seconds of continuous editing, whichever comes first. A conflict pauses saving; recovery is not a guarantee of the last keystroke.
- `apps/desktop/src-tauri/src/browser/public_proxy.rs` gives each profile 256 places for connections that are being opened or are younger than two seconds, a line of 256 more, and 512 for those that stay. A connection waits up to 30 seconds for a place. Greeting the guard has 10 seconds for each of its two steps, and name lookup with connecting has 20. Up to 64 answers of a name are checked and up to 8 are tried. All guards share 32 name lookups at once, with at most 12 for one guard. A silent connection ends after five minutes. WebKit handles TLS.
- `apps/desktop/src-tauri/src/browser/local_proxy.rs` bounds the optional Linux development relay to 16 concurrent connections per session, 64 KiB HTTP parser buffers, 10 seconds to receive request headers and 30 seconds to obtain response headers. Bodies stream. Same-origin WebSockets require an approved initial page, a validated upgrade and a matching opt-in response. A reviewed project requires an explicit port of 1024 or higher, excludes reserved services and uses IPv4 loopback only.
- `apps/desktop/src-tauri/src/browser/download_item.rs` runs up to 10 transfers at once in all tabs and lists the last 100. A filename holds up to 255 bytes. A taken name gets a number, and a very long one loses its end, never the number or the extension. On Linux, `download_file.rs` reads the file back 64 KiB at a time.
- `apps/desktop/src-tauri/src/browser/readers.rs` accepts a session name of up to 40 Unicode characters for a compact tab label. Control and direction override characters are rejected to keep the name separate from the trusted origin. An empty name restores the default.
- `crates/web-engine` waits 4 seconds for a page to answer whether it may close, and then reports it as silent. On macOS, up to 16 questions of one page can wait, up to 8 windows, and up to 32 downloads. The writing review in `selection.js` avoids copying a field larger than 1,048,576 UTF-16 units for revision checks. Use the manual draft for a shorter selection.
