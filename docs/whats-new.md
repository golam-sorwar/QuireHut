# What’s new in QuireHut

<ReleaseSummary />

## New in 1.10.0 {#new-in-1-10-0}

<AvailabilityNotice min="1.10.0" />

- [Image Studio](guides/images-scans.md#image-studio) lets you compare adjustments and arrange photos, text and shapes on layers. Turning a picture keeps privacy covers in place or stops the change.
- [Video Studio](guides/media-capture.md#video-studio) adds split points, zoom and positioning for portrait and square crops. You can edit sound on a single track and return to the same clip.
- [Audio Studio](guides/media-capture.md#audio-studio) lets you listen to a range on repeat, compare voice settings and review quiet parts before removing them.

Choose **Project → Save project** to keep edits separately from one saved source. Keep the original unchanged to reopen the project.

## New in 1.9.0 {#new-in-1-9-0}

<AvailabilityNotice min="1.9.0" />

Computer Care shows which folders it checked and what it skipped. Review suggested caches, see what Recovery holds and compare free space before and after the move. You can undo a move or choose which eligible caches to delete permanently.

## New in 1.8.0 {#new-in-1-8-0}

<AvailabilityNotice min="1.8.0" />

[PDF Studio](guides/pdfs.md) brings Compress, Merge, Split and Convert together above the open page. Markdown Studio keeps spacing in diagrams and aligned text.

## New in 1.7.0 {#new-in-1-7-0}

<AvailabilityNotice min="1.7.0" />

Browser now opens websites as they are. It is a **Preview**, and it starts off. Turn it on in **Settings → Manage Features**. [Read about Browser](help.md#browser-and-writing-assistant)

- **Where it works:** On Linux, and on a Mac with macOS 14 or later. On Windows and older Macs, Browser opens websites in your default browser.
- **Websites:** Press Enter and the page opens. Links, sign-in windows, questions from a page, film and sound work as in other browsers.
- **Profiles:** Keep work and personal sign-ins apart. Private tabs keep nothing after you close them.
- **Downloads:** Files go to your Downloads folder. A file there is never replaced.
- **Your own network stays closed:** No website can reach your computer or the devices at your home or office.
- **Markdown Studio:** Send the text of the page you see to a new document.
- **Not yet:** Video calls, passkeys on a Mac and films with copy protection. Signing in to Google has not been tried. [See what is missing](limitations.md#browser-preview)

Reader Mode is gone. Your bookmarks, saved tabs and drafts stay.

## Changes in 1.6.0 {#new-in-1-6-0}

<AvailabilityNotice min="1.6.0" />

This version is about Computer Care. [Open the guide](guides/computer-care.md)

- **Clean up:** Review everything on one page and confirm once. You see what would move, what stays and why, and what you can undo.
- **The result:** It shows the free space measured before and after, apart from the size of the files.
- **Other tabs:** A check, your choice and a running move in **Care Check**, and for caches, copies and Recovery in **Clean up**, stay when you look at another tab. **Stop** ends a change before the next file.
- **Recovery:** This is the new name of Safety Net. Your held files and settings are the same.
- **Copies:** Compare a large library in parts, the largest files first.
- **Browsers and projects:** Caches of a closed Firefox are offered again. Projects are found in folders with hundreds of others.
- **Phone backups:** See them by device, with older ones marked. Nothing is removed.

## Changes in 1.5.0 {#new-in-1-5-0}

<AvailabilityNotice min="1.5.0" />

- **Document Studio:** Save one letter per person in a folder and go on after a stop. Keep your own templates, place words around a picture and check a saved copy. [Open the guide](guides/documents.md)
- **Spreadsheet Studio:** Check every sheet, find where a cell is used, print charts and put cells back from an earlier file. [Open the guide](guides/spreadsheets.md)
- **Notes & Reminders:** Restore a backup after seeing what would change. Copy files into the notebook and make follow-up tasks from a table. [Open the guide](guides/notes.md)
- **JSON Studio and API Studio:** Check large JSON files, keep chosen replies, listen to GraphQL subscriptions and test signed webhooks.
- **Send and refresh:** Take back what you sent to another studio. See the difference before new rows replace old ones, and go back if you need to.
- **Results you can rely on:** Attached files stay when PDFs are joined. Formulas without saved results are calculated. Picture edits and unfinished forms come back after a crash.
- **Your last day:** Home can offer the tabs you had open. Nothing opens by itself.
- **Browser:** Reader Mode is back on Linux, Mac and Windows. It starts off for new users. Turn it on in **Settings → Manage Features**. [Read about Browser](help.md#browser-and-writing-assistant)

## Changes in 1.4.0 {#new-in-1-4-0}

<AvailabilityNotice min="1.4.0" />

This version also has the work on 1.3.3, which was never published.

- **Screen pictures:** Draw an area on a still picture of your screen on a Mac. Mark it, cover private details by hand, pin it above other windows and find it again in the library. On Windows and Linux, the picker of the system takes the picture. [Open the guide](guides/media-capture.md)
- **Studios:** Add footnotes and captions to a Word copy, check a range of cells before you fill it, and see your week of tasks. JSON Studio checks data against a saved schema.
- **Computer Care:** Browse any folder, find old caches and copies, and turn your own login items off and on. An optional weekly check looks at the space on your drives. [Open the guide](guides/computer-care.md)
- **Interrupted batches:** Resuming a batch keeps your earlier files and results. If a name is taken, **Replace** saves a numbered copy instead. Finished and cancelled items are not repeated.
- **Recovered scans:** A scan that can’t open stays available, so you can try again.
- **Recovery copies:** If QuireHut can’t clear them, it warns you and tries to restore the previous setting. Some copies may already be gone.

## Changes in 1.3.2 {#new-in-1-3-2}

<AvailabilityNotice min="1.3.2" />

**Before upgrading from 1.3.0 or 1.3.1**, copy important addresses from Browser, save drafts and articles as files, then close Browser. Version 1.3.2 disables Browser and Reader Mode on every system. Saved bookmarks, tab addresses and preferences stay on this computer, but you won’t be able to open them in Browser. [Read the upgrade advice](help.md#browser-and-writing-assistant)

- **Unfinished work:** Choosing Quit a second time no longer counts as permission to discard work. If QuireHut cannot clear recovery copies, it tells you and keeps the previous setting.
- **Writing Assistant:** You can still rewrite selected text offline in Markdown Studio.
- **API Studio:** The webhook inbox asks for a new token each time you start it. Use **Copy token** to set up your local test client. [Read the guide](developer-tools.md#api-studio)

## Fixed in 1.3.1 {#new-in-1-3-1}

<AvailabilityNotice min="1.3.1" />

- **Spreadsheet Studio:** Text you are still typing stays in its own row. Sorting and filtering wait until you finish the cell.
- **Spreadsheet Studio:** Making ordinary cells of a table also takes away its slicers and its link to a source. In a sheet with more than 20,000 groups, grouping rows keeps the later ones.
- **Document Studio:** Page numbers set to **Outside, for a book** keep the header and footer on even pages. Later sections keep their own way of counting.
- **Document Studio:** A section break after a cover page can be saved, and editing a header keeps its content controls around words.
- **Closing the app:** An open quick note is saved before an update or a Quit from a menu. If it can’t be saved, QuireHut stays open and says so. It asks about unsaved work again after a note could not be saved.
- **Notes & Reminders:** Use the tools of a picture or a link from the keyboard. An import says when a long footnote was shortened or a moving picture stands still.
- **History:** **Clear history** says that saved spreadsheet views go too. **Clear private notes** leaves them alone.
- **Email Sandbox:** Messages with comments that never close no longer take much longer to open.

## New in 1.3.0 {#new-in-1-3-0}

This version also has the work on 1.2.0, which was never published.

### Spreadsheet Studio

Data Studio is now **Spreadsheet Studio**. Edit cells on several sheets, write formulas, and add dropdowns, tick boxes, colour rules and Excel charts. Filter with slicers, save a view with a name, and see the pages before you print. Comparing two tables works as before. [Open the guide](guides/spreadsheets.md)

![A garden budget with totals and a chart in Spreadsheet Studio](screenshots/spreadsheet-studio.webp)

### Document Studio

Open a Word file and write in a copy, with page breaks, a ruler, headers, footers and page numbers. Suggest changes, compare two versions, or make letters from a list. The file you opened stays as it is. [Open the guide](guides/documents.md)

![A garden report with a table and a numbered list on a page in Document Studio](screenshots/document-studio.webp)

### Notes & Reminders

Keep notes as Markdown files in a folder you choose. Tick off tasks, plan them on a board or a calendar, and bring in notes from Word, Evernote, Google Keep or Notion. Reminders arrive while QuireHut is running. [Open the guide](guides/notes.md)

![A garden plan with ticked tasks and a table beside the list of notes](screenshots/notes.webp)

### Also new

- **API Studio:** Test a server on your computer, with example requests, a test server and imports from other tools. Requests to other servers stay off until you allow them. [Open the guide](developer-tools.md#api-studio)
- **Browser:** Read public web pages in a separate window without their scripts. [Read about the Browser](help.md#browser-and-writing-assistant)
- **Writing Assistant:** Check selected text offline, or use an Ollama service of your own. It starts off.
- **Send to:** Move work between tools, such as a table from a PDF into a spreadsheet or a selection into a note.

## New in 1.1.0 {#new-in-1-1-0}

- **QuireHut Computer Care:** See what fills your disk, find copies and similar photos, tidy Downloads and undo moves in Recovery. [Open the guide](guides/computer-care.md)

## Earlier versions and updates {#how-to-stay-up-to-date}

The [release page on GitHub](https://github.com/golam-sorwar/QuireHut/releases) has the notes and files of every version. The [changelog](https://github.com/golam-sorwar/QuireHut/blob/main/CHANGELOG.md) lists every change.

QuireHut does not look for updates until you ask. Open **Settings → Updates → Check for updates** when you want to know.
