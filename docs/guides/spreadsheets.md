# Data Studio and spreadsheets

[Features](../tools.md) / **Data & spreadsheets** · **Data Studio** included in **v1.1.0** · Windows, macOS & Linux · 100% offline

Compare two spreadsheets to catch missing payments or changed amounts, filter and clean messy exports, join tables and export review workbooks — without uploading financial or customer lists.

![Data Studio comparing two spreadsheets and highlighting changed and missing rows](../screenshots/data-studio.webp)

## Compare two spreadsheets offline (Data Studio in v1.1.0) {#compare-spreadsheets-offline}

For example, compare an orders export (`orders.csv`) against a payments export (`payments.csv`) to spot unpaid orders, changed totals or unexpected payments.

- **Tool:** **Home → Data Studio** *(renamed **Spreadsheet Studio** in upcoming version 1.3.0)*
- **Input / output:** CSV, TSV, Excel (`.xlsx`), JSON, XML, HTML, Markdown or pasted cells → CSV exceptions or an Excel review workbook

1. Open **Data Studio**. Load the earlier table (such as `orders.csv`) as the first file and the newer table (such as `payments.csv`) as the second file.
2. Open **Match columns**. Pair the order number columns and tick **Identifies a row** on that pair. Check the remaining column pairs and confirm the date format (day/month vs month/day) if comparing dates.
3. Choose **Compare tables**. Inspect matched, changed, missing and unmatched rows. Check any repeated order numbers against the originals before treating an order as unpaid.
4. Choose **Save results → Save Excel workbook** (or **Save CSV exceptions**) to keep a report with your review decisions.

### Important checks for spreadsheet comparisons

- Repeated keys can make a match uncertain — review flagged duplicates manually.
- Ambiguous numbers such as `13,734` without a clear decimal mark are listed for you to verify rather than guessed.
- Verify currency totals manually when amounts mix currencies or lack currency codes.
- In **Transform / Clean**, always choose **Apply preview** before comparing, and use **Save steps** if you want to repeat the same cleanup rules later.

[Full Data Studio manual](../help.md#data-studio)

## Upcoming in version 1.3.0: Spreadsheet Studio {#upcoming-spreadsheet-studio}

::: info Preview — not in the v1.1.0 installers yet
In **version 1.3.0** (in development), Data Studio is renamed **Spreadsheet Studio** and adds direct cell editing across multiple Excel sheets, formulas, dropdowns, tick boxes, colour rules, editable Excel charts, slicers, saved filter views and print layout with page breaks. [See What’s new](../whats-new.md#spreadsheet-studio-expanding-data-studio)
:::

![A garden budget with totals and a chart in Spreadsheet Studio](../screenshots/spreadsheet-studio.webp)

---

**Related guides:** [Extract PDF tables to Excel](pdfs.md#convert-a-pdf-table-to-excel) · [Spreadsheet limits](../limits.md#office-files-spreadsheets-and-markdown) · [Spreadsheet limitations](../limitations.md#spreadsheets)
