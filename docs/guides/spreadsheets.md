# Spreadsheet Studio

[Features](../tools.md) / **Spreadsheet Studio** *(formerly Data Studio)* · Windows, macOS & Linux · 100% offline

<AvailabilityNotice min="1.3.0" note="Table comparison, cleaning and joining are included in the current download as Data Studio; full cell, formula and chart editing arrives in 1.3.0." />

Edit multi-sheet Excel workbooks with formulas, dropdowns, tick boxes, colour rules, charts, slicers and saved views — or compare two spreadsheets to catch missing payments and changed amounts offline.

![A garden budget with totals and a chart in Spreadsheet Studio](../screenshots/spreadsheet-studio.webp)

## Edit workbooks, formulas and charts {#edit-workbooks}

- **Tool:** **Home → Spreadsheet Studio** (or open a CSV, TSV, XLSX, XLSM or ODS file directly)
- **Input / output:** CSV, TSV, XLSX, XLSM, ODS → XLSX/XLSM workbook copy, CSV, JSON, Markdown, HTML, SQL or print PDF

1. Choose **New spreadsheet** or **Open spreadsheet** (or search **Data Studio** to open the studio).
2. Type values or formulas such as `=SUM(B2:B10)`, press **F2** to edit a cell, and format numbers, borders, dropdowns, tick boxes, colour rules or Excel tables from the toolbar and menus.
3. Use **Summary** and **Chart** to group totals by month/quarter/year, add editable Excel charts, filter with **Data → Slicer for this column**, or keep named filters under **Data → Save this view…**.
4. Choose **File → Print** to preview page breaks and repeated headings, then **Save a copy** to keep formulas and formatting intact.

## Compare two spreadsheets offline {#compare-spreadsheets-offline}

Match an orders export (`orders.csv`) against a payments export (`payments.csv`) to spot unpaid orders, changed totals or unexpected payments.

![Spreadsheet Studio comparing two tables and highlighting changed and missing rows](../screenshots/data-studio.webp)

1. Open **Spreadsheet Studio** (or **Data Studio** in older installs) and choose **Compare two files**. Load the earlier table (`orders.csv`) and the second table (`payments.csv`) under **1. Open**.
2. Open **2. Match columns**. Pair the order number columns and tick **Identifies a row** on that pair (in v1.1.0 Data Studio, this column is labelled **Key**). Confirm the date format (day/month vs month/day) if comparing dates.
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
