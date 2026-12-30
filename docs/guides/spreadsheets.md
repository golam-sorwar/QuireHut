# Spreadsheet Studio

[Features](../tools.md) / **Spreadsheet Studio** · Windows, macOS & Linux · 100% offline

Spreadsheet Studio was called Data Studio in earlier versions. Edit multi-sheet Excel workbooks with formulas, dropdowns, tick boxes, colour rules, charts, slicers and saved views — or compare two spreadsheets to catch missing payments and changed amounts offline.

![A garden budget with totals and a chart in Spreadsheet Studio](../screenshots/spreadsheet-studio.webp)

## Edit workbooks, formulas and charts {#edit-workbooks}

- **Tool:** **Home → Spreadsheet Studio** (or open a CSV, TSV, XLSX, XLSM or ODS file directly)
- **Input / output:** CSV, TSV, XLSX, XLSM, ODS → XLSX/XLSM workbook copy, CSV, JSON, Markdown, HTML, SQL or print PDF

1. Choose **New spreadsheet** or **Open spreadsheet**.
2. Type values or formulas such as `=SUM(B2:B10)`, press **F2** to edit a cell, and format numbers, borders, dropdowns, tick boxes, colour rules or Excel tables from the toolbar and menus.
3. Use **Summary** and **Chart** to group totals by month/quarter/year, add editable Excel charts, filter with **Data → Slicer for this column**, or keep named filters under **Data → Save this view…**.
4. Choose **File → Print** to preview page breaks and repeated headings, then **Save a copy** to keep formulas and formatting intact.

Print preview leaves out pictures and charts. Check the data summary before sharing a chart. The chart description and patterns in QuireHut do not carry over to Excel.

To see your figures alongside a document, open both tabs. In a wide window, choose **All tabs → Show beside** and the other file. Select a pane before editing. A narrower window shows one at a time without closing either tab.

**Find an order and save only some rows:** search for the order number. Then filter a column, for example to one campus, and choose **Save a copy → Visible rows**. Check the count, pick Excel or CSV and give the file a new name. This copy keeps the values, not the formulas or colours.

**Use a filtered list:** choose **Send to → Letters from a list** or **API Studio**. Compare the counts for selected, visible and all saved rows. Select **Visible rows** to keep your filter. All saved rows includes hidden records. These choices read the saved file, including hidden columns. If you edited cells, save a copy and open it first.

**Check an import:** when reading a CSV or TSV, choose the number convention, then check individual columns. Keep identifiers as text. Check the before and after values before applying changes. When joining files, review repeated records and differences for the same key. Removing exact repeats leaves conflicting records for you to resolve.

## Compare two spreadsheets offline {#compare-spreadsheets-offline}

Match an orders export (`orders.csv`) against a payments export (`payments.csv`) to spot unpaid orders, changed totals or unexpected payments.

![Spreadsheet Studio comparing two tables and highlighting changed and missing rows](../screenshots/data-studio.webp)

1. Open **Spreadsheet Studio** and choose **Compare two files**. Load the earlier table (`orders.csv`) and the second table (`payments.csv`) under **1. Open**.
2. Open **2. Match columns**. Pair the order number columns and tick **Identifies a row** on that pair. Confirm the date format (day/month vs month/day) if comparing dates.
3. Choose **Compare tables** to open **3. Review**. Inspect matched, changed, missing and unmatched rows. Check any repeated order numbers against the originals before treating an order as unpaid.
4. Choose **Save results** to save an Excel review workbook or CSV exceptions with your review decisions.

### Important checks for spreadsheet comparisons {#upcoming-spreadsheet-studio}

- Repeated keys can make a match uncertain — review flagged duplicates manually.
- Ambiguous numbers such as `13,734` without a clear decimal mark are listed for you to verify rather than guessed.
- Verify currency totals manually when amounts mix currencies or lack currency codes.
- In **Transform**, always choose **Apply preview** before comparing, and use **Save steps** if you want to repeat the same cleanup rules later.

[Complete Spreadsheet Studio manual](../help.md#data-studio)

---

**Related guides:** [Extract PDF tables to Excel](pdfs.md#convert-a-pdf-table-to-excel) · [Document Studio](documents.md) · [Spreadsheet limits](../limits.md#office-files-spreadsheets-and-markdown) · [Spreadsheet limitations](../limitations.md#spreadsheets)
