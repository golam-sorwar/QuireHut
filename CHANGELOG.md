# Changelog

## Unreleased

- Photos now have **Auto**, new light sliders, ready-made **Looks**, one-colour changes and **Parts** for editing part of a picture. Hold **Compare** or press `\` to peek at the original.
- Redaction now usually keeps unmarked pages as text while isolating them from redacted pages, and warns if the same words appear visibly elsewhere or if comments on kept pages were left out.
- Opening several files of one kind offers a short suggestion for what to do next.
- Contact sheets support custom layouts, spacing, rounding and background colour.
- Subtitles can be edited and styled before burning them into a video, and burned captions keep their full-height size, top placement and measured box width.
- Editing one column of a multi-column PDF no longer shifts the neighbouring column when a paragraph grows.
- Camera RAW files fall back to the camera's embedded JPEG preview when the system decoder is not available (not yet tried on real macOS or Windows computers).
- On the video conversion page, choices appear in a clear two-column grid, keep your chosen range when switching presets, move focus to the start slider on **Cut**, and keep the track summary visible.

## 1.10.0 · More room for pages in Browser

- On a Mac and on Linux, put tabs at the side, as a list or a narrow strip. Collect tabs in groups with a name and a colour. Close a group and bring it back from the new tab page.
- Press ⌘⇧K or Ctrl+Shift+K to find open tabs, groups, bookmarks, recorded visits and commands in one field. Search stays on your computer. Profiles share bookmarks. Tabs, groups and recorded visits come from the current profile.
- Press ⌘⇧D or Ctrl+Shift+D for a compact view. The name of the site stays in view. Drag the line between two pages in the split view, or open a link beside the page.
- Save a page as a PDF or take a picture of the visible area. On a Mac you can also take a picture of the whole page. Open a finished download in QuireHut from the list of downloads.
- When you wake a tab, Browser tries to return to the same place. Save your work before putting a tab to sleep. Tabs do not go to sleep on a timer.
- Erasing all site data for all time in a profile also removes its recently closed tabs and kept groups.
- On Linux, downloads used less processor time and Browser started faster with a long history in our tests.
- The audio and video tools stop playing the result while you save it. This prevents a playback error when the temporary copy goes away.

## 1.9.0 · Review a cleanup and see what changed

- Computer Care suggests only recognised caches that apps can rebuild. Check what will move and why, or leave everything in place.
- See which locations were empty, locked, inaccessible or only partly checked. Recheck one group without losing your choices in other groups.
- Open a matching review from Hidden Space. The folder total and the size of the files available to review are shown separately.
- See what Recovery holds alongside the measured change in free space. Undo the move or confirm permanent deletion of eligible items from that move. Computer Care measures again after deletion.
- A restarted tool needs a fresh check. Computer Care leaves unfamiliar or mixed browser caches alone.

## 1.8.0 · PDF Studio

- Open a PDF in **PDF Studio** or start with **Compress**, **Merge**, **Split** or **Convert**. Use the same shortcuts above an open document to work on the draft. Check the result before saving a copy.
- Search for the tool names you already know. **Extract pages** is now **Save selected pages as PDF**. Choose **Split → One PDF** to keep pages together or **Separate files** for several copies. For pictures, use **Convert image**.
- Markdown Studio recognises text drawings, folder trees and aligned columns in the preview. Choose **Expand** above a wide block, or select lines in the source and choose **Insert → Keep text layout** to preserve their spacing in the file.
- Setup has a new look. On Windows, and in the setup window for Linux, the logo comes together at the start, and your files move in on the last page. It rests after two seconds and stays still if your system is set to show less motion. On a Mac, the window for dragging is a still picture, now sharp on Retina displays, and the same scene welcomes you once when you first open QuireHut.
- The setup window for Linux shows how far the copy is.

## 1.7.0 · Websites in Browser, as a Preview

- When you save one letter per person on the same drive, an interruption no longer leaves an unfinished copy in the folder.
- Open websites as they are in Browser, on Linux and on a Mac with macOS 14 or later. It is a Preview and starts off. Turn it on in **Settings → Manage Features**. On Windows and older Macs, Browser opens websites in your default browser.
- Press Enter and the page opens. Before, each address and each link had to be confirmed first. Words that look like a password still ask before they go to a search engine.
- Keep sign-ins in profiles, add more of them and erase one at a time. Private tabs share one session that ends with the last of them.
- Browser remembers zoom for each site. History starts off in each profile. Record visits for this session or keep them on this device.
- No website can reach your computer or your own network. This was checked on the finished programs for Linux and Mac with a page that tries many ways.
- Save several files at once to your Downloads folder. A taken name gets a number.
- On Linux, PDF links download the file and full-screen video hides the toolbar. On a Mac, right-click a link or image to download it when the page offers that choice.
- Answer questions of a page, allow or refuse your location and notifications for each request, use sign-in windows, print, and choose files for a website. Camera and microphone stay blocked.
- See at once why a page did not load, with the name of the site.
- Send the text of the page you see to Markdown Studio. Nothing is loaded again for it.
- Browser asks before it closes a page with unsaved changes or a running download, also when you quit QuireHut.
- More shortcuts in Browser, which also work while a website has the keyboard. On a Mac, bookmarks and history moved from ⌘H to ⌘Y, and ⌘H hides the window again.
- On a Mac, press ⌘[ to go back or ⌘] to go forward. Browser also uses the system setting for swiping between pages.
- Bookmarks, saved tabs and drafts stay. Only tabs you choose go to sleep.
- Not yet possible: video calls, passkeys on a Mac and films with copy protection. Signing in to a Google account was not tried.
- On Linux, websites need WebKitGTK 4.1, bubblewrap and xdg-dbus-proxy from the system. The download does not contain them. Browser says what is missing.

## 1.6.0 · Clean up with a clear way back

- Send cells to a note right after opening a spreadsheet. Before, this could stop with “Processing stopped unexpectedly” while QuireHut was still looking for unsaved work.
- Computer Care: review and confirm a cleanup on one page. It says what would move, what stays and why, what you can undo and what needs the Trash. The result shows the free space measured before and after, apart from the size of the files.
- Computer Care: caches of a closed Firefox, and of a Chrome that crashed, are offered again. This was checked on Linux. Profiles from Snap, Flatpak and other usual places on Linux are found too.
- Computer Care: **Documents** with hundreds of folders no longer keeps projects in other places from being found. Build folders with up to 300,000 files are checked, and a folder that stays is named with the reason.
- Computer Care: a check, your choice and a running move in **Care Check**, and for caches, copies and Recovery in **Clean up**, stay when you look at another tab. When four checks run, the next ones wait their turn and say so. **Stop** now also ends putting back, deleting and moving to Trash before the next file.
- Computer Care: **Auto-release held caches** covers only what you move while it is on. Groups you moved earlier wait for you.
- Compare large libraries for copies in parts, the largest files first, and go on with **Compare the next part**. Before, the search ended at its limit.
- See phone backups and Xcode support files by device, with older ones marked. Nothing is removed.
- See the other files of an app before you remove it. They stay until you choose.
- **Safety Net** is now called **Recovery**. Your held files and settings are the same.

## 1.5.0 · Safer hand-offs between the studios

- Save letters as one file per person in a folder, see the result for each, and go on after a stop. Continue an earlier ZIP without doubles.
- Save your own templates and reusable text. Change a paragraph style once for the whole document.
- Place words around a picture, edit the details of a Word file, move whole sections, and check a saved copy.
- Check a whole workbook, trace a cell across all sheets, print charts, put chosen cells back from an earlier file, and check a saved copy. A saved copy brings the results that your change affects up to date. In Excel files above 32 MB, that covers only the sheets you changed.
- Count with the name of the sheet when a sheet and the workbook use the same name for different cells. Before, a new formula could show the result for the wrong cells until Excel counted again.
- Refresh rows of a sheet from a file or from an API answer you sent. Review the difference first, and go back to earlier values.
- Send work between the studios with one check of its size, and take it back with **Undo sending**.
- Turn a scan into rows and cells, correct them beside the page, and send them as text, a table or a typed sheet.
- Keep checks with their request, keep chosen API replies, save and repeat live conversations, listen to GraphQL subscriptions, test signed webhooks and make linked samples from an API description.
- Keep exact 64-bit integers and unusual names in code made from JSON, in every language offered. Untyped long integers get a type that loses nothing, or a message where the language can't hold them.
- Check JSON files above 2 MB in sections, with progress and **Cancel**. Cancel also ends a running conversion.
- See tasks change within about two seconds after another program edits a note.
- Copy a dropped file into the notebook, make one follow-up task per table row, and save the dated tasks of a note as a calendar file.
- Restore a notebook backup after seeing what is new, the same or different, with one **Undo**. Backups can now include attachments, API projects and reminders. Choose between two versions left by a sync program.
- Keep the recent files list right after renaming many files at once, also when files swap their names.
- Duplicate a sheet together with the names, print area and repeated titles that belong to it. Before, a formula of the copy could lose its name or use the wrong cells.
- Open the tabs of your last day again from Home. Nothing opens by itself.
- Use Browser Reader Mode again on Linux, Mac and Windows. It starts off for new users. Turn it on or off in **Settings → Manage Features**; your choice and saved data stay when you update. After an update straight from 1.3.0 or 1.3.1, where it was on by default, it stays on.
- Move tabs, API requests and missed words in a scan without dragging. Menus have icons and show their shortcuts. Studios use less height in a small window or at 200 %.
- The README, website, privacy page, help and Settings now describe QuireHut the same way: one free app for everyday files, with three promises. Each tool has one connection label: **On this computer**, **Connects when you ask** or **Optional connection**. The privacy page lists in one table what connects, when, where to and how to turn it off.
- Get unsaved picture edits and the fields of an unfinished form back after a crash. Home lists them under **Changes that weren’t saved**. If the original has changed, nothing is applied.
- Keep attached files when PDFs are merged, inserted or rebuilt as pictures, including the data file of an electronic invoice. When an attached file can’t stay, the result names it.
- Save a few pages of a very long PDF as a file that stricter PDF programs open too. Before, some of them refused it as damaged.
- PDF to Word, Excel and text: years in a table heading are no longer added to the column, chapter headings at the top of pages stay in the text, and text above and below a table stays out of it. Scans that lay slightly tilted are read line by line.
- Type below and beside the data of a spreadsheet. Before, Enter on the last row went back to the same cell and the next word replaced the one before.
- Calculate formulas that a workbook has no results for, and say which ones stay empty and why.
- Formulas compare and round numbers more like Excel. Results that a file already has stay as they are, unless your change affects them. Hiding, showing or folding rows updates subtotals that leave hidden rows out.
- Keep numbers, dates, currency and TRUE or FALSE as such when an edited ODS file is saved. Before, they became text.
- Letters from a list: a file that is already in the folder or ZIP counts only when it has the words of that person’s letter. Otherwise it stays as it is, and the row says **Not saved**.
- **Change styles** no longer writes a second style into Word files that keep their styles under other names. Those styles are greyed out.
- A Word file with very many or very large photos shows as many as fit, and a line says why another one isn’t shown. The saved copy keeps them all.
- **Check the saved copy** also compares order, notes, links, comments, headers and picture settings, and says what it doesn’t check.
- Clearing personal details removes every author of a Word file, and sizes such as 10.5 points stay exact in styles and templates.
- Keep the dates of files in new ZIP files, and give them back when any ZIP or TAR file is unpacked. Before, every file in a new ZIP was dated 1 January 1980.
- One download for each system: one Windows installer with everything included, one file for Linux, and one for each kind of Mac. The other files of a release are for updates and older installations.
- Say that a picture is not a video when one is opened in a video tool, instead of calling it damaged.
- Command line: refuse `-` as the place for results. Before, a folder with that name was made.
- Refreshing linked rows and going back keep days as days and numbers as numbers. Going back stops when rows were moved, instead of writing into other rows.
- Putting cells back from an earlier file marks the cells that can’t come back and brings back the rest.
- API Studio no longer saves a sign-in token as plain text in a project, draft or kept conversation. An older project that holds one still opens; move the token into a secret before you save it.
- SQL for MySQL writes numbers as text when they are too long for a number column.
- Copied files with long names open and are backed up. One unusual file in the notebook no longer stops a restore.
- Clearing the recent list in Computer Care also clears the tabs of your last day, and **Undo clear** brings back both. A file removed from History disappears from Home at once.

## 1.4.0 · Screen pictures, studios and Computer Care

Everything since 1.3.2. Version 1.3.3 was never published, so its changes are here too.

- Take a picture of an area or a whole screen from a still picture of it on Mac. Adjust the edges, type an exact size, take the same area again or copy a colour. If the overlay can't open, the system picker opens and QuireHut says why. On Windows and Linux the system picker stays the usual way.
- Say so when a Mac has not allowed QuireHut to see the screen. Before, drawing an area ended without a picture and without a word.
- Copy, save, mark, pin, read or discard a new picture from a small card. Choose its corner and how long it stays in **Settings → Capture**.
- Mark a capture with arrows, shapes, text, numbers and covers and change the marks later. Every copy you save or share leaves out what is covered, and open pins and cards change at once.
- Put a frame and background around a picture and keep up to 20 pictures pinned above other windows.
- Give captures a title, tags and a star. Search them by title, tag, kind and date, and by the words in pictures when you turn that on.
- Bring back a discarded capture for ten seconds. Let QuireHut clean up captures after 7, 30 or 90 days, after showing what will go.
- Choose shortcuts for capturing from any program in **Settings → Shortcuts**. They are off until you choose them.
- Keep recording when the Capture tab is closed, stop with the same shortcut that starts, see the sound level and keep area recordings smooth in the background. Scrolling capture says when a part doesn't fit.
- When a typed request that names several steps cannot be fully understood, the search box says so beside the closest tools instead of staying quiet.
- Go to a spreadsheet range and review the visible cells before filling or clearing them. Find the keyboard shortcuts in View.
- Expand nested JSON lists in a reusable recipe. Check the row count after each step.
- Preview task priority and repeat dates before saving. Repeat on chosen weekdays or from the day you finish.
- Add a footnote or endnote in a Word copy. Crop and reduce a picture in a note or Word copy without changing the original.
- Keep recognised password fields out of Live replays and API answer copies, including tables with a separator line.
- Keep a spreadsheet edit on its original row when returning to a summary. Reading a sheet again no longer discards new edits made while waiting.
- Stop a comparison even when its rows are still arriving. Other open comparisons keep running.
- Keep the paper size, text styles, simple headers and inline logos in letters saved as Word or PDF files.
- Review a due reminder from a desktop alert where supported. Choose whether to wait or force quit when the main window stops answering.
- Find an API request in History by its number when sent, without keeping the address or request name.
- Choose which requests appear in a Markdown, HTML or PDF guide. Test, copy and move values in a pasted JSON patch.
- Include a paragraph only for recipients who match a condition. Keep the selected recipient in view beside the letter preview.
- Open a plain text file as a Word copy, check common English typos offline and add comments beside existing ordinary Word comments.
- See which mock route replied. Check selected live messages and save a report without message text or check values.
- Back up saved notes and their pictures in a ZIP. Review missing files first. The copy is not encrypted.
- Keep a whole row when two lists disagree about consent. Send just the filtered differences to a note.
- Protect cookies and passwords echoed in API answers from being passed to later requests.
- Keep amounts such as 450.00 numeric in Excel copies. Count selected text identifiers without adding them up.
- Check named replacements and clock changes in Developer Tools. Map label columns and save Code 39 barcodes or a ZIP of individual SVG or PNG pictures.
- Check the listed values of a schema in JSON Studio, take the schema's names and values as suggestions while writing, fold several regions at once and get an unfinished draft back after leaving. Name a schema to save and reuse it on this computer.
- Check a pasted JWT signature against a pasted shared key. The key is used once and never saved. Tokens signed another way, such as RS or ES, are named as not supported here.
- Compare an imported API description with the open project and add only new requests. Existing edits and checks stay in place.
- Update an existing request's address and headers from a changed description after confirming each change. A changed method counts as a different request.
- Replay a sequence of mock answers in order, and start it over with **Reset scenario** when the next send needs the first answer again.
- Gather the linked next pages of a sent answer into one table with **Collect all pages**. Gathering stops at 50 pages or 100,000 rows.
- Let a run step wait for a chosen status and check again for up to a minute, and run a step only when an earlier step of the same row answered with the status you chose.
- Check an answer against a saved schema beside the other checks of a request, and read the first mismatch in plain words.
- Check API connections and automatic updates in Privacy. Pin Developer Tools for the session. Compare plain and formatted email, inspect message parts and find missing images without contacting a website.
- Reopen an unchanged Word copy to refresh a linked spreadsheet table on this computer. Add numbered references, review moved, new and missing paragraphs and restore wording or a missing paragraph from an earlier copy.
- Insert numbered captions and cross-references as editable text. The numbers count again when paragraphs change place or go away; check cross-references and citations in the text after rearranging.
- Review the week, filter tasks by tags and see what another task is waiting for. Find formulas that refer to a cell on the current sheet.
- Check which values an API request needs and review incomplete answers without losing the server’s status.
- Check recognised words beside a scan before sending the page as text or a small table. Adjust paragraph spacing and save selected pages of a document as a PDF.
- Move a task with its subtasks, check calendar conflicts and see when a desktop alert could not be confirmed.
- Reuse field choices and make repeatable sample data in JSON Studio. Test an API request without using or changing session cookies. See what happens to macros and outside links when saving a workbook.
- Review selected, visible or all saved spreadsheet rows before making letters or running requests. Check recipients, omit individual letters and make a separate reminder for follow-up.
- Cover recognised secrets when opening an API answer in JSON Studio. Review a nested list, keep identifiers as text and use amounts in an editable spreadsheet. Preview JSON patches before applying them.
- Find studio commands from the keyboard, move tabs without dragging and return through linked work. Show a document beside a spreadsheet, review replacements and check what a document contains before sharing.
- Recover unfinished Quick notes when recovery is enabled. Find unfiled notes, restore a paragraph from a previous version and check which task a reminder belongs to after an outside edit.
- Compare repeated records before joining files. Check regional number and date choices before changing cells. Review interrupted requests in History before deciding whether to try again.
- Find formulas that use a cell in hidden rows and folded-away columns too, and go to a result there with a clear word when it stays hidden.
- Keep the reading choices of a delimited file across reading it again when the columns keep their headings, and show the changes of saved cleaning steps again when their panel reopens.
- Warn about a linked sheet in an OpenDocument workbook when opening it, as with outside links in Excel files.
- Markdown Studio keeps edits marked as unsaved if it can’t confirm the latest text. Try **Save** again to send the full text. Long code examples inside quotes now open and save without overwhelming the preview.
- In Browser trials, hide **Return to QuireHut** when the main window disconnects. If **Send to Studio** had keyboard focus in the close dialog, focus moves to **Keep open**.
- Browser trials warn before closing a tab or window if Markdown Studio hasn’t confirmed an article is safe to recover. With recovery off, Studio keeps received text in memory. Save it before printing or exporting.
- In private tabs, changes to reading width, line spacing, theme and search engine last only until the last private tab closes. Memory settings stay shared. Browser blocks more searches that resemble local computer names or sign-in details and avoids offering a later site when you go back to a sign-in.
- Keep damaged tab and site lists intact and explain why a retry failed. Search open tabs without mixing normal and private results. In the Linux preview, fix reverse tab switching and shifted zoom keys, and recheck each download’s source before saving.
- Reader Mode keeps table captions and leaves gaps for merged cells so later values stay under the right headings. Markdown Studio marks raised and lowered text instead of joining the numbers.
- Keep line breaks, blank lines and indentation when sending plain text and preformatted examples from Reader Mode to Markdown Studio.
- Keep words and numbers separate when sending a short code example with a line break from Reader Mode to Markdown Studio.
- Keep a recovered scan available to retry if it cannot open. When quitting interrupts a batch, offer the remaining work without repeating finished or cancelled items.
- Finish a move when you try again after stopping it just before an original was removed. Before, it could say the move was complete while that original was still there.
- Keep earlier files and results when resuming an interrupted batch from Home or the command line. If a name is taken, **Replace** saves a numbered copy instead.
- If recovery copies cannot be cleared, QuireHut warns you and tries to restore the previous setting. Some copies may already be gone.
- Browser trials: retry an unconfirmed article or draft without making a second document. Return to the open Studio document without replacing your edits. Browser stops offering it when you close it in Studio.
- Browser trials: if Browser loses contact with QuireHut, paste your writing into another document and save it before closing Browser.
- Computer Care: maps of your drive finish faster. If you agree, QuireHut remembers the last map on this computer and shows it at once while it checks again. The map shows its date. Turn this off, or turn off folder access, to delete it.
- Computer Care: open any folder from **Space** with **Browse folders**. Show an item in its folder, always leave it, or move something from your own folders to Trash after a confirmation. System places, app data, libraries of photo, film and music apps and cloud folders have no Trash button. A folder that holds something you always leave stays too.
- Computer Care: compare the files in your own folders without choosing a folder first. Copies can be up to 16 GiB each, and the review suggests which one to keep and why. HEIC photos, turned or resized photos and similar videos are found too, and never chosen for you.
- Computer Care: on a Mac, see the local Time Machine snapshots and ask macOS to remove older ones.
- Computer Care: one check now finds old caches and logs of many more apps on Mac, Windows and Linux. The cache of a browser, editor, chat app or package tool is left alone while it runs, and QuireHut names the program to close. When only Node, Python or Java is open, QuireHut asks whether something is installing. The review says what comes back. Old logs, crash reports and temporary files are never chosen for you.
- Computer Care: with access to personal folders, the check also finds build folders of projects you have not touched for 30 days and old installers in Downloads. Nothing in this group is chosen for you. When only Node, Python or Java is open, QuireHut asks whether something is building. The group moves to Trash as whole folders and can be restored.
- Computer Care: reviewed extra copies, app leftovers and project builds can now move from Recovery to your system Trash after verifying that kept originals stay in place. Space returns once you empty Trash, and QuireHut offers to open it without ever emptying it.
- Computer Care: compiled scripts and browser page caches now free space with one confirm button instead of typing DELETE, while package downloads keep typed DELETE. Safety Net adds an optional 7- or 30-day automatic release for rebuildable caches in the background, faster batch moves, Windows browser block-file cache support when closed, and an editor activity check that ignores unrelated processes.
- Computer Care: after an app is gone, its other files can go to Trash too. QuireHut finds them by the app’s identifier, never by its name alone. Only caches and logs start selected, and shared folders stay. Nothing is offered while another copy of the app is here. **Reset app** moves an app’s own files to Trash while the app stays. On a Mac and for personal Flatpaks.
- Computer Care: **Remove several** takes up to 16 Mac apps or personal Flatpaks with one confirmation and shows a result for each. Mac apps with login helpers can be moved to Trash, and App Store apps open in Finder. On Windows, an app’s own uninstaller can start after you confirm its name, publisher and program. If any check fails, Installed apps opens instead.
- Computer Care: **Files without an app** lists files whose app is no longer installed. If one app could not be read, everything is marked **Not sure** and nothing can be moved. The same goes for files of an app that your Mac still knows on a drive that is not connected.
- Computer Care: turn your own login items off and on again. Security, backup and sync tools need a second confirmation. On a Mac and Windows, ask an open app to quit; **Force quit** appears only after that request. **Quick repairs** restart Finder or refresh previews, icons and fonts, depending on your system.
- Computer Care: turn on a **weekly check** for the space on your drives. It runs only while QuireHut is open and waits for jobs, daytime, a charger and the first five minutes. It sends at most one short system message, and selecting it opens the result where your system allows that. It deletes nothing. Low space that begins during the week gets one message of its own.
- Computer Care: warnings now also cover the drive with your files, and its free space is always shown. After four weekly readings, an estimate says when that drive may be full. If you keep Care Check totals, you also see which caches grew.
- Computer Care: the overview shows disk health, battery wear and heat, or **Not available**. The tray menu shows the free space of your home drive and has **Check now** and **Open Computer Care**.

## 1.3.2 · Protect unfinished work and local services

- **All tools** fits on far fewer screens. The studios come first, every other tool stands in columns by its name, and the list beside them opens one group with descriptions. The long Convert group is now **Convert to PDF**, **Convert from PDF** and **Scan and read**. The pin and the star of a tool appear when you point at it.
- Before updating from 1.3.0 or 1.3.1, copy important addresses, save drafts and articles as files and close Browser. Public builds after 1.3.1 disable Browser and Reader Mode on every system. Saved bookmarks, tab addresses and preferences stay on your computer, but you cannot manage them in Browser. Only compatible local trials on Linux and Windows let you enable Browser.
- Give pages more room in Browser trials. Flat tabs use a solid underline for the active tab. Search open tabs, right-click tabs for actions and use **More → Browser settings** for the theme, search engine, shortcuts, bookmarks bar and Reader layout.
- Update intact copies of the Browser guide from 1.3.0 and 1.3.1 without asking for a repair. A disabled or removed guide stays that way.
- The website’s home page has a calm moving background again: the house of the logo, with cards for the kinds of files QuireHut opens. The button at the top right stops it on every page. It stands still in narrow windows, as on a phone held upright, and when your system asks for less motion.
- Keep the open article in view if Browser cannot save a bookmark. Leave rejected sources and likely private headings out of suggested Studio filenames.
- Keep saved Browser data when disabling Browser or resetting feature settings. Reset leaves Browser off. Writing Assistant remains independently available for offline edits in Markdown Studio.
- Show eligible older bookmarks without rewriting a list that contains hidden addresses. Skip duplicate address suggestions when moving through them with the arrow keys.
- Keep shortcuts working after switching from a page to a blank tab in the Linux trial. Skip Wikipedia’s language and page menus when Reader Mode recognises the article layout.
- Computer Care: the large picture of each section moves gently inside its own outline. It stays still when your system asks for less motion.
- Keep values visible in Markdown Studio when a Reader table has fewer headings than columns. Send unusually sparse tables as lists so the preview still shows the rest of the article.
- Reuse the open Markdown document when sending the same loaded Reader article twice. Show whether Studio opened the text and whether it kept a recovery copy.
- Retain one Browser draft in compatible trials when **Keep unfinished work** is on. Pause recovery on conflicting text and keep earlier Browser copies unchanged when recovery is turned off. Remove a transferred copy only after Markdown Studio confirms durable receipt for that exact draft; newer edits remain separate.
- Review Browser drafts, temporary sessions and downloads before Quit, update installation, disable or feature reset. Keep open and Send to Studio cancel the action rather than forcing Browser to close. Sending keeps Browser open for review; a downloaded update remains ready.
- Choose whether to wait, cancel or force Browser to close if it stops answering a close request. If Browser loses contact with QuireHut, it asks you to copy your writing instead of offering to send it to Studio.
- Identify Reader Mode requests as QuireHut Reader. Open only the reviewed safe address in the default browser, with no fallback to a rejected address or transfer of sign-in state.
- Route native Quit and window close through the same unsaved-work checks. Repeating Quit does not approve discarding work. Preserve retained recovery copies on an unexpected shutdown when **Keep unfinished work** is on.
- Restore the previous recovery setting if clearing copies fails. Warn that some copies may already be gone.
- Spreadsheet Studio: open a new dropdown list with **Alt+↓** as soon as its arrow appears. The arrow no longer disappears briefly after you add the list.
- Restrict Email Sandbox and mock HTTP services to local test clients. Reject browser and proxy request metadata, and stop SMTP connections that send HTTP.
- Require a new webhook inbox token on every start. Use **Copy token** and send it in the `X-QuireHut-Token` header from a local test client. The inbox rejects browser-origin metadata and masks the token in captured messages and exports. The mock server and Email Sandbox REST API do not use this token.
- Keep the unshipped test harness local. Require a matching page origin for page commands and a separate test-driver token for native dialog answers, file injection and shell controls.
- The **Features** page of the website is much shorter. Choose a subject to see only its features, open the details of one below its card, and find the guides for each subject side by side. In Safari, closing the search of the website brings you back to its button.

## 1.3.1 · Fixes after a review

- Spreadsheet Studio: text you are still typing into a cell stays in its own record. **Apply filter** and the sort buttons wait until the cell is finished. Anything else that would change the order or the filter, such as a saved view, says "Finish the current cell first."
- Closing the app asks about unsaved work again after a quick note that could not be saved held the app back. Before, the second close shut the window at once.
- Document Studio: page numbers set to **Outside, for a book** keep the header, the footer and words behind the text on even pages, in every section. A page colour and mirrored margins stay as well.
- Document Studio: when a file already had its own header or footer for even pages, the message says that it shows now, and centre, left and right numbers reach those pages too.
- Email Sandbox reads an HTML message with comments, scripts or styles that never close about as fast as any other message of its size. Before, one of 800 KB could take half a minute.
- A quick note that is still open is saved before QuireHut installs an update or quits from a menu. If it can't be saved, QuireHut stays open and says so. On a Mac and on Windows, Quit in the menu now asks about unsaved documents first.
- Notes: the tools of a picture and of a link can be used from the keyboard, with Shift+F10 and Ctrl+K (⌘K on a Mac).
- History: **Clear history** now says that spreadsheet views saved only on this computer are deleted too. A spreadsheet that is open no longer brings them back. **Clear private notes** leaves them alone.
- Spreadsheet Studio: making ordinary cells of a table also takes away its slicers and its link to a source, and the panel says so. A table keeps a column that a slicer from Excel uses.
- Spreadsheet Studio: a new table in a sheet with buttons or tick boxes from Excel is written where the file format wants it. Grouping rows in a sheet with more than 20,000 groups no longer flattens the later ones.
- Spreadsheet Studio: a name of cells follows a new row, also when a sheet is hidden or added before you save.
- A damaged recovery copy of one spreadsheet no longer makes the app say that recovery is unavailable for others.
- Document Studio: editing a header keeps its content controls around words, and the form of its dates.
- Document Studio: a section break after a cover page can be saved. Changing page numbers no longer changes how later sections count, such as i, ii, iii in a preface.
- Importing notes says when a long footnote was shortened or a moving picture stands still. A ZIP file with an entry named only "json" can be imported.
- The website fits phones better, keeps the logo in shape, starts the download page with your own system, and puts the best answer first in both searches.

## 1.3.0 · Studios, notes and a Browser

Everything since 1.1.0. Version 1.2.0 was never published, so its changes are here too.

### Studios and shared tools

- The four studios share one look: the same places for menus, tools and the status line, one colour for each studio, and tools that fold into **Show all tools** only when they do not fit.
- Text sizes and spaces are the same in all four studios.
- The studios work together. Open a table of a note as a spreadsheet, keep an API answer in a note, a table or a spreadsheet with its secret values covered, and make a reminder from a cell or from words in a Word copy.
- Use **Send to** to move work between tools. Refresh a linked table in an open document after reviewing changes. Open a large answer as a spreadsheet.
- Use **Add to note** to link to a PDF page or spreadsheet range. To copy cell values instead, choose **Send to → Notes & Reminders**.
- Send selected Markdown text or the plain text of a test email to a note or document. Link an audio or video file to a note or reminder.
- Find Document Studio by typing “Word studio” in the Command Palette.
- Find tools with everyday phrases. See file names on tabs and reopen recent tables in Data Studio.
- **History** now also lists the spreadsheets, Word documents, text and JSON files, videos and recordings you open. It updates at once. Settings files such as .env are left out.
- **Open** in Spreadsheet, Document and Markdown Studio now offers only files that studio can open. Lists, pictures and saved steps are filtered the same way. An ODS spreadsheet no longer opens a second tab in Document Studio.
- Zoom sits at the bottom right in spreadsheets and Word copies. **Fit width** shows the whole width of a page. A page is made smaller by itself when the window is narrow.
- Right-click a note or a request for its menu. Side panels keep their width, and a Word copy opens its review margin only when there is something in it.
- **Show all tools** no longer opens and closes by itself at some window widths.
- Ignore outdated studio search results when a tab closes. Use the same offline writing rules in the desktop editors and Browser.
- Continue from a result without saving a temporary copy yourself. Take a PDF or JSON table into Data Studio. Create sample rows in JSON Studio and send a sample to a local Email Sandbox project.
- Find **Batch and recipes** in **All tools**. It is no longer in the sidebar, where you can pin it. While work is going on, **Running** in the sidebar shows how many tasks there are and opens the list.
- Launch quietly at sign-in by choice. Run a saved API project against local test data from the command line and write a JUnit report.

### Notes & Reminders

- Keep Markdown files in a folder you choose with **Notes & Reminders**. Search, pin, tick tasks and set reminders. Missed reminders appear on Home when you return. Open a linked page or cell from a reminder, add a quick note to today’s page, and plan checklist items in Today, Board or Calendar.
- Write in Notes & Reminders as you read: headings, lists, ticks, tables and pictures look finished while you type. **View → Show source** brings the signs back. Lines you don't touch stay exactly as they are in the file.
- Type **/** in a note to insert a heading, list, table, picture or drawing, and **[[** to link another note. Tools appear above chosen words. Drag a paragraph or move it with **Alt** and the arrow keys. Tick a task with **Ctrl+Enter** (**⌘Enter** on Mac).
- Add a task in one line, such as **Call Aoife tomorrow at 3, every week**. The date, time, repeat and reminder are filled in. Drag a task to another day. **Tonight at 9** means 21:00. A tick finishes the reminder too, and opening the task again brings it back. A task that repeats gets its next date wherever you tick it. The arrow beside **Later** offers several times.
- **Import notes** also reads Word, Excel, PowerPoint, PDF, HTML, text and CSV files, alone, in a ZIP file or in a whole folder. Each file becomes a note with its headings, lists, tables, links and pictures. What had to be left out is named.
- Drop a Word, Excel, PowerPoint, web or text file on a note and put its content in, or keep it as an attached file. A PDF shows its first page. Large pictures come in as a smaller copy instead of being refused.
- Drop pictures and files into a note. New templates: shopping list, lesson and visit. Any note can serve as a template.
- Resize a picture in a note, give it a caption, put it beside another one, see it in full size, and take the text out of it. The search finds words in pictures.
- Print a note or save it as PDF, Word, a web page or Markdown, with its pictures. Several chosen notes become one document.
- Rename a note and the links to it in your other notes follow. Search shows where your words are.
- Sort and group the note list, see small pictures in it, use folders inside folders, and choose several notes to move, tag, pin, print or delete them together.
- When a note was changed outside, compare both versions and choose one, or keep both as two notes.
- A note made by another program is now changed in its own file. Its first text is kept in **Version history**, and its own properties stay as they are.
- The first line of a new note becomes its title, and a note without a word is no longer kept.
- Choose keys for a quick note from any program in **Settings → Shortcuts**. A small window opens while QuireHut is running.
- Save searches in Notes and link a note to a request in a saved project. Opening the link leaves the request ready for review.
- Preview note imports, undo the last import, restore an earlier version and review changes to a linked table before accepting them.
- Notes and its task views use icons in the toolbar, with words where an icon alone is not clear. The note list shows the first line after the title instead of the title again.
- The board opens much faster in a notebook with thousands of notes.

### Document Studio

- Read and search a document in **Document Studio**. Keep private page notes separately and link a page or spreadsheet cell to a note. Rename or duplicate it, save the preview as a PDF, export the text or edit a PDF copy.
- A Word file opens ready to write in. The first change makes a copy, and the original stays as it is. **View → Original pages** shows the file as it was.
- See page breaks, headers and footers while writing in Document Studio. Adjust margins and indents with the mouse or keyboard. Switch to a continuous draft or check the PDF before saving.
- Page breaks in Document Studio match the saved PDF for documents that use LibreOffice’s own fonts, also on a computer without these fonts.
- Edit Word documents with a toolbar of icons and menus in groups. Pick text colours and highlights from a palette, and alignment and line spacing from short lists. Page setup is under **File**. Letters and comparing are under **Tools**.
- Select across paragraphs with the mouse in a Word copy. A small toolbar appears beside the selection. Type **/** to insert a heading, list, table, picture, page break or contents list.
- Strikethrough, superscript, subscript, indents, space before and after a paragraph, and **Clear formatting** are new in Word copies. The style list shows how each style looks.
- Page setup in Word copies has its own top, bottom, left and right margin, many paper sizes and your own, columns, borders, a page colour and a watermark, with a small live picture. Each section of a file can have its own pages, and you can start a new one with **Insert → Section break**.
- Write headers and footers right on the page: left, middle and right, with bold, colours, a logo, the date, the title and more. The first page, odd and even pages and each section can differ. **Insert → Page numbers** offers places, looks and a number to start with. For books, margins can be mirrored.
- A contents list follows the headings while you write. The saved file has the right page numbers, and Word can update the list too.
- Start a document from a letter, report, minutes, CV or invoice.
- Format selected words in mixed paragraphs, edit lists and tables, and recover a Word draft. Set headers, footers, page numbers and paper size in a new document or a supported existing copy.
- Edit a Word copy, review suggestions and comments, compare corresponding paragraphs and make letters or labels from a list.
- Undo takes back typed words one at a time instead of letters. Drag the corner of a picture to resize it. The status line shows the number of pages. **View → Focus on writing** hides the tools.
- HTML and Markdown exports of a Word copy keep lists, links, bold, italic, line breaks and footnotes. What cannot be in them is named.
- New Word documents bring their own styles, so Word shows them as the page does. Every numbered list starts at 1.
- Splitting a paragraph of a Word file keeps its style and settings. Refusing a suggestion brings its bold words, links and notes back.
- Paragraphs written from right to left stand on the right side in Document Studio.

### Spreadsheet Studio

- Open a CSV, TSV, XLSX, XLSM or ODS file in **Spreadsheet Studio**. Larger tables show the first rows while the rest load. Save visible rows as CSV. Find and print a row, filter and sort, preview cleaning steps or compare a selection. Save a separate table of displayed values. Search for **Data Studio** to find your comparisons.
- Edit cells directly, recover changes and save edits across multiple sheets. Use typed formulas, dropdowns, colour rules, reusable cleanup steps and editable Excel charts. Export a selection, visible rows or the full sheet.
- Find spreadsheet commands in the **File**, **Edit**, **View**, **Insert**, **Format** and **Data** menus, with icons and shortcuts. **Find a function** searches them by name.
- Format cells from the toolbar without opening a side panel. Choose a currency, percentages, decimals, fonts, colours, borders, alignment and wrapping. Copy a look to other cells with **Paint formatting**. Underline and strikethrough are new.
- Rename, duplicate, move, hide, show or delete a sheet from the menu on its tab. Add one with **New sheet**. A new or duplicated sheet is ready to write in at once, and undo takes it away again.
- Choose which sides of a cell get a line, how thick it is and its colour. Turn the text of a cell. The lines and turned text of a file are shown.
- Give a cell of an Excel file a link or a comment, see the ones it has, and change or remove them. They move with their row or column.
- Put charts on a sheet of an Excel file. They follow their cells, and can be moved, resized and changed. Charts of other programs are shown when QuireHut can draw them.
- Colour cells by their values with shades, bars and rules in Excel files, and see the rules a file already has.
- Decide what may be typed into cells, with your own message. Checks of a file now apply while you type.
- Give cells a name for formulas, and protect a sheet with some cells left open.
- Put tick boxes into spreadsheet cells and tick them with a click or the space bar. Dropdown lists open in the cell, and each value can have its own colour.
- Group rows or columns of an Excel file and fold them away with one click. Groups from other programs work too.
- See the pictures of an Excel file on its sheet, and put a picture into a cell with **Insert → Picture in this cell…**. It moves and resizes with the cell. Drag it or use the arrow keys, and describe it for people who can’t see it. The place and the camera of a photo are left out of the workbook.
- Turn cells of an Excel file into a table with **Insert → Table**. It has a name, headings with filters in Excel, 28 looks in the colours of the workbook, and a kind for each column. It grows when you add rows or columns.
- Colour every second row of a spreadsheet with one click.
- Split a column of text into several, and remove repeated rows, right in an Excel file.
- Paste only the values, formulas, formatting or column widths of copied cells, or turn rows into columns.
- See what a function takes while you write a formula, the cells it uses in colour, and what an error means.
- Freeze rows and columns by dragging the line beside the headings.
- See the pages before you print a sheet. Choose paper, direction, margins, size, a header and a footer, and keep them with the workbook.
- Drag the page breaks of a spreadsheet before you print. Print all sheets at once, give the first page its own header, repeat columns, and list the comments at the end.
- Save what you filtered and sorted in a spreadsheet as a view with a name, and return to it with one click. Excel files keep their views, and Excel 365 shows them too.
- Filter a spreadsheet with slicers: buttons for the values of a column, which the summary and its chart follow.
- Show one large number with its name, and how it differs from a second one. It can become cells with live formulas in an Excel file, or a picture.
- Show up to four values side by side in a summary, and the share of a row or column.
- Group filtered rows by two fields, inspect the rows behind a total and export a chart. Apply the same cleaning steps to another file and compare the results.
- Choose a decimal comma, the sign for thousands and the order of dates for one spreadsheet in **File → Settings of this file**. The file keeps its values.
- Let an Excel file calculate only when you choose **Calculate now** or press **F9**.
- A new word in the heading of an Excel table now reaches the table itself and the formulas that use it. Before, Excel could offer to repair the saved copy.
- Rows and columns can be added, moved and deleted in workbooks that have tables.
- Rename a sheet in a workbook with formulas. Formulas, named ranges, rules and links that use the sheet get the new name.
- When a sheet can't be renamed, moved or deleted, the message now says why, such as a chart that uses the sheet.
- A renamed, hidden or duplicated sheet keeps its unsaved edits, and they can be undone and saved.
- Save now waits for a spreadsheet edit that is still finishing. Before, pressing it at that moment did nothing. The recovery copy no longer reports a fault when an edit overtakes it.
- An edit in Spreadsheet Studio that overtakes a slow read no longer makes the app read the file again and drop unsaved changes.
- Links and pictures of a sheet stay in the Excel copy when another program wrote the names of its parts with capital letters.
- Changing a dropdown list keeps bold and coloured letters that Excel gave to its words.
- Charts and pictures move with their rows as soon as you sort or filter.
- The chart of a summary keeps its kind, title and colours while you filter.
- Filter buttons of an Excel file stay with their columns when you add or delete a column before them.
- Summaries and filters by month, quarter or year work with Excel dates shown in any form, such as 3/14/2024.
- Rows at the end of a printed page are no longer cut off when lines between cells are on.

### PDFs and pictures

- See a quick preview while scanned PDF pages sharpen. The reader draws the visible area first and prepares more of the page in the direction you scroll.
- Keep PDF pages in view during continuous scrolling and follow fast Page Up and Page Down presses. Read and edit signed PDFs without repeated banners. Signature controls fit in narrow windows and edits still save to a separate copy.
- Resume reading where you stopped or go back to page one. Saving your position no longer reads the whole unchanged PDF on every page turn.
- Keep fewer old pages in memory. Pause automatic scrolling and file checks in hidden readers. Leaving Fill stops the background search for fields, while verification of applied values still checks every page.
- Keep private reading notes separate for PDFs with the same name. Notes and your last page follow a PDF when you replace it in QuireHut. Review earlier notes after an outside change, including notes on missing pages. Check how many notes will be deleted before clearing them or turning off file history.
- Clear private notes and turn off file history even when the saved notes are damaged. Settings says so first, and nothing is deleted without a second confirmation. If another program holds the notes, you can try again.
- Compare a compressed PDF with the original at the same zoom. Select and reorder pages within each file when merging. Find PDF modes by name and revisit named picture edits.
- Press Space to preview a selected file before renaming or packing it. Try one file before running a batch and retry only the failures.
- Share the open PDF in memory with its renderer. Release the idle viewer when nothing is open and use faster settings for large AVIF exports.

### Developer Tools, API Studio and Email Sandbox

- In **Developer Tools → API Studio**, import a collection, organise requests in folders, check answers and run rows from a table. Save a report or open the answers as a spreadsheet. Projects save back to the file you opened and can recover unfinished work.
- API Studio has a slim bar for requests, environments, the mock server, live messages, sample data and history. **Try an example** gives a first answer on this computer. Paste a cURL command into the address to fill in a request.
- In API Studio each area shows its list in the same place, with a search and a **+**. **Save** stands beside **Send** and says when there is nothing to save. New, Open and Export are in the **File** menu.
- Test local mock routes, catch webhooks and inspect live messages. Requests to other servers start off. You can allow them for the current project session and review where data will go.
- **Console** on the last line of API Studio lists the requests of this session and what went wrong, with secret values covered. The same line says whether requests may leave this computer.
- Read an answer in API Studio as text, raw, as a table, as a page or as a list that folds. Search it, copy the path of an entry and compare it with an earlier answer or an example. The answer can stand beside or below the request.
- API Studio shows the variables a request uses with their values and marks the missing ones before you send. Two opening braces offer your variables. GraphQL requests can list the fields of the server, and a run shows a small chart of its times.
- When an API project can't be opened, the message names the line or the request to look at. Ctrl+S or ⌘S saves the project, including the field you are typing in.
- Bring back a removed API request with **Undo**. Use a variable inside the value of another one. Copy the path of an entry whose name has dots or spaces, and use it in a check.
- API Studio shows the project on its tab, marks missing body variables and breaks down measured response times on a single bar.
- Open Developer Tools faster. Each tool loads when you choose it. If one can’t open, QuireHut says so and you can try again without losing what you typed in the others.
- Email Sandbox queues large messages when several senders connect at once. It also reads more international names and keeps incomplete messages out of the inbox.
- Starting the same Email Sandbox project twice from the command line keeps its active listeners so stopping the project can release both ports.
- On Mac and Linux, Email Sandbox no longer sometimes says that another window uses a mailbox when none does.

### Browser and Writing Assistant

- Open Browser with a customizable new tab, local suggestions, private tabs and keyboard navigation. Resources can release inactive Reader Mode pages while keeping interactive work loaded.
- Review selected text in a writing popup. Use basic edits or explicitly choose an installed local Ollama model. Check a suggestion before replacing text and use Undo to restore it.

### Linux developer preview

Interactive websites are not in the installers. These changes need a build from source with the preview turned on.

- Try interactive HTTPS pages and isolated local projects in the Linux development preview. Search inside a page, mute a site or test a live update without reloading the project.
- Keep your sign-in when you enter another address in an interactive Linux preview tab. Choose a new session to use a second account, give each tab a name and reset one without closing the other.
- Open a public HTTPS link in a separate tab from the Linux preview’s link menu, with Ctrl+click or with the middle mouse button. Review the address first. A private source opens a private tab.
- Choose Stay or Leave when a site warns about unsaved changes during navigation in the Linux preview. A blocked link or pop-up can now show a reason and a way to review the current site in your default browser.
- Save a direct HTTPS attachment in the Linux development preview. Track or cancel the transfer in Resources. Existing files stay intact.
- Rewrite selected text in plain website fields.

### Reliability, privacy and installation

- **Open with** also offers QuireHut for TSV files on Windows and after the Linux setup wizard.
- An old recovery copy of a document or spreadsheet that can’t be removed no longer stops QuireHut from opening.
- On Windows, choose between two installers for the same app. **Standard** is smaller and uses the WebView2 already on the computer. It changes nothing if that is missing. **Full offline** brings it along, and earlier versions keep updating with it.
- Keep links inside offline mail and design previews from navigating away. Update the Linux desktop bus library to handle unknown headers safely.
- On Mac, **Speed → What is using this?** now finds an app that is opening or closing other files at the same moment. If it can’t look at every program, it says that it checked only a part.
- On Mac, the processor use of the whole computer no longer disappears when other programs read it often. An app you opened in the list stays open while a new value is being measured.
- Safety Net no longer sometimes asks you to review a selection again when you restore or list files right after another step.
- Check pull request titles before starting expensive jobs. Distinguish cancellations in the queue from those after runner assignment. Maintainers can pause new owner merges, recovery and release runs. Only the owner can authorise publication.

## 1.1.0 · Computer Care

- Keep the Space Map and its size labels in view when you open details or resize the window.
- Open **Space → Hidden space** to see where measured space goes. Compare sizes and see what each choice would change. Locations that couldn’t be measured stay separate.
- Open **Privacy → Permissions** to choose which folders to include. Protected app data on Mac has a separate choice. You can turn access off and recheck.
- In **Apps → Behind the scenes**, review helpers and login items. Where the computer can’t verify a detail, follow the steps to check it yourself.

- The sidebar uses all four colours of the logo, one for each place. Pinned tools have their own heading, and **Settings** stays in reach at the bottom. The button that collapses the sidebar is beside the name.
- Sort selected Downloads and return them later. Compare an archive by content, keep one original in each set of exact copies and check selected project builds. Restore files across saved groups in Safety Net.
- Check which apps have a file open, look for a backup record, compare apps during installation and check a chosen PDF for private details.
- See which app locations were checked, compare whole-computer activity with the busiest apps, and see how much storage remains unidentified. Review locked and recent caches separately. Choose low-space warnings and a login reminder without storing an app name.
- Explore QuireHut Computer Care by icon. Icons lift briefly when you open a room or a detail, unless you prefer reduced motion. Ask Care opens a room from a short question. See what was checked, switch rooms without losing a selection and return to Safety Net to restore files.
- Open Space for a map of measured locations, include personal folders by choice and set a space goal. Choose which exact copy to keep without picking the same files again.
- Review larger groups of caches, see progress and restore one file or a group. Moving files to Recovery frees no space. Permanent cache deletion needs separate approval.
- Choose **Check this computer** in QuireHut Computer Care to review six results, see which locations could not be checked and confirm one cleanup plan. Remember size totals only if you choose. Use the shared ignore list to keep a source out of cleanup.
- Review selected package downloads, local models, projects and Trash. Move selected cache files or verified extra copies into local Recovery. Restore batches after restarting.
- Explore Space Map, pause a large check, protect a reference folder, compare with an archive and save totals without folder names. Find exact copies and compare similar photos with a slider.
- Compare apps, recognise them by their icons where available and review removal in **Apps**. For eligible installations, send a Mac app to Trash, open Windows Installer or request removal of a Linux Flatpak for your account. After checking the result, you can review older cache files for supported apps. Recovery can restore these files. It cannot reinstall an app.
- Compare a PDF or photo with the copy you intend to share. Review browser caches, including Vivaldi, and clear QuireHut’s recent list with undo until you quit.
- See which apps are busy, compare readings before and after a job speed change, and check readiness before recording or exporting. Preview warning thresholds, open a section from the tray, get help with common problems or darken the screen for cleaning.
- On Mac, QuireHut now opens the files you select in Finder even when the app is closed. Finder also lists QuireHut under **Open With** for Markdown files.
- **Open with** now covers the file types in **Open files** on Mac, Windows and Linux. The Linux setup wizard passes all selected files to QuireHut.
- Files opened from your computer wait for password and close questions. They open separately even when the current tool accepts dropped files.
- Videos with an unknown picture size now open in the video tool. Icons containing an opaque RGB picture can be previewed, and JFIF, PSD and SVG pictures reopen from History.

## Website

- Follow illustrated examples for large logs, text encodings and printable label sheets.

- Find Developer Tools by task, with examples for cleaning text, inspecting requests, checking dates and reading saved codes.

- The Developer Tools guide follows the app's eight sections. Each has a direct link and examples. The Email Sandbox guide covers setup, message previews, retries and missing mail.
- A light new look in the logo's colours, with a calm moving background you can pause. The home page shows PDF editing, a picture comparison to drag, a payment check, video cutting and the Email Sandbox at work on sample files.
- The end of the home page shows what stays on your computer, answers common questions beside the help pages, and lets developers try four commands with their real replies.
- Everyday guides and technical pages are separate, each with its own menu. File limits and what QuireHut can't do yet are explained in plain words.
- Choose an installer for your computer, preview the desktop tools and follow step-by-step guides for common file tasks.

## 1.0.1 · Installation and update checks

- Check upgrades from 1.0.0 for preserved settings and recent files. Keep the existing checks for older installations.
- Check every installer and signed update against the private draft before publication. Verify download links and sizes again after publication.
- Run related tests together on pull requests and keep the full cross-platform checks for releases.

## 1.0.0 · First stable release

- Logs and masked reports hide the whole value after a secret name, also in JSON inside JSON, lines that were cut off, values containing bullet characters and names you add yourself. Dates and long numbers stay readable. Very long lines and private-use characters no longer block or break the window.
- Cancelling or failing a JPG or WebP screenshot export keeps the capture unsaved and preserves its cached copy. Saving a recovered partial recording keeps its original segments available for another try.
- Data Studio keeps ambiguous currency signs such as `$` in their own totals bucket instead of folding them into a default currency like `EUR`, enforces `requireMatchingCurrency` for inline currency tokens, never adds up different currencies in a repeated key, treats `usd` and `USD` as one currency and updates currency totals after each review decision.
- JSON Studio joins Structured Data and Code from JSON. Inspect a tree, graph or table, review fixes, compare documents, convert formats and generate models without pasting the same data again. Keeps line breaks inside CSV cells, converts larger CSV files to JSON, follows the chosen layout and always shows the result of your latest edit.
- The Email Sandbox has a clearer list and reader, copy-only links with mismatch warnings, a full attachment viewer, local SpamAssassin scoring and HTML client checks. Answers a sender whose message has a line over 2 MiB with error 500, reads Windows-1252 characters such as € and curly quotes, and writes RFC 4155 dates when exporting a mailbox.
- Read large logs in sections, search ahead and save a masked report across the whole file. Keeps stack traces with blank lines together and stops with a message if the file changes. Open and convert UTF-16, Windows-1252 and ISO-8859-1 text without silently replacing characters.
- Export batches of QR, EAN-13 or Code 128 labels as a printable PDF on A4, Letter or custom paper, skip used slots and review exclusions before saving. Read codes from PNG or JPEG pictures, preview HTML at two widths, and check color contrast and gradients.
- Every Developer Tool, including Email Sandbox, can fill the window and restore without losing your draft. Switch between related text tools and diagnostic views while keeping separate drafts; ordinary log and settings reports keep recognised secrets masked after a temporary reveal.
- Markdown saved with its files no longer names folders of your computer, and a file that is both linked and drawn in a chart is found.
- **Markdown: next view** has a shortcut of its own, Alt+Shift+V (⌥⇧V on a Mac). Shortcuts with Option now work on a Mac when the key would type a symbol.
- Bars of tools show an icon beside each name in a large window and icons alone when narrow; button and tab labels use a calmer weight; every card in All tools has a pin icon and uniform vertical spacing.
- Apply least-privilege macOS entitlements per executable when packaging without overwriting Developer ID signatures, show `PDF` as the macOS document type name, and print `hdiutil attach` error details on disk-image failures.
- Mask standard and custom IP headers such as `X-Upstream-IP` and `X-Forwarded-For` in `quirehut-cli har`, report actual written ICO dimensions, exit cleanly on broken stdout pipes in `quirehut-cli languages`, broaden `quirehut-cli --help` and clarify `.md` naming in `quirehut-cli ask --help`.
- Drop the standalone "Every change" link line from plain-text notes in `latest.json` and promote accepted drafts without rebuilding.

## 0.6.0 · Finding tools and protecting work

- Find tools by task, file type and approximate spelling. Open files from Home and see relevant actions while reading a PDF.
- Keep form filling, visible signatures and certificate signing distinct. Check pending edits before passing a document to another tool.
- Keep Markdown Undo predictable when the preview falls behind in everyday documents.
- Follow keyboard focus from file selection through saving. Confirm before discarding recovered work.
- Check that a saved result still matches the file you made before passing it to another tool.
- Keep image previews in step with edits and show what happens to transparency. Carry the saved edits into the next tool.
- Compress a PDF directly after scanning or combining pictures. Show files left out, failed or skipped alongside the results.
- In Data Studio, keep table review warnings and prevent stale exports. Show archive selection scope and keep sync results available for review.
- Complete copies before deleting mirror files. Keep conflict copies and protect unrelated files during cleanup.

- Keep a recording’s marks and size when another recording is opened.
- Keep new captures temporary when recovery is off and protect recordings active in another window.
- Block mirror deletions from hidden-only sources and confirm large deletions separately.
- Restrict local mail access and align sensitive-value masking across Developer Tools.
- Keep neighbouring tables separate, preserve editable rows in Word and flag ambiguous comparison dates.
- Recover raw scans and recording data after interrupted sessions when recovery is enabled.
- Keep a screen recording when the finished file cannot be saved, and follow free disk space instead of a fixed 4 GB limit.

- Add a local Email Sandbox in Developer Tools: loopback SMTP capture, SQLite inbox, projects, failure simulations, email validation, responsive previews, setup examples, REST API and `quirehut-cli mail`.
- Edit, merge and remove the password from PDFs with author restrictions without the permissions password.
- Preview sanitized HTML in Developer Tools with device widths, source, text, line-numbered local checks, email headers and tech info.
- Keep striped, wrapped and multi-page PDF tables together, keep dark header colours in Word, preserve merged cells and column widths in Excel, and name content left outside the tables for review with **Choose tables in a PDF**.
- Keep the picture stream as it is when adding or replacing a video's sound if the output format can hold it; a size limit, picture edit or incompatible format still converts the picture.
- Compare calendar dates using the chosen date convention and read plain thousands in Data Studio, while keeping ambiguous amounts such as `13,734` out of totals and transforms.
- Count every missing file in a folder comparison even when duplicate content hides it, block sync deletions when the source is unreadable or unexpectedly empty, and protect path conflicts, newer files, existing command-line outputs and source names.

- Restore queued and applied Data Studio steps separately after an interruption. Find and replace can target all columns.
- Report unreadable audio instead of displaying a silent waveform. Limit decoder threads for each input.
- Release viewer memory sooner after closing the last document.
- Give Mac permission guidance and announce recording state changes without reading each timer tick.
- Switch Mac app bundles in one step when updating from the terminal.
- Use the scan resolution or rendered PDF resolution for OCR previews and reports.
- Keep unrelated accessibility descriptions when changing PDF text or removing an object. Keep word boundaries and brackets when rotating mixed-direction text. Refuse changes that cannot preserve them.
- Keep Bengali, Hindi, Arabic and mixed-direction clusters together when editing PDF text, refuse unsupported emoji and glyphs instead of dropping them, keep multiple signature strokes apart, and refuse to sign over a damaged signature or a certification that forbids the changes already made.
- Mask HAR addresses on both sides of a request, webhook and reset-token URLs, and credentials under unexpected field names; report invisible, white, tiny, clipped, covered and transparent PDF text while marking OCR layers apart. Review every page of entries and save or copy the masked set. Inspect a local file with `quirehut-cli har`.
- Check the files in a Markdown ZIP and leave out names mentioned only in prose or ordinary code.
- Confirm replacements against reviewed copies. Protect batch recovery files and prevent manifest files from overwriting inputs.
- Keep Data Studio steps separate from reports, finish opening inputs before editing and recover an undo of the last saved decision.
- Keep consecutive print jobs apart, block repeated scan submissions and separate pending recording writes from a new take.
- Review hidden areas before starting a picture batch. Saved WebP sizes remember lossless output.
- Check time entries, recognise common tool searches and avoid reserved type names in generated code.
- Stage updates on disk and verify a replacement AppImage before switching files.

## 0.5.0 · Data, files and capture

- Saving, printing or passing a PDF on no longer leaves out typed text or a drawing that was not added yet
- Areas marked for redaction can't be left readable without your knowing: QuireHut asks whether to remove them first
- Page numbers read 1, 2, 3 again instead of 000001. Zeros are only added to Bates numbers
- The sidebar is Home, All tools, Batch, History and Settings. Pinned shortcuts sit under those, and every tool remains in All tools. An open PDF or picture stays in its tab when you choose an action that fits it. Home and All tools name that file before using it. Search for “compare folders” opens that panel in Files.
- **Files** compares two folders, plans a sync, packs ZIP, TAR and TAR.GZ, and prepares an offline copy from a list of checksums. 7z is not available. A password is used once and not kept.
- **Data Studio** opens CSV, TSV, Excel, JSON, XML, HTML and Markdown, matches columns and saves the rows that differ. Pasted cells open from the left or right table card, read only when you choose a side. Wide previews and mapping lists scroll without stretching the page or slowing down. HTML and Markdown use the first table. A reviewed PDF table can be opened there with its cells.
- **Settings → Updates** checks GitHub Releases by hand or once a day, can download in the background with progress and Cancel, shows release notes, verifies the signed package before asking to install and restart, and stops when unsaved work or a running job would be lost. Both network options are off by default.
- **Capture and record** takes a picture or recording of a screen or window, with the microphone if you turn it on. It opens pictures so you can annotate them, permanently cover or cut out an area, read text, pick colours and measure. On Windows it can also record only an area, and the computer's sound where the system offers it
- **Developer Tools** are under **All tools** and stay on this computer. They draw real QR codes and EAN-13 and Code 128 barcodes, keep every digit and every key of JSON, and ask before typed text is lost
- **Scan** chooses its output separately from the scan profile: PDF, searchable PDF, PDF/A, JPG, PNG, WebP, OCR text or Word, and tables, with Test connection, custom profiles, split previews and suspect-page rescanning
- **Print** adds page shortcuts, collation, orientation, borders, photo layouts, an independent Form values toggle, manual-duplex calibration, a batch queue with proof copies, and clipping/sheet previews
- **Read** adds offline read-aloud with installed voices, focus mode, view history, temporary rotation, auto-scroll, a magnifier, copy area, private reading places and search across open PDFs
- **PDFs** warn when the file changes on disk and keep edits as a working copy instead of replacing it silently; forms review issues before saving, hide password/no-export fields, and collect repeated widgets
- **Signatures** add visual draw/type/picture marks, approval helpers bound to the exact revision, offline OCSP evidence and verification reports; printer submission receipts are tracked per printer
- **Home** has a search box for tools and typed requests, with everyday tools such as **Edit PDF**, **Compress PDF**, **Split**, **PDF to Word** and **Compare documents** beside your favourites
- The desktop executable and macOS Dock now show QuireHut. The command-line tool is `quirehut-cli`.
- Batch is the one place for a new batch and for work that is already running. Settings is plainer, and its icon is a gear.
- A tool opened from a document you are editing works on it as you see it. Before, some said that the file was no longer available
- `quirehut-cli` starts on Windows again. It needed more room than Windows gives a program at first
- Settings, recipes, history and unsaved work of earlier versions are kept
- Diagrams have a calmer, softer look: rounded cards with a subtle shadow, quieter lines and labels on small pills. The grey print theme stays flat.

**Data Studio**

- Deciding on a repeated key accounts for every row. Rows without a partner are listed as left only or right only and saved with the exceptions
- Ignoring a difference or a repeated key no longer counts it as matched
- A comparison can't be saved after its tables, matching rules or transforms changed, and transform steps start from the table as opened
- Reviewed PDF cells are compared as reviewed, and columns that share a name are numbered
- Amounts such as 2,300.00, $250, USD 250 and (40.00) are compared and totalled. Different currencies are never matched or added together, and an amount that could mean two numbers is left out and listed
- Long numbers in JSON files keep every digit

**Files, recovery and updates**

- A copy counts as verified only after the file in the chosen folder was read again. Transfers say what was in conflict, skipped or failed, and `quirehut-cli` ends with an error when something did not arrive
- Folder sync never acts on an old preview, runs plans that only delete or keep both, and copies a file again when it changed without changing size
- A rename that is stopped or cut off puts the old names back without writing over newer files
- Recovered work stays on offer until its new copy is safely written
- A cancelled update download stays cancelled, idle pages no longer hold back the restart, and too little disk space is said plainly

**Conversion, repair and editing**

- PDF to Excel and CSV keep a table's dark header row and its columns
- Spreadsheet conversion names the formula cells it had to leave empty
- A typed signature is filled instead of striped
- Repair PDF recovers the whole pages of a cut-off file
- Text from Bengali and right-to-left pages reads much better, and says when to compare it. Added Hebrew text is no longer mirrored
- Sideways pages are turned before recognition. `quirehut-cli recognise --as-it-is` leaves them
- Old .doc, .xls, .ppt and .odp files that can't be read here say so when they are chosen
- Photos stored in an unusual wrapping can be compressed, and flattening keeps comments it can't draw
- No more names like `survey-.csv`, and notes say what their numbers count

**Finding your way and staying safe**

- Search understands everyday words, such as “make smaller”, “join files”, “rotate a picture” and “dark mode”, on Home, All tools and the search box
- Closing a tab or QuireHut while something is still working, or with form fields, review choices or table steps not saved, asks first
- Words typed in a box but not yet put on a page are no longer left out of a saved copy without notice
- A file that takes a moment to open is named on screen, and a double click opens it once
- The PDF tools stay on one row and panels fit in the smallest window
- A long comparison no longer holds up other clicks, and closing a document frees its pages
- Choosing high contrast no longer hides the window
- The background stays still unless Movement is set to More, so an idle window no longer keeps the processor busy
- Review decisions in Data Studio come back after a crash
- The rows you compare are the rows you see, you are told when a file changed since it was opened, and files with different delimiters can be joined
- An interrupted rename gives every file its own name back and says so at the next start. Rename and Pack accept any kind of file
- A sync preview and a folder comparison are no longer cut off at 40 lines, and a saved transfer list can be opened in the window
- After a stopped command-line run, `--retry-failed` makes only what is missing

**Right-to-left text, repair and printing**

- Editing right-to-left text no longer mirrors or doubles brackets
- Repairing a cut file no longer fills empty pages with unrelated data
- Arabic, Hebrew and Bengali text made from Markdown is drawn and read back in the right order
- Added text, stamps and plain-text files accept any writing that a font on this computer has
- PDF/A accepts forms whose standard fonts list their own signs
- Small drawn signatures are kept in Word and HTML, and printed sheets show notes and marks that carry no drawing
- Two-tier table headings stay with their table in Excel
- `quirehut-cli recognise` makes a searchable PDF from a picture
- Arabic taken from a PDF made by LibreOffice keeps its commas and question marks in place, and the editor no longer shows them as separate paragraphs
- Markdown made into PDF draws brackets around Arabic the right way round

## 0.4.1

- Saving, printing or handing a PDF to another tool no longer leaves out typed text or a drawing that was not added yet
- Areas marked for redaction can't be left readable without your knowing: QuireHut asks whether to remove them first
- Page numbers read 1, 2, 3 again instead of 000001. Zeros are only added to Bates numbers

## 0.4.0 · Markdown Studio

**Markdown**

- **Markdown Studio** is a new place in the sidebar to read and write Markdown files: the source with colours, a live preview beside it, and the pages as they are printed. Nothing in a document is run or loaded from the internet, and a file you don't change stays the same to the byte
- Tables can be sorted, extended, moved and aligned with commands, pasted from a spreadsheet after a look at the result, and repaired side by side. Lists continue, indent and number themselves, and an item takes everything in it along
- Find and replace with patterns shows every replacement first. There are several cursors, folding, an outline that moves sections, blocks with `/`, checks for links that lead nowhere, templates and a list of the documents in a folder
- Unsaved Markdown documents come back after a crash, with their undo steps. When another program changes a file, you compare both and can keep both
- **Markdown to PDF** is a tool of its own for .md, .markdown and .mdown files, with your pictures, notes, contents, formulas, sources, coloured code, settings under a name and a command for the command line
- Diagrams, charts and maps in Markdown are drawn on your computer: Mermaid, DOT and a part of PlantUML, charts from your numbers, and maps from your own shapes. A mistake is named with its line and column. Markdown Studio shows them while you write, has examples to start from, and saves one drawing as SVG, PNG or PDF
- Photos in Word documents and web pages made from Markdown lose their camera data, place and author. A chosen file that is no readable picture is named
- Letters that no font on the computer has are no longer copied and found in the PDF as other letters, and a drawing names them
- Markdown pages have templates for reports, technical documentation, README files, academic papers and plain pages, with cover, numbered contents, header, footer, own margins, turned sections and a safe part of your own style file. Wide tables turn their page, are divided with their first column repeated, or get smaller letters, and are never cut
- Markdown becomes Word documents, web pages, bundles with all files, pictures of pages and SVG drawings, in Markdown Studio, Convert, Batch and on the command line. What a format can't keep is said first
- Notes of a Markdown document stand at the foot of the page that mentions them, also when a table, a quote or a box does, or after the text when you choose so. Notes mentioned in tables of Word files, which were missing in the PDF, are there too
- What reaches over a margin in the print preview is named with its page and its line, and a click leads to either
- Batch takes the pictures, sources, data and style file that Markdown documents and saved web pages refer to
- Selected text of a Markdown document can be saved as a PNG or JPEG picture
- PDFs from Markdown hold their headings, lists, tables, links, notes and descriptions of pictures and drawings for screen readers, in the order of the document
- What the print preview shows is the finished file: the same bytes are saved and printed, and nothing is saved when something changed in between

**PDFs, Office files and recognition**

- Thai, Hindi, Bengali, Burmese and similar scripts are found and copied from new PDFs as they were written. Before, a letter could read as another syllable it stood in earlier
- Compress PDF shows what makes a file large, counts shared parts once, and says why a part keeps its size and which setting would change that
- Common size limits are one click away: 500 KB and 1, 2, 8, 10 and 25 MB, each as “at most” or “under”
- When a limit is out of reach, you see the smallest result tested and ways to go on
- Rebuilding pages as images first lists what this document would lose. The text can be recognised again in the new pages
- Black-and-white scans are packed as fax pictures. Pictures in print colours, 16 bits, Lab and indexed inks, and soft masks, get smaller too
- While you type, you are told when a paragraph runs over other content or has no room at the end of its page. The last lines can go on the next page, above a paragraph you choose or as the beginning of it, and both pages show the result before you apply it
- Cells, quotes and code taller than a page go on over the next pages in every document that becomes a PDF. Before, the words that had no room on the page were missing
- Letters a document never uses are taken out of its fonts when a size limit needs it, and with Email and Strong
- Undoing right after moving something with the arrow keys takes back that move, not the step before it
- Recognition reads print on grey boxes and marked lines, and notes that run up or down the edge of an upright page
- Numbers above a trillion in OpenDocument workbooks no longer print as 0. A print area that a formula works out is named instead of printing one cell
- Row lines of a table can be moved, added and removed like column lines, and you decide whether a part goes on with the table before it. A bank statement keeps its checked balances after such changes
- Charts in Word, Excel and PowerPoint files are drawn, also those of sheets that hold only a chart. What a result lost is named with its slide or sheet and read before saving

**Scanning and printing**

- Scans can be cleaned: turned upright, levelled, without dark edges and punch holes, with the first scan kept to compare. Profiles for ID cards in real size, receipts, photos and books, and guided backs for a scanner that reads one side
- A scan that breaks off after some pages says so. Before, it counted as complete
- Printing shows the printer's paper, trays, margins and state on Linux and macOS, keeps your own presets, fills a sheet without a white edge and guides printing the backs by hand

**Pictures**

- Animated AVIF pictures open with every frame, its time and its soft edges
- HDR pictures from AVIF, HEIC and PNG stay HDR in PNG and AVIF. In other formats they are brought down to an ordinary screen instead of looking grey, and this is said
- AVIF is written with 8 bits for 8-bit pictures and 10 bits for 16-bit and HDR pictures, with wide colours and the camera details you keep. TIFF keeps its colour profile
- Before saving you read what a format can't hold: fine colour steps, wide colours, soft edges, more than 256 colours, exact frame times or the print resolution
- Compare a picture with its finished file behind a divider, side by side at 100, 200 and 400 %, or as their difference. The pixels, soft edges and frame times of both files are measured and shown in numbers
- A size of your own can hold the format, size limit and photo details a website asks for. An ID photo of 600 × 600 pixels under 200 KB is one choice
- A size limit is used up to quality 100, and a JPG keeps every colour when that looks closer to the picture
- Subjects before a green or blue wall are cut out by its colour, with its light taken off. This works on animations and needs no model
- New backgrounds: a gradient, or the old background out of focus without a glow around the subject. Hair no longer brings a bright rim along
- Copy a finished picture, or its file, to the clipboard

**Video and sound**

- Videos and sound can be divided, joined and repaired, and parts can be removed. Stills, contact sheets, watermarks, subtitles, a second sound and a new background in place of a green screen are new
- Before converting you see which tracks are copied, converted or left out, and can try five seconds. HDR and uneven frame times are kept
- Sound has AIFF, album covers, fades, constant and variable bitrates, and a loudness that is measured first

**Files and jobs**

- Copy files safely: a folder, stick or card is copied and every copy is read back and compared before it counts. Moving is a separate choice and removes an original only after that. A drive that is unplugged or full stops the transfer, which goes on later, and a list of the files can be saved as CSV, JSON or Markdown. `quirehut-cli copy` does the same
- Jobs show speed and remaining time once they can be told, can be put in another order, and are paused in the middle of a file on Linux and macOS
- Batches and transfers that a crash interrupted are offered on Home, to finish the rest. On Windows they are offered too when a leftover process still keeps a file of the ended application open, and so are unsaved documents
- Automatic, Eco, Balanced and Performance decide how much works at once. Automatic looks at the battery and free memory
- Temporary files can go to a folder you choose, and too little space is said before the work begins
- Find a tool suggests what suits the open file before you type. Ctrl or ⌘ and J opens the jobs
- Work can go on without the window. The symbol beside the clock shows it, pauses, resumes and stops
- Typing the whole name of a tool finds that tool first

## 0.3.0 · QuireHut

- Updated the desktop interface and installer artwork to use QuireHut.
- The installer kept settings, history, recipes and unsaved work
- One line in the Mac's Terminal installs or updates it without a visit to System Settings
- Updated the [screenshots](docs/screenshots) to show the current interface in both themes and at 1024 × 640.
- Bank statements become one Excel sheet with a row for every entry. Days without a year, two-digit years, CR and DR marks and wrapped descriptions are understood, and the printed balances are used to check every amount
- History: the files you opened and saved, by day, to open again, show in their folder, remove or clear
- Word, Excel, PowerPoint, CSV, RTF, OpenDocument texts and spreadsheets, and web pages become PDFs without LibreOffice. Each result names what it left out, such as charts. Older .doc, .xls and .ppt files still need LibreOffice
- Video and sound can be converted without installing FFmpeg. HEVC videos can only be copied or have their sound taken out
- 60 recognition languages and the models that enlarge pictures come with the installers
- Archive copies are checked against the main PDF/A rules without another program

## 0.2.0

**Editing PDFs**

- A paragraph is typed where it stands, drawn by the same engine that saves it. Opening and closing it changes no byte
- Text keeps its lines unless you ask it to wrap. It can also be widened, tightened, made smaller, or its long words split
- Before a missing letter is written in another font, you see the replacement and decide. Fonts can be added from files
- Columns can be edited as one text. Arabic, Hebrew and other right-to-left text can be changed in place
- Text in a scan, and letters drawn as shapes, can be turned into real text. The old letters are taken out of the picture
- Find and replace shows every match, lets you choose, and says why one was skipped
- Align, distribute, snap, guides, groups, locks, exact positions, picture cropping, masks and gradients
- Unsaved changes return after a crash, and the original can be compared at any time

**Reading, pages and review**

- Replies, decisions, filters and exchange of comments with other programs
- Comparing side by side or laid over each other, with a tolerance, ignored areas and reports
- Printing that keeps letters as letters, with a preview, several pages on a sheet, booklets and posters
- Nested bookmarks, linked contents pages, named places, layers, page boxes, margins for binding and picture watermarks
- Splitting shows its files before anything is written
- Reading structure can be added to a document and corrected

**Recognising text**

- The installers contain the recognition engine and English. 128 languages and 37 writing systems can be added from files, checked and tried without a connection
- Scans below typed text are read, and recognised words can be found in every script
- Uncertain words can be checked and missed ones added before saving. Results can also be JSON, Markdown, a web page or Word

**Forms, signatures and sharing**

- Every kind of field can be made, with suggested places, tab order, sums and checks
- One form per row of an Excel file, with doubles, gaps and refused values named first
- Clean before sharing shows what a file carries, removes what you choose and says what stays
- Redaction by pattern, repeated area and whole page, with a searchable copy made from the finished pictures
- Signatures: allowed changes, trust, revocation lists and time stamps, judged from files you add

**Translation, questions and enlarging**

- Translating PDF, text and Markdown on this computer in 111 directions, with models you add. Doubtful sentences are named with their page
- Ask a document quotes the passages that share most with a question
- Enlarging and cleaning pictures with a model you add
- All of them are added from files, checked and tried under Settings. See [docs/models.md](docs/models.md)

**Office files and scanners**

- PDF to Word keeps lists, tables, merged cells and links, or places every line where it was printed
- Tables can be marked by hand, their columns moved, and doubtful cells and totals are named before an Excel file is made
- PDF to PowerPoint keeps text, shapes and pictures apart
- Sheets, cells, repeated rows, notes and hidden slides can be chosen for PDF
- Saved web pages take along the files you choose
- Scanning from a device on Linux, with feeder and both sides

**Many files and requirements**

- Prepare for upload: written requirements, checked one by one on the saved file
- Typed requests such as “extract pages 5-12”, shown as steps before anything runs
- Batch preview, neutral names, exceptions for single files and one ZIP file
- Command line: folders, `--recursive`, `--zip`, `prepare`, `recognise` and `languages`
- Large tasks wait until enough memory is free
- Fixed limits on files, pages and cells were removed. The remaining ones are listed in [docs/limits.md](docs/limits.md)

**Pictures, video and installers**

- Curves, colour picker, pixel grid, picture marks, saved sizes and guides for faces
- Backgrounds: a brush to correct the edge, and another picture behind
- AVIF opens everywhere, HEIC with the codec of the system. Pages of TIFF files and finished pictures of Photoshop files
- Names from the capture date. A quality or resolution you set is never undercut to reach a size
- Smaller PDFs and pictures at the same limit, and rebuilding of pages where that is chosen
- Converting, trimming and cropping of video and sound, where FFmpeg is installed
- Queue with an order that can be changed. Installers with pictures of their own, and a setup window for Linux

**Fixed**

- A PDF that is compressed and then protected keeps below its size limit
- Arabic and Hebrew paragraphs keep their direction in PDF to Word
- A full disk is named when a ZIP file can't be finished

## 0.1.0

First public version.

- PDF reading, search, facing pages, full screen, printing and bookmarks
- Rewriting of original paragraphs with their own fonts, arranging of text, pictures and shapes, new content, comments, forms, form data exchange and verified redaction
- Page organisation, splitting, merging, imposition, stamps, compression, repair, protection, certificate signatures, comparison and PDF/A
- Picture resizing, exact size limits, cropping, colour, shapes, text, hiding, background removal and page scanning
- Conversion between PDF, Office, web, text and picture formats, with offline text recognition
- Batches, recipes, folder rules and a command line
