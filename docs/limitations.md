# What QuireHut can't do yet {#what-quirehut-cant-do-yet}

QuireHut promises to be honest about limits: it tells you what it can’t do and what a result could not keep. This page lists what it can’t do yet. Check it before an important task. Keep your original and look over the saved copy. These notes can be ahead of your version, so compare them with the [release notes](https://github.com/golam-sorwar/QuireHut/releases).

Notebook backups keep saved notes with their pictures, attachments and reminders, and the API Studio projects you add. The ZIP is not encrypted. It leaves out linked files, drafts, deleted notes and older versions.

Some computers hide alert buttons or stop reporting clicks when an alert disappears. If an alert does not open the reminder, check **Due** on Home.

Letter previews show just the words. Check a saved letter before sharing. Tables, notes and cropped pictures are left out. So are pictures at a place that Document Studio can’t set itself. Labels use plain text. When you go on with earlier letters, only their words are compared, not their looks or pictures.

**Check spelling** looks for common English typing mistakes. It can miss other errors. Comments from Word stay read-only. If they contain replies, use Word to add more comments.

**Going back to an older version.** Close QuireHut and copy its settings folder and your notebook first. In our test on Linux, only opening and closing version 1.3.2 changed none of the saved work we compared. If you work in an older version, it can forget newer settings, recent files and unsaved work in API Studio. **Clear history** in an older version can miss what a newer one kept.

## Not available

| You may be looking for | What you can do today |
| --- | --- |
| Written answers or summaries of a document | **Find related passages** and **Key sentences** quote the document itself, with page numbers |
| Scanning directly on Windows | Scan with your scanner's own program, or take a photo, then open the file |
| Camera RAW photos | On macOS and Windows QuireHut tries the system decoder first (not yet tried on real computers); everywhere else it opens the embedded JPEG preview inside the file, which may be smaller than the sensor image |
| Converting a web page from its address | Open the page in Browser and choose **More → Send to Markdown Studio**, or save it in your usual browser and open the file in QuireHut |
| 7z archives | Unpack them with another program. ZIP and TAR work |
| Sending files between a phone and this computer | Use a cable, a memory stick or your usual service |
| Languages other than English in the menus | None yet. Your documents can be in other languages |

## PDFs

- **Editing text.** Tables are edited one cell at a time. With **Flexible** layout, a longer paragraph above a table can move only some of its columns, and QuireHut does not warn you. Look at the page before you choose **Apply**, or keep **Preserve**. Text that runs from top to bottom can't be edited. If a font is missing, QuireHut suggests a similar one and lets you decide.
- **Target file size.** QuireHut shrinks PDFs and pictures toward the size you enter, not as a guarantee for every file. If a PDF can't reach a tiny limit while keeping selectable text, it shows the smallest tested result and optional page-image rebuild.
- **Scanned text.** Rebuilt text uses a similar font, not the exact letters of the scan. Text over a photograph can't be rebuilt.
- **Tilted scans.** Scans that lay up to about 3° askew are read line by line. From about 2°, recognition misses more words, so tables can come out incomplete. On pages that show two sheets side by side, columns can be read in the wrong order.
- **Tables from a scan.** Words are grouped into cells by the gaps between them. A wide gap inside a name can split it. Check the cells beside the page before sending them. Use text instead if the columns do not line up.
- **Redaction.** Only marked pages become pictures. Other pages usually keep their text. Check them for private information before sharing. The copy can be larger and loses bookmarks and attached files.
- **Forms.** Some older forms made with special software (XFA forms) can't be filled.
- **PDF to Word, Excel or PowerPoint.** The layout is close, not identical. Check totals and doubtful cells, which are listed for you.
- **Signatures.** QuireHut checks a signature without going online. It may answer “unknown” if it needs information from the internet.
- **Copying and printing rules.** Not every PDF program respects a rule against editing or printing. Use an opening password for private files.

- **Reading places.** Continue reading works with saved PDFs. A different copy, a change to the contents or a move outside QuireHut can leave the earlier places unavailable. A temporary result has no permanent reading position.
- **Compression preview.** The suggested page is based on estimated savings. A page with smaller savings may have the detail that matters to you.

## Pictures and scans

- **iPhone photos (HEIC)** can be opened but not saved in that format. This depends on your system.
- **Removing a background** is a guess around hair, glass and smoke. Use the brush to correct it.
- **Enlarging** invents fine detail. Don't rely on it for faces, small print or evidence.
- **Reading text in pictures** works for printed text, not handwriting. Small, blurred or shaded text loses letters.
- **Photoshop files** open as one finished picture, without layers.
- **Icons** open at one size. An icon containing a PNG without transparency opens only when one picture matches the selected size.
- **Unsaved edits.** Edits of a protected file, or of a picture that isn’t saved anywhere yet, can’t come back after a crash. The page tells you when that is so.
- **Hidden details.** Picture exports keep out personal details such as where a photo was taken, unless you choose to keep everything, and a video or sound conversion can remove its original details. The cleaning tool under Computer Care strips a photo or PDF fully. Other outputs, such as an edited PDF or a converted document, keep the names, dates and tool details already in the file.

## Spreadsheets {#spreadsheets}

Check dates near the end of a month in the program that will open the copy. **DATEDIF** with **MD** can return a negative number after a short month. **YEARFRAC** can give different answers for the last day of February.

When you compare or clean tables:

- Check the date order before comparing, so `01/02` means the same in both files.
- An unclear amount such as `13,734` is listed for you to decide. It is not guessed or added to totals.
- Check currency totals yourself when amounts use several currencies.
- Finding where a value is used looks at every sheet. A formula that can't be read is counted as skipped.

### Editing spreadsheets, documents and notes {#spreadsheets-document-previews-and-notes}

- **Spreadsheet Studio** keeps protected cells and unsupported objects unchanged. Save a copy and reopen it to check changes to the layout. On very large Excel sheets, some layout and formula changes are unavailable. Deleting a row or column used by a formula changes that reference to `#REF!`, as in Excel. Turned text is cut off on screen when its row is low, as all rows have one height here. A sheet with the newer kind of comments, which are conversations, keeps them unchanged. In a workbook with a sheet over 32 MB unpacked, links, comments, charts and most other layout changes don't work. Values, merged cells, lists and simple colour rules do. Rows can be added and removed there when no other part of the workbook uses the cells of that sheet, such as a formula on another sheet, a name, a link, a filter or a picture. Printing leaves out pictures and prints up to 50,000 cells at a time. A table keeps its heading row and at least one row and column. It has no row of totals here, and a cell typed below it does not join it by itself. A table made in Excel with colours of its own keeps them in the file and is shown without them. A sheet protected with a password can be read here, but its protection can't be turned off. A long fill works with simple formulas in one column of a text table. Check flagged results, especially when another sheet depends on them. Macros stay off. An export of all rows includes hidden data. Table exports keep the values and leave out formatting and formulas.
- **Formulas without results.** Array formulas, data tables and unknown functions stay empty. In Excel files above 32 MB, calculated results are saved only on sheets that you changed. In a large workbook with more than 10,000 formulas, a change to a value leaves the calculated results out of the copy, except in the rows you edited.
- **Results that depend on the country or the program.** Formulas that read dates such as 03/04/2024 written as text, put words with accents or signs in order, or take the remainder of some decimals keep the result of the file. The app counts them, so you can check them in Excel. The same goes for shared formulas with more than 1,024 characters.
- **ODS sheets saved as Excel files.** Numbers and dates keep their kind and format. A few formats, such as fractions and quarters, become the usual one, and the app says so.
- **Saved views of a spreadsheet.** Excel files keep a view only when Excel would show the same rows. Other views stay on this computer. Views from Excel that sort or filter by colour, or show the ten largest values, are counted but can’t be opened here. A sheet with views in the workbook can’t be duplicated or deleted until you delete them.
- **Slicers.** The buttons that filter a spreadsheet belong to the window. They are not saved into the file. Slicers made in Excel stay in the file, but can’t be used here. They go when their table becomes ordinary cells.
- **Large number.** Excel has no such chart. In an Excel file the number becomes ordinary cells with formulas. Everywhere else it stays on the screen or becomes a picture.
- **Form of numbers in a spreadsheet.** A decimal comma counts for typing, pasting and reading in the table. Formulas, rules, the summary, printing and exports keep the form of the file. Dates that the file shows in a form of its own stay that way. The choice stays on this computer and needs history.
- **Calculate now.** Only Excel files can wait with their formulas. Adding or moving rows, columns and sheets, and a few other changes to the workbook, calculate it at once.
- **Rules, names and pages of a workbook.** Some rules and lists of newer Excel versions, such as a list from another sheet, are not shown or applied here. They stay in the file until you remove the rules or the check of those cells. **Check typed values** says when a sheet has such checks. Rows and columns can't be added or removed in such a sheet. A print area with several parts, whole columns or a formula stays in the file but is not shown, and so do unusual repeated rows. Paste special shows a date as year, month and day. A chart from another program is tied to one cell when you move it, so it no longer grows with the rows.
- **Document Studio** edits text and formatting in supported paragraphs and tables. Complex objects, protected parts and some existing comments stay read-only. The writing view shows page breaks, margins and headers. Check columns, tall objects and final page breaks in **PDF preview**. A header with a table can only be kept or removed. A picture that is already in a header can be removed but not resized, and page numbers have no chapter number. A contents list made by Word is kept but not updated here. Text pasted from another program can lose styling. Styles that a file keeps under a name of its own, as Word does in some languages, can’t be changed. In a file with many large photos some are not shown, but the copy keeps them. **Check the saved copy** doesn’t compare fonts, colours, the design of tables or page ends. Page breaks can differ. A letter leaves out paragraphs containing hidden text. A Word copy can still contain that text. When you compare with an earlier copy, a paragraph that was split shows as one missing and one new paragraph.
- **Linked Word tables.** Reopen the unchanged copy in the same place on this computer to refresh a table. Moving or changing the copy elsewhere, clearing history or turning off recent files can leave just the saved values.
- **Notes & Reminders** imports text and supported pictures. Check the preview for missing items. Charts, comments, speaker notes, headers and hidden parts of a file are left out. Older files such as .doc and .xls, files with a password and scans without text can't be imported as they are. A moving GIF from a Word file, presentation or web page becomes a still picture. Pictures that a web page loads from the internet are never fetched. Rich formatting and some links may change. Undo applies only to the last unchanged import in the open notebook. Notes can open a note from a reminder. It can reopen linked pages and cells while the file is available. If a link no longer works, open the file and link it again. Alerts need QuireHut to be running. Missed reminders appear when you reopen it. A sudden stop can lose the last few letters if they are still being saved. Wait for **Saved** before quitting.
- **Writing in a note.** Formulas, web page code and very large tables appear as they are written. Headings can't be folded. Pictures from the web are never loaded, and pictures outside the notebook's own picture folder aren't shown. Print and other formats leave them out too.
- **Links and files in notes.** When you rename a note, links stay as they are if two notes have the same name. An attached file is linked unless you choose to copy it into the notebook. Of a moving picture only the first one is kept. The search finds words in a picture after its note was open for a few seconds, and not when they are hard to read. If another program replaces a picture, its old words are found until the next start. You can't record sound in a note itself. Pictures larger than 8 MB come in as a copy of up to 4,096 pixels a side. Some Linux desktops don’t allow keys that work in every program.
- **Quitting with a quick note open.** On a Mac, **Quit** in the Dock menu ends QuireHut at once, without a question and without saving the small window. Use **⌘Q** or **Quit QuireHut** in a menu instead. Signing out or shutting down the computer can end QuireHut in the same way.
- **The note list.** Notes can't be sorted by the day they were made. Files that can't be read are counted and left alone, and so is a second copy of the same note.
- **Tasks in plain words** work in English. Tasks repeat every day, weekday, week or month. There is no end date for a repeat and no early alert. If you delete a task from its note, its reminder stays until you finish it.
- [API Studio](developer-tools.md#api-studio) needs your permission to contact another server. The test server and webhook inbox only accept requests on this computer. A GraphQL subscription only listens. The inbox knows one kind of signature, HMAC with SHA-256. Imported scripts never run. Check skipped steps and fill in secret fields again. It knows a sign-in token by its form, so an unusual one can still be saved as plain text, and a made-up token in an example can be refused. Keep tokens in a secret.

## Office files and Markdown

- **Office to PDF.** Lines and pages can break in other places. Shadows, some drawings and the newest chart types may be missing. The result names what it lost.
- **Web pages to PDF.** Background pictures and unusual layouts are left out.
- **Opening Markdown.** Use **Open files…**, or **Open with** in your file manager. On Linux, the portable AppImage alone may not appear in the menu. Use the setup wizard or the Debian package to add it.
- **Markdown.** Some kinds of diagrams aren't supported and appear as text. [See which ones work](diagrams.md).
- **Translation** is for understanding a text. Don't use it for contracts or medical advice without someone who reads both languages.

## Video, sound and recording

- **Videos from newer phones** may use a format called HEVC. On every system you can take out the sound or copy the video with **Original**. Converting or trimming HEVC uses the system decoder on macOS and Windows where available (not yet tried on real computers). On Linux, HEVC can't be converted yet.
- **Editing.** You can cut, join and add sound. There is no timeline with several layers.
- **Removing the background of a video** needs an evenly lit green or blue wall.
- **The screen overlay** is on only on Mac. On Windows and Linux it is off and hasn't been tested. It takes areas and whole screens. Windows are taken with the system picker.
- **Covering private data** is done by hand. QuireHut does not look for private details in a picture.
- **Recording computer sound**, or only part of the screen, is not available on Mac or Linux. It hasn't been tested on a real Windows computer.
- **On Linux**, a recording must be repaired in QuireHut before you play or edit it.

Make a short test recording before an important one.

## Copying files and running many jobs

- **Copy files safely** copies your files and their dates. Mac tags, empty folders and shortcuts are not copied.
- After a restart, an unfinished file starts again from its beginning.
- Folder rules only run while QuireHut is open.

Quick look shows the first page, part of a table or the beginning of a text file. It cannot play sound or video. A protected or damaged file may have no preview.

## JSON Studio

Resolve repeated names before applying a patch. JSON Patch cannot remove the whole document. Merge Patch uses null to remove a field. A spreadsheet represents null and empty strings as text, so it cannot restore those distinctions on its own.

Check suggested repairs before applying them. Changing formats can change the order of fields, number precision and how dates or empty cells are read. Only simple XML is supported. A sample cannot tell you every field a record might have. Check the result before using it.

## Developer Tools

[Code checking](developer-tools.md#check-a-picture) reads clear PNG or JPEG pictures. It can miss rotated, blurred or crowded codes. Code 39 uses the basic alphabet without an extra check digit. Try the printed result before using it. [Batch](developer-tools.md#plan-a-batch) saves a printable PDF. The layout shows positions. Check a printed page at actual size before using label stock.

[Log Filter](developer-tools.md#logs-env-compare) reads large files in sections. Reopen the log if it changes. Narrow your filter if the saved report would exceed the [size limit](limits.md#developer-tools). Choose the file encoding yourself for older text without a marker. Hidden values can still appear in unusual fields. [Review the result before sharing](privacy.md#what-can-remain-on-disk). An email preview can differ from a real inbox. [Email Sandbox](developer-tools.md#inspect-a-message) never delivers test messages, opens outside links or predicts which messages will reach a recipient.

In the [JWT inspector](developer-tools.md#har-jwt-inspector), a signature check compares a token with a shared key you paste. It covers tokens signed with one shared key only. Tokens signed with a pair of keys are named as not supported here. The key is used once and never saved.

## QuireHut Computer Care

**Care Check** covers recognised locations. **Not fully checked** means some results are missing, not that those places are empty. You can recheck an incomplete group and choose again for that group alone. The review can miss custom downloads, active profiles and files on other drives. If QuireHut can’t recognise a browser cache or finds a mix of old and new formats, use the browser’s settings to clear cached files only. A project folder name cannot prove its contents are safe to remove. Project files, model files and unverified thumbnails stay protected. Trash estimates cover the home bin on Mac and Linux, and supported local drives on Windows.

**Recovery takes space on the same drive.** A move can fail if a file is in use, has changed or is on another drive. If a folder is missing or a name is taken, restoration can leave files in Recovery. Extra copies, app leftovers and project builds can be restored or moved to your system Trash from Recovery; space returns only when you empty Trash, and QuireHut never empties it. Permanent deletion of eligible caches is final. Even then, the increase in free space may differ from the file sizes. Optional automatic release (off at first) applies only to held caches that rebuild themselves and that you moved while it was on. It works only while QuireHut is open and starts at the earliest 15 minutes after you open QuireHut, after sleep or after a clock change. Opening Recovery deletes nothing.

**Space Map** measures selected locations on the drive that holds your home folder. With your permission it can check more of that folder and show apps found on connected drives. The map can miss cloud files, redirected folders, protected data and files beyond a check limit. [Hidden space](help.md#understand-hidden-space) explains part of the measured total. It can include essential data. **Not identified** can include other accounts, snapshots and shared data. A goal can select more or less than you need. Check the groups before moving anything.

**Large files** shows a selection of measured files. To use the folder shortcut, select files directly inside the same folder. A fresh check, a changed file, a different folder or expired access can require another selection. A smaller copy still uses space while you keep the original.

**Ask Care** recognises some phrases. It can take you to a screen, but cannot change your files. Sorting Downloads only moves supported local files at the top of Downloads. It can leave empty folders. A changed file or a name in use can prevent undo. A private document check can miss things or flag an ordinary name. The size of a waiting job is only a starting point. Check your backup app before relying on a backup.

**Project builds** may be in use or have changed since the preview. Most project files stay outside cleanup. Moving them to Recovery keeps them for undo; move them to Trash and empty Trash to reclaim space. Rebuilding or changing the project may prevent a restore. The check finds build folders only in common project places, and only for projects you have not touched for 30 days. While Node, Python or Java is open, QuireHut can’t see whether it is building something, so it asks you.

**File and drive checks** can miss apps. On Windows a drive check looks for apps running from that drive. An empty list cannot tell you it is safe to unplug it. Some drives and backup tools do not report their status. A backup date cannot confirm that a file can be restored.

**Phone backups** and Xcode support files are only listed by device. QuireHut never removes them, and it cannot prove that a backup can be restored.

**Space** can miss files in large or changing folders. Linked files can count twice on Windows. **Browse folders** lists the 200 largest items of a folder and stops counting after two million. **Move to Trash** is missing in personal folders that have a translated name on Linux, and on a Mac in folders that iCloud Drive keeps in step; use your file manager there. **Check allowed folders** leaves those Mac folders out too. The map always measures again when you open Space; it does not ask macOS what changed since. Matching contents can have different tags, permissions or uses. Similar photos and videos can differ in small details, crops, edits or motion, and are never preselected. In a large library, similar photos in different parts are not compared with each other. On a Mac, asking the system to thin local snapshots may require opening system settings if permissions block it. A folder comparison checks names and sizes. It cannot verify a backup. Saved totals can come from different folders. Shared space makes savings hard to predict.

**Apps** checks common locations. **At least** means that access, a time limit or a skipped item left part of the list uncertain. Some apps have a different name in the list and on disk. Direct removal covers Mac apps you own, Windows Installer products, some Windows uninstallers and Flatpaks installed for your account. Everything else opens Finder or your system’s app manager. On Linux, QuireHut does not find out which package an app belongs to.

**Other files of an app** are found on a Mac and for personal Flatpaks, by the app’s identifier. Files under another name are missed. An app without an identifier cannot be reset. **Files without an app** can still belong to a tool without a window or to an app on a drive that is not connected, so check them before you move them. Neither is available on Windows.

**Login items** can be turned off only when they belong to your account. The change applies the next time you sign in. **Quit app** is offered on a Mac and Windows for apps with a window of their own, not on Linux. A request to quit can be refused by the app. It is not offered when different programs run under the same name. **Quick repairs** cannot fix every cause. Restarting Finder stops files it is copying.

**Privacy** checks selected browser caches. It cannot verify every browser has quit. A PDF or photo check can miss personal details, especially visible ones. Site reset uses your answers. [Permissions](help.md#choose-what-computer-care-can-check) can check specific folders on a Mac after consent. An accessible folder cannot confirm access to every app, file or backup. A missing folder gives no proof of denial. System updates, work policies or an app update can change access. A saved choice cannot guarantee that access will persist. Clearing the recent list leaves files in place. Undo can fail if the restored list would be too long.

**Speed** changes how much new QuireHut work can start. The main processor reading covers the whole computer. **Running apps** can miss short-lived apps. Memory figures use different measures across systems. Some apps lack a reading. Two readings cannot tell you what caused a slowdown. Battery health and charge cycles depend on the laptop and its drivers. Device details may be incomplete, and the number of processors available to QuireHut can differ from the installed count.

**Fix it** estimates cannot reserve space or guarantee that a job will finish. Panel checks stop when hidden. Optional background checks work only while QuireHut is open. Jobs, sleep, quiet hours or missing measurements can delay warnings. **Quick repairs** run only when you choose them. See [review limits](limits.md#quirehut-computer-care).

**The weekly check** looks at the space on your drives. It is not a full Care Check. It always waits for daytime (07:00–22:00), a charger and finished jobs, so it can come late. It also waits after a long sleep or when the clock of your computer jumps. Low space brings at most one extra message between two weekly checks, even if it ends and starts again. Your system can hide or silence the message. Selecting the message opens the result only if the system reports the click to QuireHut. On Windows that works while the message is on screen. An estimate of when your home drive fills needs four readings over at least two weeks. It can be wrong when your habits change. What grew is shown only for caches and Recovery, and only if you keep Care Check totals.

**Disk health** is shown on a Mac. On Windows and Linux it is **Not available**, because the system tells it only to an administrator. Battery wear and heat depend on your computer.

## Not fully tested

- The installers for Windows and Mac pass automatic checks. Everyday use on those systems still needs testing.
- Your computer may warn about an unknown publisher at the first start. See [what to check](troubleshooting.md#the-installer-shows-a-warning).
- Real printers, scanners and screen readers still need testing.

Developers and IT can read the [technical details of these gaps](limitations-reference.md).

## Browser preview

Browser opens websites on Linux and on a Mac with macOS 14 or later. It is a Preview. It starts off, and a later version can turn it off again if a problem needs it. **On Windows, and on a Mac with macOS 12 or 13, Browser cannot open websites.** It keeps your bookmarks there and opens websites in your default browser.

On Linux, the Orca screen reader may not announce the selected result when you search for a tab or a command.

**Not possible in Browser yet:**

- Video calls, and everything else that needs a camera or a microphone.
- Passkeys on a Mac.
- Films and series with copy protection, as on most streaming services.
- Addresses on your own network, such as a router, and addresses made only of numbers.
- Websites without an encrypted connection.
- Saved passwords, extensions and blocking advertising.
- Going on with a download that stopped.

**Not tried yet:** signing in to a Google account, Macs with Intel processors, macOS 14, screen readers on real websites, and Linux systems other than the one used for the tests. Google and some other services refuse sign-ins in programs they do not know. Use **Open in default browser** for those.

Some sites ask for proof that you are not a robot. Browser cannot get around that. On Linux, PDF links download the file instead of showing it in a tab.

On Linux, websites need WebKitGTK 4.1, bubblewrap and xdg-dbus-proxy from your system. The download does not contain them. [How to install them](help.md#try-browser-on-linux-or-windows). Some systems forbid the protection that websites need. Browser then says so and offers your default browser.

**What Browser keeps is shortened for privacy.** A bookmark or a saved tab never holds the part after a question mark. Many pages, such as a video or a search, therefore come back as the start page of their site. A closed tab with such an address cannot be reopened.

**Open pages use memory.** Tabs do not go to sleep on a timer. To free memory, close a tab or choose **Put to sleep**. Save your work first. You can lose text you typed on the page.

A tab that wakes loads its page again. It usually returns to the same place, but a page that fills itself while you scroll can start at the top. Sleep needs a connection to end.

**Tabs at the side** are not available on Windows. Browser shows a letter for each site instead of its icon.

**A saved page is a print or a picture.** Parts that open only after a click can be missing. A very long page may not fit in one picture.

Some sites never warn about unsaved changes, so Browser cannot ask. Save your work on the site first. If a page does not answer when you close Browser, it asks whether to close anyway.

If Library hides older bookmarks for privacy, the list is read-only. The original bookmarks stay on this device. Browser leaves damaged lists of tabs, profiles and site choices untouched.

**Send to Markdown Studio** takes the text of the page, not its look. Merged cells become blank cells, and tables with a few unusually wide rows may appear as lists. Opening a page in Studio does not save it. With **Keep unfinished work** off, save the received document before closing it.

Right-click rewriting on a website works on Linux only, in plain text boxes. Use the Browser draft for other fields and review the result before pasting. With **Keep unfinished work** on, one Browser draft can be recovered. Text you typed on a website cannot. Save important text yourself.

Browser and Writing Assistant can each be disabled. Closing Browser, quitting, disabling Browser or resetting features can ask you to review its work. **Keep open** cancels the action. **Send to Studio** sends only the Browser draft and keeps Browser open; review and save it before trying again. Only the guide can be removed and reinstalled separately.

If Browser stops answering, [wait or cancel](help.md#recovery-and-sync-safety) to protect your work. Forcing Browser to close can lose any changes since the last recovery copy. If Browser loses contact with QuireHut, copy your text before closing it.

## Local test services

Email Sandbox and the mock server are for local test programs, not website access or sharing with other computers. Their web interfaces reject requests carrying browser information. Use made-up data. Other local programs can still access a running service. Stop it when finished.

The webhook inbox is also local, but needs the token from **Copy token** in your test client's request headers. Copy a new token every time you start the inbox. See the [connection instructions](developer-tools.md#live-connections). The mock server and Email Sandbox do not use this token.
