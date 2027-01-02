# QuireHut help

QuireHut is one free app for everyday files. It keeps three promises:

1. **Works offline by default.** Tools work without the internet unless connecting is their purpose. Nothing connects until you ask or turn it on.
2. **Originals stay safe.** Results are saved as a copy unless you choose Replace.
3. **Honest about limits.** QuireHut tells you what it can’t do and what a result could not keep.

See [what connects and when](privacy.md) and [what QuireHut can’t do yet](limitations.md).

This manual can be ahead of your version. If a tool is missing, compare your version with [What’s new](whats-new.md).

**Looking for a shorter guide?** Start with a focused module guide: [PDF Studio](guides/pdfs.md) · [Spreadsheet Studio](guides/spreadsheets.md) · [Document Studio](guides/documents.md) · [Notes & Reminders](guides/notes.md) · [Pictures, scans & OCR](guides/images-scans.md) · [Markdown Studio](guides/markdown.md) · [Video, audio & capture](guides/media-capture.md) · [Computer Care](guides/computer-care.md) · [Files & batches](guides/files-automation.md)

**Jump inside this manual:** [Edit a PDF](#edit-a-pdf) · [Redact a PDF](#redact-a-pdf) · [Compress a PDF](#compress-a-pdf) · [Scans](#recognise-text-in-scans) · [Bank statements](#bank-statements-to-excel) · [Markdown](#markdown-studio) · [Pictures](#compress-a-picture) · [Video and sound](#convert-video-or-extract-audio) · [Print](#print) · [Many files](#many-files) · [Problems](#when-something-is-missing)

## Start

On **Home**, choose **Open files…**, drop a file on the window or press **Ctrl+O** (**⌘O** on Mac). Search for a task such as “smaller” or “PDF to Word”. Press **Ctrl+K** (**⌘K** on Mac) to find a tool from another tab. Type “Word studio” to find **Document Studio**.

Right-click a supported file in your file manager and choose **Open with → QuireHut**. On Mac, you can also Control-click in Finder. If QuireHut is already your default for that kind of file, double-click it. If QuireHut is missing from the menu, use **Open files…**.

PDFs open in **PDF Studio**. Pictures open in separate tabs. Markdown files open in **Markdown Studio** (drop a picture on the open note or Markdown source to insert it). CSV, TSV, XLSX, XLSM and ODS files open in [Spreadsheet Studio](#data-studio). Word files, presentations, web pages and plain text open in [Document Studio](#document-studio). Search for **Word to PDF** or **Excel to PDF** to convert directly. Video and audio files go to their conversion tools so you can review settings before starting. Opening more than five files offers **Batch** or opening all.

Check the suggested tool, file, format and size before running. If a word was missed or the results are unexpected, search by tool name or browse **All tools**. For a visible signature, search for “add my signature”. For a digital signature with a certificate, choose **Sign with a certificate**. You can fill existing fields in **Fill & Sign**.

When you leave an open document for Home, check its name or choose **Choose another**. Finish pending edits before sending a PDF to another tool. If the source changes, open the tool again from the document. Save a copy of an edited picture before using it elsewhere. If another program replaces the saved file, open the new file yourself to review it. For a scan or several pictures saved as one PDF, choose **Compress PDF** in the result. Save any copies you want to keep.

Check the list of files left out before you start. A result can have both saved files and unfinished work. Resolve the file problems before retrying. On Home, choose **Keep** to cancel discarding changes or forgetting an interrupted job.

The sidebar is **Home**, **All tools** and **History**, with **Settings** at the bottom. While work is going on or waiting, **Running** and a number appear above **Settings**. Shortcuts you pin sit under **Pinned**. The button beside the name collapses the sidebar to icons. Unpinning only removes the shortcut. **All tools** still lists every operation. Choose a group beside the list to see only its tools, with a short description of each. An open PDF or picture stays in its tab when the next action fits it.

![QuireHut home and tool shortcuts](screenshots/home-light.webp)

Try **bank statement** in search to reach **PDF to Excel**. For **remove duplicates**, start in **Spreadsheet Studio**. With history on, you can reopen recent CSV and Excel files there. A tool tab shows the file name or the number of files.

### Save and find a copy

- In **PDF Studio**, choose **Save copy**. For a picture, choose **Save a copy**. Pick a folder and a new filename. **Undo** changes the open work. It leaves copies already saved on disk alone.
- **Conversion tools** show a result before you save it. Read warnings and choose **Save as…** for a single result or the button showing the number of files for several. Keep the tab open until saving finishes.
- **After saving**, use the folder icon (**Show in folder**) beside a saved result when available. Otherwise, check the folder you chose or look in **History** if enabled.

When a result offers **Next steps**, choose where to take it. For example, after **PDF to Excel**, choose **Open in Spreadsheet Studio** to review the table or **Compare** to pick a second table. **Back** returns to the earlier tab. Leave it open until you have saved any results you want to keep.

See [keyboard shortcuts](shortcuts.md) and [what stays on disk](privacy.md#what-can-remain-on-disk).

## Compress a PDF

Choose **Compress** above an open PDF, or search for **Compress PDF** and open a file. **What makes it large** lists pictures, scans, fonts and other parts with their size. A part used on several pages counts once. Each large part says whether it gets smaller, or which setting would change that.

After compression, move the divider or choose **Side by side**. Choose **200%** to inspect small print and pictures on the same page. The preview starts on the page with the largest estimated saving when that information is available. Check other pages too.

Choose **Smaller file** for a smaller copy. For a set size, choose **Size limit**, pick a common size or type your own, then choose **At most** or **Under**. See [how to compress a PDF to 500 KB](guides/pdfs.md#compress-a-pdf-to-500-kb). The clearest result that fits is kept. If none fits, **What you can do** offers the smallest size that was tested and other ways.

**Rebuild as page images** turns every page into a picture. It lists what your document would lose and starts only after you agree. **Recognise text in the new pages** makes them searchable again.

## Let a paragraph go on the next page

Under **Edit → Type**, a note above the paragraph says when lines have no room at the end of the page. Choose **Continue on page…**, then the place: above a paragraph, or joined with the one that carries on the sentence. Both pages show the result before you press Apply. Nothing goes to the next page unless you choose it.

## Compress a picture

Choosing **Lossless** for WebP clears any size limit. A saved size with format settings remembers this choice. Changing the output format clears the previous limit.

**Use these settings on many images** starts from the originals. Covered, blurred and pixelated areas are visible again in the batch. Cancel and save each picture separately if those areas must stay hidden.

To compress a picture without cropping, start with a JPG, PNG or WebP picture.

1. Open **Compress image**, add the picture and choose a **Format** the recipient accepts.
2. Select **Size limit** and enter the **Largest file allowed**. For a limit below 200 KB, choose **Under** and enter 200 KB. The result then stays just below 200 KB.
3. Compare the preview with the original. Check the measured size and choose **Save a copy**.

If the image loses too much detail, check whether you can [resize the picture](guides/images-scans.md#resize-an-image) before compressing it.

![A divider compares the original portrait and the smaller JPG in Compress image](screenshots/compress.webp)

**Divider**, **Side by side** and **Difference** show both pictures at the same spot, at 100, 200 or 400 %. Difference is black where nothing changed; 8× and 32× make small changes visible. The line below says how many pixels differ and by how much, measured in the two files. In the picture editor, **Compare** does the same with your edited picture before and after it is packed into its format.

In the picture editor, open **History** beside Undo. Choose a named step to return to those settings. You can move forward again until you make a new edit.

## A picture for a website that sets rules

1. Open **Resize image** and choose a ready-made size, such as the ID photo of 600 × 600 pixels under 200 KB, or enter your own.
2. Choose the limit and what happens to the photo details under **Export**. The place where a photo was taken is removed unless you keep everything.
3. **Save … for later** keeps the size under a name, with its format, limit and details if you like.

## Change the background of a picture

Under **Background**, **Remove the background** finds the subject with a model on this computer. For a subject before an evenly lit green or blue wall, choose **Remove a green or blue wall**; it also works on animations. Then choose nothing, a colour, a gradient, the old background out of focus, or another picture. The brush brings parts back or takes them away. **Clean soft edges** takes the old background out of hair.

**Copy picture** puts the pixels on the clipboard, **Copy file** the finished file. Copy the file again if you close QuireHut before pasting something you have not saved.

## Capture and record

Search for **Capture and record**. Try *screenshot*, *screen recorder*, *scrolling screenshot* or *eyedropper*. [Check recording support on your system](#capture) before you start.

- **Screenshot:** Choose **Area**, **Window** or **Display**, set an optional delay (3, 5 or 10 seconds), and pick PNG, JPEG or WebP. On macOS, QuireHut hides briefly and lets you select directly over other apps, with optional pointer and window shadow. **Guided scrolling capture** stitches frames you scroll yourself while skipping sticky headers and unchanged frames. It says when it can't tell where a part belongs.
- **Screen overlay (Mac):** **Capture → Capture area** and **Capture screen** show a still picture of the screen. Drag an area, adjust its edges or type a size, then press **Enter**. **Escape** cancels, **Space** takes the whole screen and **Colour** copies a colour. If the overlay can't open, the system picker opens and QuireHut says why. On Windows and Linux the overlay is off and hasn't been tested. You can turn it on or off in **Settings → Capture**.
- **Small card:** After a picture from the overlay, a card offers **Copy**, **Save**, **Mark**, **Pin**, **Text** and **Discard**. It closes by itself and the picture stays in the library.
- **Mark, frame and cover:** Choose a picture in the library, then **Mark**, **Frame** or **Cover private data**. Covering opens **Mark**, where you choose **Hide** and draw over each detail. QuireHut does not look for private details. The original stays in your library until you choose **Remove hidden parts for good**.
- **Find a capture:** Add a title, tags or a star, then use the search field. **View → Search text in pictures** also searches the words in pictures. It is off until you turn it on.
- **Record video:** Pick a preset (**Everyday**, **Tutorial**, **Smooth demo**, **Vertical** or **Square**), turn on the microphone or computer sound where your system supports it, and optionally set a countdown or timed stop. While recording, use the persistent status bar, the floating always-on-top recording bar or the **Capture** menu to **Pause**, **Resume**, **Mute mic**, **Add bookmark** or **Stop**. Choose Stop to keep the take, then check playback and save a copy.
- **Inspect & annotate:** Open or paste any picture to **Copy image**, **Save**, **Annotate or redact** (irreversible redaction in Picture Studio), **Crop**, sample **Colour** values (HEX, RGB, HSL), **Measure** distances in pixels, cut or copy an **Area**, or **Read the text** with text recognition on this computer.
- **Recent captures & recovery:** Repeated screenshots and recordings stay independent in the **Recent captures** tray with their own status (**Unsaved**, **Saved**, **Recoverable** or **Incomplete**). When **Keep unfinished work** is on, reopen unsaved takes here after a restart. When it is off, new takes use the temporary working folder and cannot be recovered after closing. Changing the setting leaves earlier takes where they started. Use **Discard** to remove a local capture without deleting an exported file.

![Captures of a made-up garden shop with one picture chosen](screenshots/capture.webp)

To capture from another program, choose keys in **Settings → Shortcuts → In every program**.

## Convert video or extract audio

Open **All tools → Video Tools → Convert and compress video** or **All tools → Audio Tools → Convert and extract audio**. Choose a file, output format and any trim settings. Nothing else needs to be installed. To save the soundtrack, select a video in the audio tool.

- **Keep a link to the original.** Choose **Send to** above the preview to link the selected file to a note or reminder. If you have several files open, check the name in the list first.
- **See what happens first.** Below the settings, every track is listed as copied, converted or left out. **Try 5 seconds** makes a short sample and estimates the size.
- **Cut.** Drag **Start** and **End**, or type a time such as `1:05.5`. **Remove this range** takes the marked range out, and you can mark the next one.
- **If the player stays empty**, choose **Prepare a preview**. It makes a small copy for looking only. The result always comes from the original.
- **Quick choices.** Pick a choice such as **Cut** or **Smaller for sending** to set the common options at once without losing your chosen range. **Cut** moves focus to the start slider.
- **Subtitles.** Edit subtitle lines and choose size, place and box style before burning them into a video.
- **While you save**, the preview of the result closes. You can play it again after you save or cancel.
- **Email and messaging** are choices under **Quality**. Change their size and height to what your service allows; the values are kept.

More tools are under **All tools → Video Tools** and **Audio Tools**:

| To | Open |
| --- | --- |
| Divide a file by length, size, chapters, silence or times | Split video, Split audio |
| Put clips or songs together | Join videos, Join audio |
| Add music or speech | Add sound to a video |
| Draw, add, move or save subtitles | Subtitles |
| Save stills or a contact sheet | Pictures from a video |
| Lay a text or logo over a video | Watermark video |
| Put a picture or video behind a person in front of a green wall | Replace a green screen |
| Save what is left of a damaged file | Repair video or audio |

**Original** is quick and keeps the full quality, but a cut can begin slightly before the time you chose. The other choices cut exactly.

**Add sound to a video** keeps the picture as it is when the format you choose allows it. A different size, quality or picture setting makes the video again, which takes longer. **Original** can't be used here, because the new sound has to be written.

## QuireHut Computer Care

Open **Computer Care** from Home. Searching for the old name still finds the same tool. Pins, saved readings and Recovery records use the same local storage. Icons move briefly as you open rooms and details. Reduce motion in Settings or on your computer to keep them still. You can start without a document. Choose an icon on the left for an answer about one area. For more choices, open the list of tools below the answer. **Ask Care** understands short questions such as “My laptop is full”. It opens the relevant screen on this computer and never changes your files.

### Run a Care Check

1. Choose **Check this computer**. **Stop** ends the check. Expand **Not fully checked** to see what was missed. Open the review to see which places were empty, in use, blocked or only partly checked.
2. Under **Check again**, you can recheck **App caches**, **Browser caches** or **Build folders and installers** separately. If an app is in use, save your work and close it first. Where offered, **Quit app** asks it to close. Answer any prompts in its window. Choose files again in the refreshed group. Other groups keep your choices. Reopen the app yourself after cleanup.
3. Only recognised caches that apps can rebuild can start selected. Browser caches, package downloads and personal files are yours to choose. In **Individual files**, **Select shown** and **Clear shown** affect only the current page. **Always leave this** protects a source in future reviews. Manage exceptions in **Ignore list**.
4. Add choices from **Clean up**, **Space**, **Apps** and **Privacy**. Check what will rebuild, what may need another download, which copy stays and what goes to **Recovery** or the Trash. Confirm the move once. **Stop** ends it before the next file. Changed files stay in place. Removing an app always has a separate confirmation.
5. Compare what’s held in **Recovery** with the free space measured before and after. Moving files there frees no space. Check what went to the Trash, what was skipped and what couldn’t be verified. Choose **Undo move** for one held group or **Undo all moves** for several.

**If a package tool is running**, wait for it to finish. If only Node, Python or Java is open, QuireHut can’t tell whether it is installing something. Look first, then choose **Nothing is installing**, or leave these caches. QuireHut asks again if another such program starts.

**To free space**, choose **Permanently delete…** beside a result. Check the list of eligible caches from that move. Type **DELETE** if asked, for example for package downloads. Choose **Delete permanently** only if you won’t need to undo the move. For held copies, app leftovers and project builds, choose **Move to Trash** (or **Move to Recycle Bin** on Windows). Empty it yourself when ready. Compare the free space readings afterwards. Other work can affect the result.

**Stop** cannot bring back files already deleted. Open **Recovery** to check what remains. If deletion stops partway through a packed browser cache, QuireHut leaves the remaining files alone. It can’t restore an incomplete cache or count it as fully deleted.

**Recovery → Open Recovery** shows your available groups. Choose **Restore all verified files…** to review several together, or turn on **Auto-release held caches** (7 or 30 days) to automatically free expired caches that rebuild themselves. It covers only what you move while it is on, after the number of days shown at that moment. Older groups wait for you. This happens in the background while QuireHut is open, also when all checks are off, once your clock has run steadily for 15 minutes. Opening Recovery deletes nothing. It says how many caches were released since you opened QuireHut. If the system does not accept an item for Trash, for example because the Recycle Bin is off, it stays in Recovery. Close the apps and stop any builds first. Files that cannot safely return stay in Recovery. **Changes this session** keeps recent outcomes in this window. Clearing that list leaves your files and undo records alone.

**History** in the results or **Recovery** can remember dates and totals on this computer. Saving starts only when you turn it on. Clear saved readings there. The folder readings you save under **Space** are separate.

Open **Clean up** for grouped results. **Detailed** shows individual choices. For more options, open **All Clean up tools**. Choose **Guide me** for suggestions or **Quick scan** for counts of caches, apps, startup items and background entries. Some locations may be unavailable. A count of installed apps cannot tell you how many are running.

Choose **Device info** to check the macOS version, Windows build or Linux kernel release, CPU model, uptime, memory, temporary drive and power source. On laptops, you may also see charge, condition, cycle count and the percentage of original capacity the battery can still hold. A full charge can be 100% even when the battery holds less than it used to. Readings depend on the hardware and operating system. Allow a moment for two readings to measure CPU load. Choose **Refresh device info** for another sample. The processor count reflects what QuireHut can use. The architecture describes the running app and can differ from the physical chip under emulation.

### Review downloads, projects and Trash

- Choose **Developer & AI tools** to see selected model, editor, chat and download sizes. A model may be the only copy. Use the owning app to manage it. Conversations, sign-ins and local models stay outside the cleanup selection.
- Choose **One project** to check a folder you select. Keep **Include subfolders** on for sizes. In **Projects at rest**, review selected Python or Rust build files. Stop builds and close the editor first. Choose only the files you want to move. A future build can take longer. From Recovery, you can restore these files or move them to Trash to reclaim space once you empty Trash. Check other build and dependency folders in the project’s own tools.
- **Review Trash** estimates what is already in your system bin. On Mac, the size check needs your choice to include protected app data. You can always open Trash directly. Use the system window to review or restore files. QuireHut never empties it.

### Choose what Computer Care can check

Open **Privacy → Permissions**. Select a row to see which tools use it, what they look at and how to continue without it. Open **How does it work?** for instructions for your system. You can still check free space, processor activity and device details without including personal folders.

1. In **Space**, choose **Look at my folders** to include names and sizes in your home folder and look for apps in recognised locations on connected drives. Choose **Not now** to keep the smaller check. Change this choice in **Always leave**. To work with one location, use **Another drive or folder** and pick it yourself.
2. On a Mac, **Your folders** and **Protected app data** have separate controls in **Permissions**. Select **Review access**, then **Continue** or **Not now**. Your Mac may ask about Desktop, Documents and Downloads separately. Only enable protected checks if you want to measure locations such as Mail and Messages. Full Disk Access is a broad system permission. If your Mac offers folder selection, choose only what you need.
3. **Allowed** describes the last check. **Partly allowed** can mean that one folder opened and another did not. A missing folder gives no proof of denial. Choose **Open settings** to review access and return to check again. If your Mac asks to restart QuireHut, finish your jobs and save your work first.
4. **Stop checking** switches off the selected checks in Computer Care. Turning off folder or protected app data access cancels all pending move choices. Independent readings such as free space remain. Use your Mac’s privacy settings to revoke system access. After a change or an update, use **Check again** to verify access. Permission to look never confirms a cleanup.

On Windows, try another destination if Controlled folder access blocks a save. Keep protection on. On Linux, open the drive in your files app first. If your organisation controls a setting, ask your administrator before changing it.

### Understand hidden space

Open **Space** and let the map finish measuring. A second reading can replace the first. Choose a measured area for its details. Select **Not identified** to see what the check missed. **Hidden space** groups items that are easy to miss, including app data, downloads for development tools, phone backups and virtual disks. These amounts already contribute to the map. **Not identified** is the remaining gap when the readings can be compared. It can include other accounts, snapshots and places that could not be checked. On a Mac, a second estimate can include space your system might release later. Only the free amount is available now.

After a Care Check, **Review caches** or **Review package downloads** opens just the matching groups. Opening the review keeps your choices. Choose **Show all groups** to see the rest. The size of files you can review may differ from the space they take on disk. Don’t add it to the map total.

| Choice | What to do |
| --- | --- |
| **Safe to clear** | Review matching older compiled scripts for VS Code or VSCodium. The editor can rebuild them. Confirm the move separately. |
| **Your choice** | Check what you might lose, especially backups, downloads and build files. |
| **Clear it in its app** | Use the app that manages the data. A large folder may contain something unique. |
| **Leave it to your Mac** or **Leave it to your computer** | Let the operating system manage these files. |

Choose a place to see what it holds, the effect of removing it and whether it comes back. For phone backups and Xcode support files, **Compare by device** marks the ones that have a newer one for the same device. It covers phone backups on Mac and Windows, and Xcode support files on a Mac. It removes nothing. Delete an older one in the app that made it. A size alone never selects a file. For a goal, choose **10 GB**, **20 GB**, **50 GB** or **Other**. **Select caches for goal** suggests eligible groups when available. Check the selection before choosing **Review**. A goal can exceed the available selection.

### Find copies and see what grew

In **Space → Details** on Windows, open Storage settings to review system files. Leave installer, memory and sleep files to Windows. Removing a previous Windows installation takes away the option to go back. On Linux, you may see Flatpak runtimes, Snap packages, logs and package downloads. Expand **Check with your system** to copy read-only checks for the areas found. QuireHut never runs them. On a Mac, check sound libraries, phone backups and app data in their owning apps.

Choose a block in the Space Map to see what’s inside, or choose **Browse folders** below the map to drill down into any folder in your home directory without picking a folder again. **Show in folder** opens your file manager. **Always leave** keeps an item out of every cleanup, together with everything in it. A folder that holds such an item stays too. **Stop** ends a long count. **Move to Trash** appears only for items inside your Desktop, Documents, Downloads, Pictures, Movies, Videos or Music folder and asks first. It does not work for a folder that holds a photo, film or music library or a cloud folder, or when Desktop and Documents belong to iCloud Drive. Moving something there would also remove it from your other devices. If you turn on **Remember map**, Space opens with your last saved map immediately and shows its date while it measures again. Turn this off in **Always leave**, or turn off folder access, to delete the saved map at once. On a Mac, choose **Local snapshots** to list local Time Machine snapshots. **Ask macOS to thin snapshots** asks macOS to free about 10 GB after a confirmation. macOS decides which ones to delete, and it can be more or less. You cannot get those back. Open **Details** below the map for full names and exact sizes. Choose **This computer** to go back from a folder.

Open **All tools** beside the Space Map for more choices. For a one-folder check, start with the folder picker below the map.

1. For a closer look, choose **Another drive or folder**. Subfolders are included at first. Open a folder and use the trail above the map to go back. Filter by type, minimum size, old installers, downloads or projects. For a longer check, pause and resume within five minutes. **Protect as reference** keeps the chosen folder and its subfolders out of cleanup until you change or clear the folder or close the tab. Use the back button to open another task. In **Track folder size**, choose **Save comparison point** to keep the current sizes in this tab. Choose **Refresh reading** later to see what changed. **Save totals** keeps a dated reading after you quit. Readings omit folder names, so keep track of which folder you checked.
2. Open **Find copies & similar photos**. Choose **Check allowed folders** to scan your personal folders without picking one, or choose **Compare file contents** for a single folder. Large files are filtered by a quick start-and-end check before full content comparison, and each exact group suggests which copy to keep and why. Turn on **Also look for similar photos and videos** to compare JPEG, PNG, WebP and HEIC pictures (including resized and rotated copies) as well as videos by five pictures from each. Small previews start blurred, and similar media are never preselected. Compare similar pictures side by side or with the slider. **Zoom both** shows the same part of each picture. Zooming a preview can miss fine detail, so check the originals. **Same shapes** means that a picture was turned, resized or recoloured.
3. Choose **Compare with an archive** and pick a second folder. Review differences in top-level names and sizes. For a closer check, choose the archive folder again to compare contents. Review any unchecked files. A match does not prove a backup is complete.
4. For an eligible exact match, choose **Keep** beside the copy you need, then **Move** beside each extra copy. Repeat for each group you want to include. Changing the search clears selected extras. **Review copies** adds your choices to the shared review. Confirm within five minutes or compare again. Other apps may still need a file in its current location. Similar photos are for comparison only.
5. A large library is compared in parts, the largest files first. **Compare the next part** goes on with the smaller files and replaces the list, so finish with the part you see first. Similar photos are compared with others in the same part.

You can also open **Check copies** under **Clean up** to pick a separate set of files. To take files to another computer, use **Copy files safely**. Check the results on the other drive before deciding what to do with the originals.

### Tidy Downloads

In **Space → All tools → Tidy Downloads**, choose files in Downloads. Tick the ones you want and choose **Review selection**. Check the destination beside each name. Confirm to move them into folders by kind. You can undo the move immediately or use **Recovery → Open Recovery → Review Downloads moves** later. Choose the files to return and review the names. Empty folders can remain.

In **Space → All tools**, choose **Shrink instead of delete** to open compatible files in a tool that can save a smaller copy. Tick files from one folder and choose **Make smaller**. If the check can verify the selection, choose the containing folder once. Otherwise the picker asks for the files again. If they changed or the selection expired, refresh the map and select them again. Use **Compare two previews** or **Compare two file sizes**, then check your saved copy against the original. To copy to another drive or computer, select the files and a destination. Review the result. The originals stay in place.

### Check a busy file or a backup

In **Speed → What is using this?**, choose a file or a folder on a drive. Check the named apps before closing anything. Other apps may still be using it. On Windows the drive list shows only apps running from that drive.

In **Fix it**, open the backup check. Look for a date and the name of the tool that recorded it. A snapshot can be on the same drive. Check that you can restore a file before relying on it.

In **Privacy**, review private names in a folder. You can separately choose a PDF to check its text, or check a photo or PDF for hidden details before sharing. Read the file yourself too. Scans and pictures can hide text from the check.

### Move files and undo a move

**Check this computer** also looks for old caches and logs of common apps. A cache of an open app stays in place, so close the app and check again to include it. With access to your folders, the group **Build folders and installers** shows build folders of projects you have not touched for 30 days and old installers in Downloads. Nothing in this group is chosen for you. While Cargo, npm, Gradle or another build tool runs, build folders are left out. If only Node, Python or Java is open, look whether something is building, then choose **Nothing is building or installing**, or leave the folders. Choose **Clean**, then **Move to Trash**. The next build of that project takes longer.

**Check caches** looks for older downloads. On Linux, thumbnails stay protected unless **Look at my folders** is on and QuireHut can match the original in your home folder. It checks file details without reading the original’s contents. Narrow the results by age or source. Leave **Keep package downloads for offline use** on if you may need them later. You can also protect a source or browser profile for this review. For browser files, quit your browsers and choose **Privacy → Clean browser cache → Check browser cache**. Keep anything you need offline. The app or browser may have to download it again.

1. Select the items, choose **Preview move…** and check the names. Close any apps using the caches. Confirm **Move to Recovery** only when ready.
2. Check the result for each item. **Recovery uses the same drive. Moving files there frees no space.**
3. Choose **Undo move…**, or return to **Recovery → Open Recovery** after a restart. Expand a group and choose **Restore file** for one item or **Restore…** for the batch. If another file has taken a name, the held file stays in Recovery.

Only standard and browser cache batches offer **Review deletion…**. Type **DELETE** if asked, for example for package downloads, logs or temporary files. Permanent deletion cannot be undone. The result shows the change in free space when available. Other work may change the reading. For extra copies, app leftovers and project builds, Recovery lets you restore files or send them to your system Trash so emptying Trash frees the space.

### Review an app before removing it

In **Apps**, use **Watch an installation** to compare readings before and after installing something. You can watch for changes while the screen stays open. Other changes can appear too. To try going without a login item of your own, open **Behind the scenes → Your login items** and choose **Turn off**. It applies the next time you sign in. **Turn on** lets it start again. On Windows and Linux, do that before you close the list to put the entry back exactly. Security, backup and sync tools ask you to confirm. For all other items, use the system controls.

Choose an app to explore **Overview**, **Files**, **Startup** and **Remove**. Look for its source, publisher, reported size and last use when available. Check what a startup entry might affect before opening system controls. A second installation or a helper may explain why an entry reappeared. **Behind the scenes** explains helpers, older versions and other findings. Open **More to check** for guidance. The findings are for information. They cannot turn off background services of the system.

In **Apps → Compare apps**, select up to eight apps to check for shared helpers or data. Check running names for signs of activity. Matching names are clues. They cannot prove who owns a file or which app is running.

1. Open **Apps → Your apps**. Select the app, open **Remove** and choose **Review uninstall**. Check the name, installation scope and method. Save your work, back up data you need and quit the app and its helpers.
2. For direct removal, check the impact and tick the confirmation. Confirm **Move to Trash** on a Mac. Windows Installer, an app’s own uninstaller and Flatpak also require the exact app name. Confirm within five minutes. When direct removal is unavailable, choose **Show in Finder** or **Show app folder** if offered. Otherwise use **Open app manager** or **Continue manually** and follow your operating system or publisher’s instructions. Keep the same review open.
3. Finish any installer prompts. Choose **Verify removal** in that review before changing the selection. If the result is uncertain, check the system’s app list before trying again. A request can still be in progress.

| Platform | What the removal request does |
| --- | --- |
| macOS | **Move to Trash** sends an eligible app bundle you own to Trash. To restore it, look for **Put Back** in Finder before emptying Trash. An App Store app, or one your account does not own, is shown in Finder. Remove it there. |
| Windows | **Open Windows Installer** starts the installer for an eligible MSI product. Check its prompts carefully, especially for a shared installation. **Start its uninstaller** starts the app’s own uninstaller. Check the name, publisher and program first. If it needs an administrator or a check fails, Installed apps opens. |
| Linux | **Uninstall Flatpak** requests removal of a single Flatpak for your account. It keeps local package objects and leaves app data in place. For other packages, use your software manager. Deleting a launcher only removes the shortcut. |

**Remove several apps.** On a Mac or with personal Flatpaks, choose **Remove several**, pick up to 16 apps and choose **Check**. Confirm once. Each app gets its own result. Apps that need their own steps are named, so you can remove them on their own page.

**Other files of an app.** Allow protected app data under **Privacy** first. After **Verify removal** finds that the app is gone, choose **Review its other files**. Caches and logs are selected. Settings, data and sign-ins are your choice. Folders that several apps can share stay and are listed. If another copy of the app is still on this computer, nothing is offered, because both use the same files. **At least** means that a folder was only partly measured. Everything goes to Trash.

**Reset app** does the same for an app you keep. Close it first. It works only if you have a single copy of the app. You may lose its settings and have to sign in again. Restore the files from Trash to undo this.

**Files without an app.** Open **Apps → Behind the scenes → Files without an app**. Nothing is selected. If one of your apps could not be read, everything is marked **Not sure** and nothing can be moved. Names that many apps share are always **Not sure**. If your Mac still knows an app on a drive that is not connected, its files are **Not sure** too. It doesn’t always remember one, so connect your drives first. These choices are not offered on Windows.

**Recovery cannot reinstall an app.** You may need the original installer or software manager. Removal can affect shared helpers, file associations and other accounts.

If the reviewed app is absent from the checked locations, **Check leftovers** may appear. Supported cache layouts include Visual Studio Code, VS Code Insiders, VSCodium, Cursor, Windsurf, Discord, Slack and Obsidian. A verified Flatpak installed for your account may also qualify. Close any remaining background tools. Review the files and use [Preview move and undo](#move-files-and-undo-a-move). Only eligible cache records at least 30 days old can move. A matching folder name alone never qualifies.

### Check startup and privacy

- Choose **See my apps** in **Apps**. Search and sort the list. **At least** means the check missed part of a location. Built-in apps are listed separately. Apps discovered on connected drives are for reference only. Open **Detailed** for coverage. A login trial can leave a reminder here after restarting. The reminder keeps no app name.
- In **Apps**, choose **What opens at login?** or **Background apps**. These lists show entries that may start automatically. They cannot tell you what is running now. Open the system controls or folders to make changes. On Linux, these shortcuts open the file manager. Choose **Check for changes** to compare the last two readings.
- In **Privacy → Check before sharing**, drop a photo or PDF or choose **Check a file**. Review the hidden details found in a local PDF or photo. Choose **Prepare a clean copy** and pick the original again. Review what the cleaning tool will remove and save a new copy. Return to **Check before sharing** and use **Compare another copy** to check an export of the same kind. Keep signed originals. Also review what is visible on each page or in the picture.
- Not every saved copy loses its hidden details. Picture exports ask what happens to the photo details, and they keep out where a photo was taken unless you keep everything. A video or audio conversion has a choice about the original details too. Documents are different: an edited PDF keeps the names and dates stored in it, a PDF turned into Word or Excel keeps the details of the original document, and a file QuireHut writes itself, such as a Word copy of notes, carries no author name. The cleaning tool works on photos and PDFs only. QuireHut does not yet strip details from every export, so read the saved copy before you share it.
- In **Privacy → Clear the recent list**, choose **Review recent list** when history is on. Check the count before clearing the list. The tabs of your last day are cleared with it. Your files stay in place. Use **Undo clear** before quitting. In **Review local records**, **Keep this reading** lets you compare settings and counts after a refresh.
- The private document check looks for clues in names in a folder you choose. Read the files yourself before sharing.
- **Review a site reset** compares your choices with the options your browser shows. Save drafts first. If the browser would affect other accounts or devices, leave the data in place.

### Check a busy queue or a large job

Open **Speed** for a short observation. The ten busiest groups are only part of the measured programs. A sustained warning needs several readings. In **Speed**, open **Just now** to compare recent samples. In **Running apps**, compare processor and memory use. Take another reading to see what changed. Apps with the same name can appear together. A short check can miss a spike.

In **Speed → See what’s busy**, choose **Start checking**, then **It was slow just now** when it happens, to compare processor use and active workers before and after a delay. The timeline compares processor use, available memory, free space on the temporary drive and power when measured. The processor chart needs two readings. Choose **Keep for comparison** to compare another run. Choose **Free unused previews** to release idle previews. Files load again when you return to them. Open **Adjust job speed** to preview a change before choosing **Save speed**. Active files continue. You can restore the previous choice here until the speed changes again or the tab closes.

Use **Speed → Protect my work** to try a different job speed during a call, recording, edit or export. Take the first reading, review the suggested change and repeat the same work after changing speed. Decide whether to keep it. This affects new QuireHut work only.

Choose **Fix it → Solve a problem** for help with a missing file, a website, saving, low space, a slowdown or backup space. **Clean the screen** shows a dark background. Choose **Exit** or press Escape. The keyboard and touch controls remain active.

Open **Fix it → Check before starting** before an export, recording or closing QuireHut. Review any work that still needs attention.

For a call, recording, presentation or trip, open **Get ready**. **Help someone** offers a short report without personal names. Check it before copying it. If QuireHut cannot tell when a backup finished, check your backup app.

**Will it fit?** can use a waiting job as a starting point. The size of an input is no guarantee of the size of the result. In **Fix it → Check space before a job**, enter your expected output and temporary space. Include other work that needs space at the same time. Choose **Check space** for an estimate. To watch temporary space only while this panel is visible, open **Remind me while I’m here**. Set a warning level and frequency, then choose **Start checks**. Leaving the panel or refreshing stops these checks.

### Get warnings while QuireHut is open

After your first check, you can choose whether to get low-space warnings. Choosing **Yes** checks space for your work every five minutes while the app is open. It never changes files. For more choices, use **Fix it**.

1. Open **Fix it → Get warnings** and choose **Turn on warnings**, or **Adjust** to select a frequency and a threshold for free space on the temporary drive, CPU use or both. You can pause overnight or require external power.
2. Choose **Enable background checks**. This replaces the panel timer. Checks continue when you leave QuireHut Computer Care or minimise QuireHut. They wait for active jobs to finish.
3. Look for an alert in QuireHut or check the tray menu where available. Select a tray reading to open the matching section. **Check now** takes one reading, even while checks are off, and **Open Computer Care** opens the overview. Space, processor, memory and power readings can be unavailable or out of date. Open **Recent checks** for readings and reasons a check was skipped. Select a bar on the chart to inspect a reading. Two consecutive readings raise or clear a warning. A full drive warns immediately.
4. For a check once a week, choose **Adjust** and select **Weekly check with a system message**. It looks at the space on your drives, also on the one with your files. It waits for finished jobs, daytime and a charger, and for five minutes after you open QuireHut or save the options. You get one short message. If space gets low later that week, you get at most one more. Select it to open the result, if your system allows that. After four weekly readings you see an estimate of when your home drive may be full. The weekly check deletes nothing.
5. Choose **Adjust** to preview how many earlier readings would have crossed a new threshold. Save your changes or choose **Turn off** to stop. That also deletes what the weekly check saved. Changing settings clears the recent readings. Quitting stops checks. If enabled, they resume the next time QuireHut starts. A warning never starts cleanup.

See [review limits](limits.md#quirehut-computer-care), [what can be missed](limitations.md#quirehut-computer-care) and [what stays on disk](privacy.md#what-can-remain-on-disk).

## See work that is running

While something is going on or waiting, **Running** appears in the sidebar with the number of tasks. Choose it, or press **Ctrl+J** (**⌘J** on a Mac), to open **What’s running**. The list shows what works and what waits, with speed and remaining time once they can be told. It is part of **Batch and recipes** in **All tools**, beside **Set up**.

- **Pause** holds everything. On Linux and macOS, a file in progress goes on where it stopped; on Windows it is finished first. After closing the app, an unfinished file starts again.
- The arrows change the order of tasks. **Files** shows what waits in a task, and **Next** puts one file first.
- **Retry** runs failed and cancelled files again.
- To close the window without stopping, choose **Keep working in the background**. The symbol beside the clock brings the window back, and pauses, resumes or stops all work. Some Linux desktops don't show such symbols; the choice is missing there.
- If the app ended unexpectedly, **Home** offers to finish the rest of batches and transfers. Work with passwords isn't noted, on purpose.

**Settings**, **General**, **Speed** decides how much runs at once. **Settings**, **Privacy** has the folder for temporary files.

## Copy a card, stick or folder safely

1. Open **Copy files safely** and choose where the files come from and where they go.
2. Look at the summary: what is there already, which names are taken and what is left out. Links are never followed.
3. If you choose **Replace**, review the names and confirm. If the files change, check the list again. Retrying or resuming after restart does not renew replacement approval. Start a new transfer to approve replacements again.
4. Choose **Copy**. Each copy is read back from the destination and compared before it counts.

Originals stay unless you choose **Move instead of copy**. Then each one is removed after its copy was compared and the original was read once more. An original with tags or other details that can't be copied stays, and the list says so. If the drive is unplugged or full, connect it or make space, and choose **Go on**. Eject a drive before you unplug it.

## Make a photo an exact size

In the photo editor, use **Light and colour** for **Auto**, exposure and tone sliders, **Looks**, one-colour changes and **Parts** for adjusting part of a picture. Hold **Compare** or press `\` to see the original. When you open several files of the same kind, QuireHut can suggest a matching tool. Contact sheets offer custom layouts, spacing, corner rounding and background colour.

1. Open the photo and choose **Resize**.
2. Type a width and height in pixels, %, mm, cm or inches, or pick a ready-made size.
3. If the shape is different, choose **Fill and crop**, **Add borders**, **Fit inside** or **Stretch**.
4. For a limit such as "under 200 KB", open **Export** and set **Size limit**. If the photo cannot fit, you see the smallest size reached.
5. **Save a copy**.

Check the rules of whoever asked for the photo. The passport sizes are common sizes, not official approval.

## Turn a phone photo into a clean page

Open it and choose **Scan**, then **Straighten the page**. Drag the corners if needed, choose **Show the result**, and pick a **White paper** setting. For many photos at once, use **Images to PDF** and turn on **Straighten photographed pages** and **Recognise text**.

## Meet the rules of an upload form

**Prepare for upload** makes files that meet written requirements and checks each one. It only saves files on this computer.

1. Add the files and enter the rules, such as "PDF, at most 2 MB, searchable".
2. Check the plan and start.
3. Every requirement shows whether the saved file meets it. Check the rules of the website too.

## Type what you want

Press **Ctrl+K** (**⌘K**) and type a request, such as "compress below 2 MB" or "extract pages 5-12". The steps are shown before anything runs.

**Check document** shows what is in a PDF or picture. Choose **Check every page** for scans, resolution, missing letters, hidden text and signatures. A hidden-text finding names the page and kind, including invisible, white, tiny, clipped, covered and transparent text; text-recognition layers are marked apart.

## Edit a PDF

Choose **All tools → Studios → PDF Studio**, then **Open PDF** or **Create PDF**. To start with a task, choose [Compress](#compress-a-pdf), [Merge](guides/pdfs.md#merge-pdfs), [Split](guides/pdfs.md#split-pdf) or [Convert](guides/pdfs.md#convert-pdfs-and-office). These also appear above an open PDF. Use **Find a tool** for actions and **Find in document** for text on the pages.

While a task is open, **Save draft copy** above the page saves the PDF with your edits. To keep the result of the task, wait for **Ready to save** and choose **Save as…** or the button showing the number of files.

Choose **Split → One PDF** to save selected pages together. **Separate files** creates several copies. Review the names and count before saving. To delete pages from the draft, choose **Pages → Organise pages → Delete**.

In Read, a scanned page may look soft for a moment while the detail appears. A preview never changes your PDF or the quality of a saved copy. Automatic scrolling pauses when you switch tabs or hide the window.

Pages keep loading while you scroll. Use **Page Up** and **Page Down** to move through a PDF or type a number in **Go to page** and press **Enter**.

For a signed PDF, choose **Review & protect → Check document → Check every page** to inspect the signatures. You can start editing straight away. QuireHut saves your changes in a new copy. The digital signature stays with the original.

Choose **Edit**, **Comment**, **Fill & Sign** or **Organise pages** on the toolbar. In a narrow window, choose **Show all tools**.

To combine pages from several PDFs, choose **Pages → Merge**. Show the pages for a file and untick any to leave out. Move pages earlier or later with the arrow buttons or Alt and the left or right arrow. Hiding the pages keeps your choices. **Reset** restores the order and selection for that file.

Files attached to the PDFs come along. If two have the same name, the second gets a number. When you split a PDF, every part keeps the files attached to the whole document. The result lists them, so check them before you send a part to someone.

Open the PDF and select a mode. For an application form, follow [Fill and sign a PDF](guides/pdfs.md#fill-and-sign-a-pdf). To combine files, start with [Merge](guides/pdfs.md#merge-pdfs).

| Mode | Use it to |
| --- | --- |
| Read | Search, select and copy. **Two pages** and **Full screen** are at the bottom right |
| Edit | **Edit text** changes what is already on the page, see below. **Add** places new text, shapes, pictures or a drawn signature |
| Comment | Highlight, underline or write notes with **Note** |
| Fill & Sign | Fill in fields, add new ones, put your signature on the page or sign with a certificate |
| Redact | Mark what must disappear, then **Remove marked content** |
| Organise pages | Drag to reorder, rotate, delete or insert |

Choose **Review & protect → Password** to add or remove a PDF password. **Export → Compress** works on the current draft. Under **Pages → Page numbering**, **On the page** adds printed numbers. **In the page list** changes the navigation labels.

Text that can't be changed safely says why.

Saving or printing adds what you have typed or drawn but not yet added. If areas are still marked for redaction, QuireHut asks first whether to remove their content.

### Redact a PDF {#redact-a-pdf}

**Covering is not removing.** A black box or a highlight leaves the text in the file. Open the PDF, switch to **Redact**, mark every sensitive area and choose **Remove marked content**. QuireHut rebuilds every marked page as a picture and keeps unmarked pages as text without copying links, trees or metadata back to the redacted pages. Before saving, it checks the result for removed text and warns you if the same words appear visibly on another page or if comments on kept pages were left out. Save a copy and verify it by searching for a redacted word. See also the [focused PDF redaction guide](guides/pdfs.md#redact-a-pdf).

### Change what is already on the page

| Choose | To |
| --- | --- |
| **Type** | Click into text and change it where it stands. **Layout: Preserve** keeps every other line and object in place, **Flexible** lets the text wrap. When it doesn't fit, you choose how to continue. Select words to change font, size, colour or style. Drag the handle on the right to change the width |
| **Select** | Move, resize, turn, flip, copy, recolour, stack or delete text, pictures and shapes. Hold Shift or drag a box to choose several. Double-click text to rewrite it |
| **Lines** | Change one line exactly where it stands, for forms and labels |

- **Ctrl+Enter** (⌘ Return) applies a paragraph and **Escape** leaves it unchanged. Arrow keys move a chosen item by one point, or ten with Shift.
- When a letter is in neither the document nor your computer in the right font, you see a similar one and decide. You can also add the font from a file.
- Joined letters in Bengali, Hindi, Arabic and mixed direction stay together when a line is rewritten. Characters with no available glyph, including most emoji, are refused instead of being left out; form fields show a warning when they use `?` instead.
- Signing refuses a document with a broken signature or an existing certification that forbids changes already in the file.
- **Find and replace** shows every match. Untick those you want to keep.
- On a scan, choose **Turn into editable text…**, pick the paragraphs and check the words. The old letters are taken out of the picture.

## Bank statements to Excel

Choose **PDF to Excel**, open the statement and choose **Convert**. When the layout is recognised as a statement, look for a sheet called Transactions with one row per entry. Check wrapped descriptions and dates printed once for several transactions. For other tables, [select the rows and columns yourself](guides/pdfs.md#convert-a-pdf-table-to-excel).

Where the statement prints a running balance, the balances are worked out again from the amounts. The sheet **To check** says whether all of them agree and names those that don’t. Nothing is corrected silently. For a scan, recognise the text first.

Striped (banded) tables with wrapped multi-line rows and multi-page tables stay together. In Word, dark header shading is kept. In Excel, header text, merged cells and printed column widths are kept without cell shading or font colours. When text inside a table or around it (such as headings, notes or footers) is left out, the result names it with its page number in the warnings and on the **To check** sheet so you can review it with **Choose tables in a PDF**.

If a row or column is divided in the wrong place, use **Choose tables in a PDF**. Switch between **Columns** and **Rows**, then drag a line, double-click it to remove it, or double-click a free place to add one. On the keyboard, the arrow keys move a line and Delete removes it. **Goes on with the table before it** joins or separates the parts on two pages.

## Markdown Studio

Under **Other formats**, choose **Markdown with its files** and check the ZIP entries before saving. Pictures, file links, bibliographies and supported chart and map data can be included. Naming a file in a paragraph or ordinary code block does not attach it.

Choose **Markdown Studio** on **Home** or under **All tools**, then a new document, a template or **Open…**. Four buttons switch between reading, the source, both side by side, and the printed pages. Press **Alt+Shift+V** (**⌥⇧V** on Mac) to move to the next view.

The preview recognises many text drawings, folder trees and aligned columns. If a drawing or code block is wider than the preview, choose **Expand** above it. Press **Esc** to return to the same place.

To keep exact spacing and line breaks in other Markdown readers too, select complete lines in the source and choose **Insert → Keep text layout**. This puts a code block around the selection. Use **Undo** to remove it.

If Studio can’t confirm your latest text, it won’t save an older copy. Keep the tab open and try **Save** again. If the problem continues, copy the source into another document and save it before closing the tab.

- **Write:** colours, lists that go on with Enter, Tab to indent, and `/` in an empty line for tables, code, boxes and more. `Ctrl K` finds every command. Shortcuts can be changed in Settings.
- **Undo typing** one word at a time. In a very large document, Undo can take back several words together while the preview catches up. Use **Redo** to bring them back.
- **Tables:** with the cursor in a table, the table button sorts, adds, moves and aligns rows and columns, and copies them for a spreadsheet. Tab goes to the next cell. Cells copied from a spreadsheet are shown as a table before they are put in, and every value stays as it was. **Repair…** shows each mistake beside its repair and changes only what you confirm.
- **Pictures:** they are shown after you allow their folder. **Relink…** finds a missing one again. A screenshot you paste is saved in a folder `assets` beside the document, after a question.
- **Drawings:** `/drawing` offers [diagrams, charts and maps](diagrams.md) to start from. A mistake is named above the last good drawing, and a click on it goes to its line. Point at a drawing to copy its source or save it as SVG, PNG or PDF. A CSV or map file is read after you allow its folder. When a drawing still has a mistake, you are asked before the PDF is saved.
- **Move around:** a click in the preview goes to its place in the source. The outline goes to headings, and Alt with an arrow key moves a section with everything in it. **Checks** lists links and notes that lead nowhere and files that are missing.
- **Find and replace:** `.*` turns on regular expressions. **All…** shows each line before and after.
- **Changed by another program:** without changes of your own, the document is loaded again. Otherwise **Compare…** shows both, and you keep one, both, or save yours as a copy.
- **Only the text:** F11, and Escape to come back.

### Pages and other formats

The fourth button shows the finished PDF itself. **Save as PDF…** saves exactly these pages, and **Print…** sends them to the printer dialog that every PDF uses. If the text, a picture, a font or a setting changed in between, nothing is saved and the pages are made again.

- **Template** sets a look for a README, a report, technical documentation, an academic paper or a plain page. **Page settings** changes each part: margins, cover, contents, header and footer, font, code colours, and what happens to wide tables. **Save these settings…** keeps them under a name, also for Convert and Batch.
- What reaches over a margin is listed above the pages. Click its page to see it, or its line to change it in the source.
- Notes stand at the foot of the page that mentions them. **Page settings** can put them after the text instead.
- In header and footer, `|` divides left, middle and right. `{page}`, `{pages}`, `{title}`, `{author}`, `{date}` and `{section}` are filled in. Title, author and date come from the front matter.
- `<!-- pagebreak -->` starts a page. `{.landscape}` after a heading turns the pages of its section, and `<!-- landscape -->` and `<!-- portrait -->` turn them from that place on.
- **Other formats…** saves a Word document, a web page, the document with its files, pictures of the pages, or the drawings. What the format can't keep is listed before you save.
- **Selected text as a picture:** select it in the source, then choose **Save the selection as a picture…** beside **Save**. The PNG or JPEG is as large as its contents. Code, tables, formulas and drawings are taken whole, and several lines with their whole lines.

Saving to another folder asks whether addresses of pictures and links should be changed so that they still lead to the same files.

## Markdown to PDF

1. Search for “md” or “readme” and open **Markdown to PDF**. Add one or several files.
2. Under **Pictures and sources the files refer to**, choose the pictures, a .bib or .json file if the text cites sources, and the .csv, .json or .geojson files that charts and maps name. Nothing else on your computer is opened, and nothing is loaded from the internet. A picture that is missing is named in the result.
3. Choose the paper, and whether to start with a table of contents. **Save these settings…** keeps them under a name, and Batch and folder rules can use them too. Batch asks for these files as well, for all documents together. A recipe never names files, and a folder rule can't have any.

Diagrams, charts and maps in fences such as ```` ```mermaid ```` are drawn. [Diagrams, charts and maps](diagrams.md) shows an example of each kind and what isn’t supported.

**Make** offers the same other formats as Markdown Studio.

## Scan from a device

While a scan or export starts, wait for the result before submitting again. After a partial export, check which pages were saved before closing.

Choose **Scan from a device** and what you scan. On a Mac and on Linux this needs the free SANE scanner software. Scanners on a network aren’t searched. Use **Test connection** to ask the scanner for its options without feeding a sheet, and **Refresh** to look again without losing your choices.

- **Parts of the glass:** choose **Quick preview…**, draw around each part and choose **Scan**. **Photos on the glass** finds separate photos by itself.
- **ID card:** scan the front, turn the card over and scan the other side. Both go on one A4 or Letter page in their real size.
- **Receipts:** each becomes a PDF of its own. **Suggest names from the text** uses the date and the shop. Check the names before you save.
- **Book:** the next scan starts after the time you set. Two pages at a time are cut in the middle; drag the split line in the preview if needed.
- **Both sides with a one-sided feeder:** scan the fronts, turn the pile as described and choose **Scan the backs**. After a jam, clear it and choose **Scan more**; the pages stay in one pile.
- **Choose the output separately:** pick PDF, searchable PDF, PDF/A, JPG, PNG, WebP, OCR text/Word or tables, and save another format later from the same pages. Flag a page that needs another look and scan only that page again.
- **Clean up** turns pages upright, straightens them and removes dark edges and punch holes. The scans are kept: open a page to compare it or go back.

## Print

**Stop after this file** lets the current file finish and leaves the rest pending. Passing a document to the system dialog does not tell QuireHut whether you printed or cancelled it. Submission to a queue does not confirm paper output. Check the printer before trying again.

Choose a **Preset**, such as a draft, a booklet or a poster, or save your own settings as one. For a printer that prints one side, choose **Turn the pile by hand** under **Two-sided** (on Mac and Linux), try two sheets with the calibration guide, and follow the reload steps. Page shortcuts include the current, selected, odd and even pages. Turn **Form values** off to hide filled answers from the printout. **Print several files** queues documents in order with a total, proof copy and explicit retry. The preview warns when pages would be cut off and the sheet count is the true physical count.

## Recognise text in scans

[Make a scanned PDF searchable](guides/images-scans.md#make-a-scan-searchable) with optical character recognition (OCR). A typed cover page can hide the need for OCR later in a document. Search for **Recognise text** even if it is missing from the suggestions.

Scans that lay up to about 3° askew are read line by line. This also works for files that were recognised earlier or by other programs. After PDF to Word, a note names the lines that became the header and footer.

60 languages are included. To add a rarer one, open **Settings**, **Text recognition**, choose **Add or remove a language**, then **Add files** or **Add a folder**. The application never downloads languages. [Preparing languages for a computer without internet](recognition.md#making-an-offline-bundle) is explained for IT.

To correct uncertain words, use **Review recognised text**. Enter confirms a word, and Shift+Enter goes back. If a word is missing, choose **Add a missed word** and drag over it, or choose **Place a word box**. The arrow keys move the box and **Alt** with the arrow keys changes its size. Press **Enter** to use it or **Escape** to remove it.

Compare the current page with the scan before you send it. Choose **Text** or **Table**. In a table, each line is a row and each word is a cell. The first row contains the headings. Keep codes as text and choose **Numbers** only for columns you want to calculate with. Confirm the preview, then choose **Send to**. Use **Text** if the rows do not line up.

## Fill many forms from a spreadsheet

1. Open **Export form answers** with your form to get a CSV with the right headings.
2. Add one row per copy and save it as **CSV UTF-8**.
3. Open **Fill forms from a spreadsheet**, choose the form and the CSV, and pick the column that names each file.

As you fill in a form, the panel lists required fields, values that may not fit, script fields and XFA limits. Password fields are masked and left out of copies and data exports. **Apply** keeps the fields editable. **Make entries permanent** shows what the copy will lose, including any digital signature, and asks you to confirm.

## Passwords and signatures

- **Add a PDF password** encrypts a new copy. A forgotten password cannot be recovered.
- Limits on printing, copying or editing depend on the reader respecting them. Files that open without a password (or once opened with their open password) can still be edited, merged or unlocked in QuireHut even when the author flagged changes as restricted; saving or unlocking writes a copy with those restrictions removed.
- A **visual mark** adds a picture of a signature or initials. **Sign with a certificate** allows others to check the signed document for changes. Their ability to verify who signed depends on the certificate and the trust information available. Sign last.
- **Check document** reports whether a file changed after signing. It reads revocation evidence already in the file and never looks online; missing evidence stays unknown.
- If another program changes the file while you edit it, a warning offers **Compare**, **Save a working copy** and **Open the file again**. The changed original is never overwritten silently.
- In **Read**, the reading tools offer read aloud with voices installed on this computer, focus mode, temporary page turns, auto-scroll, a magnifier, copy area, private reading places and search across open PDFs.

### Return to a page

With history on, reopening the same PDF takes you back to the last page you read. Choose **Back to page 1** when the message appears to start again. In **Read**, open **My places** to mark a page and add a private note. The PDF stays unchanged.

When you replace the open PDF in QuireHut, your notes and reading position follow it. A new copy starts without them. If a page disappears, its note stays in **My places** and the page is marked as missing. You can jump to it again if you undo the edit.

If another app changes the PDF, **My places** shows how many earlier notes it found. Choose **Show them**, then **Keep for this version** or **Delete**. You can leave them for later. Older versions of QuireHut grouped notes by file name. Check those notes before choosing **Keep**. If the file is too short, open the longer file first.

**Settings → Privacy → Clear private notes** removes saved places, notes, reading positions and private file links. Turning off file history also clears them. Word tables keep their values but lose the link to the spreadsheet. If you have notes, check the counts before confirming. **Cancel** is selected first.

If you see **Saved notes couldn’t be read**, the saved notes are damaged. Nothing is deleted unless you choose **Delete saved notes…** and confirm once more. After that you can add notes, clear them and turn off file history again. If you see **Saved notes can’t be opened right now**, another program may be using them, or access is denied. Choose **Try again**.

## Many files

Open **All tools → Batch and recipes** to run the same steps on many files. To keep it in the sidebar, point at it and choose the pin. One damaged file doesn't stop the rest. Save the steps as a recipe to reuse them, or attach them to a folder so new files are handled while the application is open.

Use **Try one file** to inspect a draft. The trial leaves your destination folder untouched. Choose **Run all** with the file count when you are ready. Filter the results by **Done**, **With a notice** or **Failed**. **Try failed again** leaves successful and cancelled files alone.

When you resume an interrupted batch from Home, **Replace** saves a numbered copy if the name is taken. This protects earlier files and results, even if you retry a failed item after resuming.

## The four studios

The studios for spreadsheets, documents, notes and requests have the same places. The name and what is saved stand at the top, then the menus and one row of tools. The last line shows facts about your work and, for spreadsheets and Word copies, the zoom.

- Tools that do not fit wait behind **Show all tools** (•••). Every command is also in a menu. **Find a function** beside the menus searches them by name.
- Choose **Fit width** in the zoom list to see the whole width of a page.
- Right-click a note, a request or a sheet tab for its menu. With the keyboard, press Shift + F10.
- Drag the edge of a side panel to make it wider. It keeps that width. In a narrow window only one panel is open.

## Document Studio

If another program creates or changes your chosen copy while you are saving, choose a new name. Check the newer file before deciding whether to replace it.

Select an editable cell and open **Table options**. Set the table width between the margins, change the heading colour, shade alternate rows or adjust borders, spacing and alignment. You can keep a row together where it fits. Tables with unfamiliar formatting keep their layout. Detach a linked table before changing its design.

Recovering unfinished changes restores the values of linked tables without their spreadsheet links. To keep a link, reopen the saved document instead. Undo immediately after recovery returns to the saved version.

Choose **Insert → Insert caption**, pick a picture or table and type its title. To mention it elsewhere, put the cursor in a paragraph and choose **Insert → Cross-reference**. Captions and references are editable text. When paragraphs change place or go away, the numbers count from the front again; a cross-reference in the text keeps the number it shows, so check it after rearranging.

Choose **Insert → Sources and references** to add a numbered source and cite it in the text. The references are ordinary paragraphs. When they change place or one goes away, the list counts from the front again; citations in the text keep the number they show, so check them after rearranging.

Use **Tools → Compare with earlier DOCX** to review wording, see where unique paragraphs changed places, and see which paragraphs are new or missing. To bring back one paragraph, choose **Restore paragraph from DOCX**, compare the two texts and choose **Restore text**; a paragraph that is missing altogether can be restored from the review margin after comparing. Undo reverses the change. Keep copies of versions you want to compare.

Select paragraphs and choose **Format → Paragraph settings** to change their spacing or indents. Leave mixed settings alone to keep each paragraph’s own values. To share only part of a document, choose **File → Export → Choose PDF pages**. Enter a list such as **1, 3-5** and choose **Save chosen pages as PDF**. Use the page positions in the preview. Printed numbers still refer to the whole document.

Open a document to read or change it. Press **Ctrl+F** (**⌘F** on Mac) to find a phrase. Fonts and page breaks can differ from the program that made it. See [supported documents](formats.md#documents) if a file needs LibreOffice.

For a plain text file, choose **Edit as Word**. Check the changes to spacing and page breaks before opening the copy. Each line becomes a paragraph.

Choose **Tools → Check spelling** to review common English typing mistakes one at a time. The short list is built in. It skips tables, links and paragraphs with pending changes. Use **Undo** to reverse a correction.

Comments from Word stay read-only. For a document with ordinary comments, select another editable paragraph to add a separate comment. For a conversation with replies, add comments in Word instead.

A DOCX file opens ready to write in. Your changes go to a copy, and the original stays as it is. Choose **View → Original pages** to see the file as it was, to add page notes or to print it. For something new, choose **New document** or a ready start such as **Letter** or **Invoice**. Words in square brackets are there to be replaced. Change a paragraph directly or use **Suggesting**. Review the old and new words before choosing **Accept** or **Refuse**. **Tools → Compare with earlier DOCX** compares the words of paragraphs that the two copies share, and reports paragraphs that one copy has and the other has not. Save a Word copy to keep comments and suggestions. A PDF uses the proposed wording. Check a printed page before sending a long document.

Select words with the mouse or with **Shift** and the arrow keys, also across paragraphs. Change their font, size, colour, highlight or link from the toolbar, or use the small one beside the selection. The toolbar also has indents, **Clear formatting** and lists for alignment and spacing. Superscript and subscript are under **Format → Text**. Type **/** at the start of a word to insert a heading, list, table, picture, page break or date without leaving the keyboard. Other commands are in the menus. Use **Insert → Page break before** to start a paragraph on a new page. Choose **Find a function**, the magnifier beside the menus, to look for a command by name. Press **Enter** to split a paragraph or **Backspace** at the start to join it to the previous one. While **Suggesting** is on, changes stay inside one paragraph. Use **Insert table** or insert a picture at the cursor. Drag the corner of a picture to resize it. Click inside a supported Word table to change the text in a cell. The tools of a table appear while you work in it. Choose **View → PDF preview** to check the layout before saving.

Choose **Insert → Contents list** for a list of the headings. In page view, the headings and their page numbers update as you write. Choose a heading in the list to jump to it. **Draft without pages** hides the numbers. A contents list that Word made stays as it is. Font differences can move a line onto another page when you open the copy in Word.

![A garden report with a table and a numbered list on a page in Document Studio](screenshots/document-studio.webp)

### Styles, pictures and reusable text

**Format → Change styles** changes the usual text or a heading everywhere at once. Pick the style, set its font, size, colour or spacing and choose **Apply to all**. Words with a look of their own keep it. **Take styles from a document** copies the styles of another DOCX file. Some files keep a style under a name of their own, for example files from Word in another language. Those styles are greyed out and stay as they are.

Click a picture and open **Picture options** to change its width or description. **Words around it** places the words beside the picture, above and below it, or lets the picture stand behind or in front of them. Then choose the side. **PDF preview** shows the result. A picture from the file keeps its full quality, and you see a smaller copy. In a file with many large photos some are not shown. A line in their place says so, and the saved copy keeps them.

**File → Save as template** keeps the whole document as a start for new ones. **Insert → Reusable text** keeps selected words for other documents. Before you save, a list says what can’t go along, such as hidden text and comments. Both stay on this computer until you remove them.

### Details and a check of the copy

**File → Document details** shows the title, author, company and other details that are saved in the file. Change them, or choose **Clear personal details**. The Word copy gets the new details, and the original stays as it is. Names beside comments stay.

After saving a Word copy, **File → Check the saved copy** reads it from the disk again. It lists what is missing, what is different from the original and what was kept. It compares the words and their order, headers and footers, comments, footnotes, links and the size and place of pictures. It doesn’t check fonts, colours, the design of tables or where pages end. Open the copy to check how it looks.

### Writing across pages

Pages appear as you type. The status line follows the page as you scroll. Use **Zoom** to fit the width or see a whole page. **View → Focus on writing** hides the tools. Press **Escape** to bring them back.

Choose **View → Draft without pages** to work on one continuous sheet. Choose it again to see the paper, headers and footers. QuireHut remembers this choice.

In page view, **View → Ruler** shows or hides the ruler. Drag a margin mark to change the margins of the current section. To indent a paragraph, put the cursor in it and move its **Left indent**, **Right indent** or **First line** mark. For a hanging indent, move **Left indent** in, then move **First line** back towards the margin. Release the mark to apply the change or press **Escape** while dragging to cancel. With the keyboard, press **Tab** to reach a mark, use the arrow keys to move it, or press **Home** or **End** to reach its limits. Use **Undo** to reverse the change.

Use **PDF preview** to check columns, long tables, tall pictures and where the printed pages end. **Original pages** shows the file before your changes.

### Paper, margins and sections

Use the **Page setup** button or **File → Page setup**. A small picture shows the page while you type. Choose the paper, or your own width and height, and set the top, bottom, left and right margin one by one. **Look and columns** has columns, a watermark, a page colour and a border. **Use as standard** keeps the paper and margins for new documents.

**Insert → Section break** starts a new section at the cursor. It can have other pages, such as one wide page for a table. Choose under **Use for** whether a setting is for the whole document, this section, or everything from the cursor on. Only the settings you change go to the other sections. For a book, choose **Mirrored** margins and give the binding some room.

### Header, footer and page numbers

Double-click at the top or bottom of the page, or use **Insert → Header** or **Footer**. Each line has a left, a middle and a right part. **Insert** there adds the page number, the date, the title, a picture or logo and more. **Options** makes a new picture smaller or larger. The tools for bold, size and colour work on the header while it is open. Press **Escape** to go back to the text.

**Options** gives the first page, or odd and even pages, a header of their own. A new section goes on with the header before it until you clear **Same as the section before**. **Insert → Page numbers** chooses the place, the look and the number to start with. A header with a table stays as it is in the file. You can only remove it.

### Footnotes and endnotes

Choose **Insert → Footnote** for a note at the bottom of the page or **Endnote** for one at the end of the document. Use the same command at the reference to change it. Clear its text to remove it. Both appear below their paragraph while you write. Check the final position in the PDF or saved Word copy.

### Drafts

If QuireHut closed unexpectedly, reopen the same file or start a new document for an untitled draft. Check the recovery offer before discarding it.

Choose **Tools → Letters from a list** in the editor. Open a CSV, TSV or XLSX file with column headings. Put the cursor where a name or number belongs and select the column. Choose **Preview letters**, check the recipients and fill any missing values. Save one document, separate letters in a ZIP file, one letter per person in a folder or a sheet of labels.

**One per person in a folder** lists the result for each person. If it stopped, choose **Retry** to make only the missing letters, or later choose the same list and folder again. A file that is already in the folder is never written over. It counts as the letter of a person only when it has the words that this letter gets now. If you corrected the list, changed the text or edited the letter by hand, the row says **Not saved** and the file stays as it is. Check it, then move it away or choose another folder. **Continue a ZIP** follows the same rule. It saves a new ZIP file with everything from the earlier one and the missing letters.

The preview shows the words. Open a saved letter to check the paper size, text styles, simple headers and footers, page numbers and logos. Use an uncropped picture for a logo. Keep it in line with the text, or choose its place under **Picture options**. Tables, hidden paragraphs, protected text, links, notes and review marks are left out. Labels use plain text in two columns.

To include a paragraph only for some people, choose the paragraph and **Add paragraph condition**. Choose a column, enter the exact value and select **Set condition**. For example, use a class name to include a trip reminder for one class. Check **Preview row** for someone in the class and someone outside it. The preview lists any paragraphs left out.

Use **Needs a look** to check repeats, hidden rows and missing details. Untick a recipient to leave them out. Check the count again before saving. If the list changes, open it again and preview the new letters. After saving, **Review reminder** lets you make one follow-up for the people you left out of this list.

Choose **Add note** to keep a private reminder beside the current page. In that panel, **Add to note** links the page to a notebook entry. Use **Back to note** after following a link. Private page notes stay on this computer when you share the original.

Choose **Edit as PDF** to work on a PDF copy. **Export text** saves the text of every page as plain text or Markdown. Pictures are left out. Renaming changes the original’s name. Choose **Duplicate** to keep both.

## Notes & Reminders {#notes-and-reminders}

Choose **File → Back up notebook…**. Review the saved notes, pictures, attachments, reminders and omissions. Choose **Add API Studio projects…** to include some. Then choose **Save ZIP…** and a new name outside the notebook. Resolve any conflicting edits first. The ZIP is unencrypted. It leaves out deleted notes, older versions, drafts and files linked from other folders.

To restore a backup, choose **File → Restore a backup…** and open its ZIP. QuireHut shows which files are new, the same or different before it changes anything. It keeps both versions unless you choose otherwise. Restored notes get the date of the restore. **File → Undo restore** takes the last restore back. Reminders you changed since then stay as they are. If a restore is stopped, QuireHut takes it back or finishes it at the next start and tells you. If it can’t, choose **Try again**, or **Keep the notebook as it is…** to go on with what is there. Nothing is deleted then.

If a program that synchronises folders left two versions of a note, both stay until you choose. Your files stay on your computer unless you choose to send them.

To reuse a task filter, choose a folder, tag or priority. Choose **Smart lists**, name the list and choose **Save smart list**. Open the same menu to apply or remove it. The list leaves out search words. With recent files off, it lasts only until you leave the task views or clear history.

Choose **Weekly review** in Today, Board or Calendar to see tasks, reminders and recently changed notes. **Task tag** includes tags written on a checklist line, such as **#school**. In **Edit task → Waiting on**, choose an open task in the same note. The board shows when it is ready or the link needs checking. This is a reminder, not a restriction on ticking the box.

On the board, right-click a task or press **Shift+F10**. Choose **Make subtask of** to nest it under the preceding task in the note, or **Promote task** to move it out one level. Its subtasks move with it. If a move would take another task with it, change the order in the note first. **Due** shows when the desktop could not confirm an alert. Keep QuireHut running for reminders.

Choose a folder for your notebook. Use **New note** on Home or in search and start typing. The first line becomes the title until you write one. A note without a word is not kept. QuireHut saves after a pause. Wait for **Saved** before quitting. If another program changed the note, compare both versions and choose one, or keep both as two notes. Deleted notes can be restored from **Deleted**.

![A garden plan with ticked tasks and a table beside the list of notes](screenshots/notes.webp)

You write in the finished look. Click a tick, a table cell or a heading and change it. From the keyboard, **Ctrl+Enter** (**⌘Enter** on Mac) ticks the task in the current line. **View → Show source** shows the Markdown signs instead. Type **/** at the start of a line or list item to insert something, or **[[** to link another note. Choose some words to see the tools for them. To move a paragraph, drag the handle beside it.

Drop pictures and other files on the open note, or choose **Insert → File**. A picture is copied into the notebook. A picture that is too large comes in as a smaller copy, and your file stays as it is. For a Word, Excel, PowerPoint, web or text file you choose: put its content in the note, or keep it as an attached file. Several files can become a note each. **Settings → General** keeps your answer. A PDF becomes a card with its first page. An attached file is linked, so keep it where it is, or choose to copy it into the notebook. The copy still opens after you move the notebook.

In Notes or on a new picture in a Word copy, choose **Crop and compress**. Drag over the area to keep or use the size controls. Check the preview and choose **Use copy**. The original stays unchanged. A moving GIF added to a note becomes a still picture.

Click a picture to see its tools. Drag its corner or the slider to resize it, add a caption, put it beside the picture above, or look at it in full size. From the keyboard, move the cursor to the picture and press **Shift+F10** or the menu key, or choose **Format → Picture tools**. **Escape** goes back to the text. **Read the text in this picture** offers to copy the text or put it below. It works on this computer. QuireHut also reads the pictures of an open note after a few seconds without typing, so the search finds a note by the words in them. These words stay in QuireHut’s settings on this computer. They go away at the next start after the picture was deleted or replaced. A sound or video recording can be attached like any other file.

**Insert** also starts a note from a template, such as a meeting, a shopping list or a visit. To make your own, open a note and choose **Tools → Use as a template**.

Choose **File → Print or save as PDF** to see the pages first. **File → Save as Word, web page or other** makes a separate copy. Your note stays as it is.

Use **File → Open Markdown folder** for an existing notebook. **File → Import notes** makes a note from each Word, Excel, PowerPoint, PDF, HTML, text, CSV or Markdown file. It also reads a Notion Markdown export in a ZIP file, Google Keep notes in a ZIP or JSON file and Evernote ENEX files. Keep notes from the bin are left out. **Choose a folder** takes every such file in it. Headings, lists, tables, links and pictures stay where they are. What a note can't hold, such as a chart or a hidden sheet, is named in the preview. For a scanned PDF, use **Recognise text** first. Check the titles, dates, pictures and what was left out before importing. **Undo import** moves the last unchanged batch to **Deleted** during this session. Pictures stay available for restored notes.

Save a search to use it again in the same notebook. With recent items on, the notebook can reopen your last note. To refer to a request, choose **Link a place**, select the saved project and pick the request number. Check the request after opening the link. You decide when to send it.

Use **File → Version history** to preview an earlier note before restoring it. Folders in the sidebar group notes by tag, and a folder can hold others: write **Home/Garden**. Moving a note between groups leaves its file in the notebook folder.

Sort the list by change or by title with the button above it. To work on several notes, choose **Choose several notes** or hold **Ctrl** (**⌘** on Mac) and click them. You can then move, tag, pin, print or delete them together. If you rename a note, the links to it get the new name when you leave the title.

Choose **Quick note** from the tray or the File menu in Notes. Type a thought and choose **Add to today** to collect it on the daily page. You can also paste a picture or add a drawing. To write a note while you work in another program, choose keys for **Quick note from any program** in **Settings → Shortcuts**. A small window opens over the other program while QuireHut is running. It keeps your words when you close it. The same happens when you quit QuireHut or install an update. If it can’t save them, QuireHut stays open, nothing is installed, and the window says so. Fix the folder or choose **Discard**, then try again. If another program takes the keys, QuireHut tells you when it starts.

**Today**, **Board** and **Calendar** use the tasks in your notes. Moving a task or ticking it changes the checklist. Drag a task in the calendar to give it another day.

Write a new task in the line at the top, such as **Call Aoife tomorrow at 3, every week**. What was understood appears below it. Words such as **morning** or **tonight** decide which hour you mean. Choose **No date** if those words belong to the task. Tasks go into the note **Tasks**, unless you choose another place under **Details**. A calendar import lets you review the tasks before adding them to a new note. Export dated tasks to use them in another calendar.

Try **Water #plants tomorrow at 9 every 2 months !high**. Check the priority and upcoming dates before saving. Under **Details**, choose the interval, weekdays or last date. **Repeat from completion** counts from the day you finish. Some custom repeats cannot be sent to another calendar.

Use **Checklist** and tick items in the note. Choose **Remind me**, pick a date and check the next dates if it repeats. A date without a time means 9 am in the chosen time zone. **Later** gives you another hour, and the arrow beside it offers other times. **Done** completes this occurrence. A task and its reminder belong together, so finishing one finishes the other. Open the task again and the reminder comes back. If you take the date out of a task, its reminder rests until you write another one. A task that repeats gets its next date when you tick it, in the note as well as on the board. For a note with a linked place, choose **Open when due** to return to the page or cell. If the file has changed, check the link before using it again.

If your computer supports buttons on alerts, **Review Done** and **Review snooze** bring the matching reminder into view on Home. Check the title, then choose **Done** or **Later**. The alert keeps the title private. An earlier alert stops working when the reminder rings again.

QuireHut checks reminders while it is running, even when you hide the window. It cannot alert you while it is closed or the computer is asleep. Missed reminders appear when you return. If you turn off desktop notifications, check Home or **Due** in Notes. To start quietly when you sign in, open **Tools → Start at login**. This option starts off. You can turn it off again in the same place.

## Spreadsheet Studio {#data-studio}

Choose **Edit → Go to** or press **Ctrl+G** (**⌘G** on Mac). Enter a cell or range on this sheet. Both ends must be visible. **Edit → Bulk edit** shows how many visible cells you will fill or clear, in their current order. **Clear sort** keeps the filters. Choose **View → Keyboard shortcuts** for other ways to move around.

Select a range to see how many cells contain values. Text identifiers count without changing the sum or average. An Excel copy keeps amounts such as 450.00 as numbers so you can add them up. Check the currency before combining amounts.

Check the warning when you open an Excel workbook with macros, external links or data connections. QuireHut does not run macros or refresh outside data. Saved values can be out of date. Check the save panel to see which parts a copy keeps. A copy of the values leaves them out.

### Compare, clean and transform tables {#data-studio-released}

Compare two tables (such as a bank export and your own list), filter, clean or join rows. A table can be CSV, TSV, Excel, JSON, XML, HTML, Markdown, or cells you paste. Your original files are never changed.

1. Under **1. Open**, choose the first and second tables. HTML and Markdown use the first table. If a JSON or XML file has several levels, choose **Records are under** after it opens.
2. Under **2. Match columns**, tick **Identifies a row** for at least one matching pair of columns. Rows are compared exactly unless you open the rules for dates, amounts and phone numbers.
3. Under **3. Review**, inspect rows that changed, are missing or can't be matched for sure. Nothing is decided for you.
4. Choose **Save results** (**4. Save**) to save CSV exceptions, an Excel workbook or a JSON report. Choose **Save mapping profile** to reuse column rules.

For a follow-up note, filter the differences. Choose **What to send → Filtered exceptions**, check the preview and choose **Send to → Notes & Reminders**. The usual choice sends only totals. Workbook comparisons leave out cell values that might be hidden. Use CSV for long lists.

In **Join files in a folder**, review repeated identifiers. If the same person has different answers, choose which whole row to keep. Keeping both can include someone who opted out when you later filter for Yes. Check your choices again after refreshing the folder.

A table you checked under **Choose tables in a PDF** can be opened here with its cells. The other tabs join, filter and clean a table.

In **Transform**, choose **Apply preview** before comparing. **Save steps** keeps one side’s steps as JSON, including search and filter values. It leaves out table rows. A report or a column mapping does not save these steps. Use **Load steps**, check the columns and apply the preview again.

With **Keep unfinished work** on, Home can offer unsaved steps after an unexpected shutdown. Steps that were waiting still need **Apply preview**. Recovery copies can contain pasted rows, filters and replacements. For sensitive data, turn off **Keep local recovery copies for this tab** in Transform before adding steps. Detection of sensitive fields can miss private values. Save important steps separately.

Dates follow the chosen date convention, so `01/02/2025` read as day/month or month/day is compared by calendar day, not by its letters. Amounts such as 1,234.50, 2,300.00, $250, USD 250 and (40.00) are read with a dot as the decimal mark. One that could mean two numbers, such as 13,734 or 12,50, is left out of the totals and transforms and listed rather than guessed as 13.734. Save an Excel or JSON report to keep your review decisions.

**Check currency totals manually.** Earlier versions such as 0.6.0 could group a sign such as `$` under the default currency. Verify each currency against the source files, especially when amounts have missing or mixed currency codes.

### Edit workbooks, formulas and charts {#upcoming-spreadsheet-studio}

To see which formulas refer to a cell, select it and choose **Data → Trace formula → What uses this cell**. The search checks direct references and ranges on every sheet, also in hidden rows and columns and in changes you have not saved. Choose a result to go to it. A partial search cannot rule out other uses.

**Data → Check workbook** looks at every column of every sheet and suggests what to clean up. Nothing is changed.

**Data → Put cells back from an earlier file…** compares the workbook with an older copy. Choose the cells to bring back. A cell that can’t come back is marked with the reason. **Undo** takes them away again, and both files stay as they are until you save. After saving, choose **Check the copy** to see what was kept, changed and left out.

**Data → Refresh data…** takes new rows from a file or from an answer you sent from API Studio. Review the difference before you apply it. The earlier values are kept, so you can go back. New rows are written from the top, so a remark you typed beside them stays in its place and can end up beside another row. If rows were moved since the last refresh, QuireHut asks you to select the cells again.

Search for **Spreadsheet Studio** (or **Data Studio**) to open the studio. Choose **Compare two files** for a new comparison. Your saved steps and mappings still work.

Choose **New spreadsheet** for a blank grid or **Open spreadsheet** for a CSV, TSV, XLSX, XLSM or ODS file. Only these files can be chosen. Larger files show their first rows while the rest load. Wait for the row count before editing. Use **Add to note** to link a selection to a note.

![A garden budget with totals and a chart in Spreadsheet Studio](screenshots/spreadsheet-studio.webp)

Type to replace a value, or press **F2** to change it. Press **Enter** to apply or **Escape** to cancel. Begin a formula with `=`, for example `=SUM(B2:B10)`. Start with a single quote to enter literal text. Normal paste keeps formulas as text. Use **Edit → Paste formulas** only for formulas you trust. Select a range and choose **Edit → Fill down** to repeat the first row.

Empty rows and columns follow the data. Type or paste there, or use **Go to**. Clear filters and sorting first to type below the last row. Empty rows are not counted, printed or saved.

If a workbook has no results for its formulas, QuireHut calculates them and says how many. Formulas that it can’t calculate stay empty and are named with their cell.

Use the toolbar to format the selected cells. It has number formats, fonts, colours, borders, alignment and wrapping. The currency button follows the region of your computer. Choose **Number format** for dollars, euros, pounds or yen. **Borders** has a line for every side, for the outside of the selection or for the lines between its cells, with its colour and thickness. **Turn text** writes at an angle or upright. To copy a look, select a cell, choose **Paint formatting** and select the cells to change. Press **Escape** to stop. In a narrow window, choose **Show all tools** to see the rest.

Most commands are also in the menus. Fonts and colours are in the toolbar. Choose **Find a function**, the magnifier beside them, and type a word such as “freeze”. **Format → Highlight cells** colours the cells that match now. Those colours stay when the values change. In an Excel file, use **Format → Colour rules** for shades, bars, stripes on every second row and colours that follow the values. Stripes stay in turn when rows are added or sorted, and every other colour rule shows above them. While you write a formula, its parts are explained under it and the cells it uses get a colour. When a cell shows an error such as `#DIV/0!`, the line below the formula says what helps.

In an Excel file, **Data → Check typed values** decides what may be typed into the selected cells: a value from a list or from other cells, a number, a date or a text of some length. Write your own message for a value that does not fit. **Data → Names** gives cells a name for formulas, such as `=SUM(Sales)`. To protect a sheet, first choose **Data → Leave these cells open** for the cells that may change, then **Data → Protect this sheet**. This prevents mistakes. It is not a password. To freeze rows or columns, drag the line under or beside the headings.

**Insert → Tick boxes** puts a box into each selected cell. Click it, or press **Space** to tick all selected cells. A formula counts a ticked cell as `TRUE`. **Insert → Dropdown list** gives the selected cells values to choose from, and each value can have its own colour. As soon as the arrow appears in the cell, click it or press **Alt+↓** to open the list. Both tick boxes and lists are saved in the Excel copy. An older Excel shows `TRUE` and `FALSE` instead of the boxes.

**Insert → Table** turns cells of an Excel file into a table. Select them with their headings, or one of them to take all filled cells around it. Titles above them are left out. Give it a name and a look. Under **Columns**, choose what a column holds, such as money, dates, tick boxes or a list, or filter by it. Rows and columns that you add inside the table belong to it. For cells below or beside it, select the new size from the heading row down and choose **Change to**. Each heading needs a word of its own. **Make ordinary cells** takes the table away and leaves the contents. Slicers from Excel and a link to a source, such as a database, go with the table.

**Data → Split text into columns** divides a column at a comma, a space or another character. **Data → Remove duplicates** takes out rows that are in the selection twice. **Preview** shows the parts, or how many rows are repeated, before anything changes. Show hidden columns before you remove duplicates, so that each row stays together.

For a CSV or TSV file, choose **View → How was this read?**. If the columns or letters look wrong, change the separator or encoding and choose **Read again** first. Choose **Numbers in this file**, then **Read column as** for exceptions. For example, one column can use 1.234,56 and another 1,234.56. Check the dates, identifiers and changed values, including filtered rows. **Apply changes** makes one edit you can undo. Save a copy to keep it.

Copy cells and choose **Edit → Paste special** to paste only their values, formulas, formatting or column widths, or to turn rows into columns. A format that QuireHut can’t choose itself, such as `0.00 kg`, is not pasted. **Insert → Insert chart** puts a chart on the sheet that follows its cells. Drag it to move it, drag its corner for another size and double-click it for its settings.

The pictures of an Excel file are shown on its sheets. To add one, select a cell and choose **Insert → Picture in this cell…**. A PNG or JPEG picture is fitted into the cell, or into the cells merged with it, and moves and resizes with them. Drag it to move it and drag its corner for another size. With the keyboard, the arrow keys move it, and **Alt** with the arrow keys changes its size. Press **Enter** or double-click it to describe what it shows, and **Delete** to remove it. The original picture is unchanged. Details such as the place and the camera are left out of the workbook, and a very large picture is made smaller.

**File → Print** shows the pages before you print. Choose the paper, the direction, the margins and whether all columns should fit on one page. Fitted pages leave out the page breaks of the file in that direction, as in Excel. Print the selected cells, the whole sheet or all sheets of the file. Choose **Page breaks** and drag the lines to say where a page ends, or move them with the arrow keys. Repeat the heading row or the first column, and write a header or footer with `{page}` and `{pages}`. The first page can have its own. **Comments at the end** adds a list of the comments. In an Excel file, **Keep with the workbook** saves these choices for next time and for Excel. Charts are printed where they stand. Under **Charts**, put one on its own page or leave it out. Pictures are not printed, and the preview says how many are missing.

In an Excel file, use **Insert**, **Edit** and **View** to add, delete, hide or freeze rows and columns. **View → Group** puts the selected rows or columns into a group. The small button beside it folds the group away and shows it again. **Edit → More workbook changes** has the rest, such as moving a row. Clear filters and restore the original order first. **Insert → Link** (**Ctrl+K**, **⌘K** on Mac) takes a web address, an email address or a place such as `Sheet2!A1`. **Insert → Comment** (**Shift+F2**) keeps a remark with a cell, which gets a small corner. QuireHut opens a place in the workbook, but only copies the address of a web page. Open the menu beside the name of the current sheet to rename, duplicate, move, hide or delete it, or to show a hidden sheet. **New sheet** is the plus button after the last tab. You can write in a new or duplicated sheet at once. Renaming a sheet also changes its name in formulas, named ranges and links. It is refused when a pivot table or a shape uses the sheet, when the workbook has macros, or when a formula names a sheet in text. A sheet can't be moved or deleted when something else may depend on it, such as a chart, a table, a named range or a formula that points to another sheet. The message says what it is. Some of these changes are unavailable in very large files.

**Save a copy** keeps the original row order and can save changes from several sheets together. For an eligible Excel workbook, **File → Replace this file** asks you to confirm and select the original. QuireHut checks the result first and leaves a backup beside the file. Check flagged formulas before relying on them. If recovery is on, reopen the unchanged file and choose **Restore edits** to recover saved changes.

Use **Send to** to choose a destination. For letters or a folder run, choose selected rows, visible rows or all saved rows. Save and open a copy first if you edited the data. Check the count and hidden columns before continuing. Choose **Back** to return to the source. **Undo sending** takes back what you sent, as long as you have not changed it.

Choose **Document with a refreshable table** to review a spreadsheet change in Word. Choose **Refresh**, review the changed cells and choose **Update table**. **Undo** brings back the previous values. **Change source** lets you compare another file. The Word file keeps the values. With recent files on, QuireHut remembers the link privately when you reopen the unchanged copy in the same place. Clearing history removes the link. Choose **Detach and edit** to make an ordinary table.

- **From a note to a sheet:** put the cursor in a table and choose **Send to → Spreadsheet Studio**. Without a cursor in a table, the first one is taken. The note stays as it is.
- **From the answer to a request to a note:** choose **Send to → Notes & Reminders**. The answer is added as text. Secret values are covered first, also in a table or a spreadsheet you make from the answer.
- **From a cell or a Word copy to a reminder:** choose **File → Remind me…** in a sheet, or **Tools → Remind me** in a document. The chosen words name the task, and a note can have several. Pick a note and a date, and **Open when due** leads back to the file.

Choose **Summary** and select the fields for rows, columns and values. Pick a calculation, such as a sum, an average or the share of the row or column. **Add a value** shows up to four side by side. Dates can be grouped by month, quarter or year. Select a total to inspect its rows, then choose **Back to summary**. Use **Chart** to preview a chart with your data. Save a picture or choose **Save chart in Excel** for an editable chart and its source values. Choose **Open as sheet** to work with a separate copy of the totals in a new tab.

In a CSV or TSV file with headings in the first row, choose **Summary → Values → Calculate a column**. Name the column and enter a formula such as `=ROUND(C2*D2, 2)`. Use numbers in the same row. Check the sample and totals, then choose **Save as Excel**. This creates a new file with the visible rows and the calculated column.

To keep a table beside a note, select a small range in the original order and choose **Add to note → Include a table I can refresh**. In the note, choose **Refresh**. If the file changed, choose the updated file and check the differences. **Update table** accepts them. Cancel to keep the previous values.

Filter and sort, then choose **Data → Save this view…** and give the view a name. The **Saved views** button in the toolbar leads back to it, and **All rows** shows everything again. After you change the filter, the same menu can put what is shown into the view, rename the view or delete it. In an Excel file the view goes into the workbook when you save a copy, and Excel 365 lists it under **View → Sheet View**. Some filters can’t be said in Excel’s way, and CSV and ODS files have no place for views. Those views stay on this computer, and the window says so before you save. Clearing history or turning it off removes them. Saving a view never changes a cell.

**Data → Slicer for this column** puts a button for each value of the selected column beside the table. One click shows the rows with that value. Hold **Ctrl** or **⌘**, or turn on **Choose several**, to choose more than one. Each button says how many rows it has, and values that the other filters leave without rows are pale. A summary or chart that is open follows. **Show all** takes the choice back. Slicers belong to the window and are not written into the file. Slicers that Excel made stay in the file but are not shown here.

**Insert → Large number…** shows one number of the selected cells in large letters: their sum, average, count, smallest or largest value, or a single cell. It can say how far it is from other cells, such as those of last year. Excel has no chart of this kind, so **Put into the sheet** writes the name and the number as cells with formulas, beside the table or at the selected cell. They follow the sheet here and in Excel. In a chart of a summary, choose the kind **Number** and save it as a picture.

**File → Settings of this file…** says how numbers and dates are typed and shown in one spreadsheet: with a decimal comma or a point, a sign between thousands, and the order of day, month and year. With a decimal comma, `1.234,56` becomes the number 1234.56, and `1.5` stays a text. A year needs four digits. The file keeps its values, so other people see them in their own form. Formulas keep the decimal point, as in `=ROUND(A1*1.5,2)`. The summary, slicers, lists of values, printing and exports also show the form of the file. The status line shows an example while another form is chosen. A copy that you save here starts with the same form.

The same window can let an Excel file calculate only when you ask for it. Formulas then keep their earlier results, are marked, and the status line says how many wait. Choose **Data → Calculate now** or press **F9**. The workbook keeps this setting, and Excel follows it. Saving always calculates first.

**Ctrl+F** (**⌘F** on Mac) finds a value. Filter from a column heading. **Original order** removes the sort. Choose **Export** for the selected cells, the visible rows or the whole sheet. All rows and columns includes hidden data. Check the selection before sharing. A table export keeps values. Use **Save a copy** to keep workbook formulas and formatting.

In **Clean**, preview changes before applying them. **Combine and reshape** can group similar spellings, turn columns into rows and back, match a column in another table or join files with the same headings. Change a step, move it up or down and choose **Preview steps** to check the result. **Save clean copy** writes a new CSV. **Reuse last steps** asks for any other files again.

To change how a file is read after cleaning, undo the cleaning steps first. Choose **Compare** with a range selected. After checking the second table, use **Back to sheet** to return to the same selection and filters.

## Updates

**Before upgrading from 1.3.0 or 1.3.1**, [save important Browser drafts and sent articles as files](#browser-and-writing-assistant) and close Browser. Your Browser setting and saved bookmarks carry over across updates.

Open **Settings → Updates** to check for a newer version by hand. QuireHut contacts GitHub Releases only when you ask, or once a day if **Check automatically** is on. Both network options are off by default. **Download in the background** downloads an offered update while you keep working; you still choose when to install it.

The section shows the new version and its release notes, download progress and **Cancel**. Before installing, QuireHut checks that the update is genuine, asks you to confirm, and stops if a running job, transfer or unsaved change would be lost. If QuireHut asks you to check your work, save it and try again. The download stays ready until you quit QuireHut. Local Browser trials don’t offer installation.

**Install and restart** keeps your settings and leaves your files as they are. If an update fails, follow the message on screen. If QuireHut says the drive could not confirm the change, the new copy may already be in place. Check the drive before restarting. Use **Help → Update Settings…** (⌘⌥U on Mac, Ctrl+Alt+U elsewhere) or **Help → Check for Updates…** (⌘⇧U on Mac, Ctrl+Shift+U elsewhere).

A cancelled download stays cancelled until you press **Download update** or a newer version appears. QuireHut checks for free disk space before it downloads and before it installs.

GitHub sees your IP address when QuireHut checks for an update or downloads it. No account is needed. Your files, history and settings are never sent. Turn off **Check automatically** to stop automatic checks and background downloads.

## Files

In the rename list or the list of files to pack, focus a file and press Space. Use the arrow keys to move through your selection and Escape to close the preview. QuireHut opens one preview at a time. Sound and video stay silent.

Review the destination and the listed names before confirming a replacement. Review again after changing the folders, list or conflict policy. **Stop after this group** finishes the current group of up to 16 files. Reopen the same list and review again to continue.

Every change is shown first, and nothing happens until you agree.

- **Rename:** find and replace, numbers, dates or a pattern for many files. **Undo last rename** takes it back. If a rename is cut off, the old names are put back when QuireHut next starts, or before the next rename in that folder. A newer file with an old name is never written over; the other one is kept beside it with a number. At the next start, a message says what was put back.
- **Compare and sync:** see what differs between two folders, then update the second one or both. Files are only deleted when you ask for it and confirm it again. Changing a folder or a choice clears the preview, so press **Preview** again before **Sync**. A sync preview lists every deletion and conflict; other long lists show more when you ask.
- **Pack and open** ZIP, TAR and TAR.GZ. Files keep the date they were last changed, so whoever gets the archive can see it. 7z can't be read or written. A password is used once and not kept.
- **Offline transfer:** make a list of files with their checksums, then copy the files to another folder, each checked against the list. **Open a saved list** to use it later or on another computer. Files in the destination that match the list count as verified. To check a folder you received, choose it as both source and destination and press **Review**. A file counted as verified is read again every time. If the copy was changed or deleted, or you choose another folder, it is copied or reported again. The window shows how many files were in conflict, skipped or could not be copied.

To copy a card or a drive, use [Copy files safely](#copy-a-card-stick-or-folder-safely).

## Developer Tools

Open **All tools → Developer Tools** to use tools such as **JSON Studio**, **Text & Encoding**, **Logs & .env Compare**, **HAR & JWT Inspector**, **Email Sandbox**, **QR & Barcodes**, **Design & Web Helpers**, **Dev Utilities** and [**API Studio**](developer-tools.md#api-studio).

Choose **Pin tools** to put your most useful shortcuts first until you close QuireHut. In any Developer Tool, including **Email Sandbox**, choose **Expand workspace** at the top right for more room. Choose **Restore workspace** or press Escape to return.

In **Settings → Privacy**, check whether API Studio allows requests to other servers and whether QuireHut checks for updates automatically. To change where requests can go, open **Connections** in API Studio.

Open [JSON Studio](developer-tools.md#json-studio) to work on one set of data. Choose **Load example** to try it. Switch between views without losing the input. **Review fixes** shows proposed changes before you accept them. **Save…** writes the result to a file you choose. In **Table**, choose **Open in Spreadsheet Studio**, **Create sample data**, **Show original data** or **Send sample email** into a running local Email Sandbox project.

To check a reply from API Studio, choose **Open in JSON Studio**. Recognised secrets are covered in the copy. Check unfamiliar fields yourself. If you have work in JSON Studio, choose whether to keep it or replace the input. In **Table**, choose a list of records and check **Sheet types** before opening a spreadsheet. Beside the checks of an answer, choose a schema you saved under a name, or paste one, to read in plain words whether the answer fits it.

When an answer links to the next pages, choose **Collect all pages** to gather them into one table. Gathering stops at 50 pages or 100,000 rows. A note says where it stopped, and the rows gathered so far stay in the table.

In JSON Studio, a schema can list the values a field may take, and the check names a value that is not on the list. While you write, the studio suggests the names and values that the schema asks for where you are typing. Fold several regions at once to read a long document. If you leave with unfinished work, the studio offers it back the next time you open it. Give a schema a name and choose **Save** to keep it on this computer, and choose it under **Use a saved schema…** to use it again.

In **Request → Headers**, choose **Omit session cookies** to try one request without reading or updating stored cookies. A cookie you type into a header still goes out. Reopening the project resets this choice.

In **Mock server → Recent requests**, check which route answered. When a condition failed, the list shows its number and where to look, without showing its value. A route can answer with a list of answers in order, so the second and third send see the answers that follow. Choose **Reset scenario** to start the list over.

In **Live**, select messages and choose **Run check**. **Save report** keeps the results without message text, addresses or check values. You cannot replay a message with covered fields. **Save selected messages with text** can include private information. Check the messages before sharing them.

In **Run folder**, choose **Check dependencies** to see which values a request needs. **Fresh values per row** gives each row a new identifier and time for its requests. Put `chain.uuid` or `chain.timestamp` inside double braces to use them. A step can wait for a chosen status, checking again for up to a minute, and can run only when an earlier step of the same row answered with the status you chose. **Review report** shows the selected attempts before you save them. If a write says **May have been applied**, check the server before choosing to repeat it. A status with an incomplete answer means the server replied, but QuireHut could not check the whole body.

In JSON Studio, choose **Convert → Other format → Transform**. Select a list and choose **Add step** to expand a nested list, unpack an object or remove a field. For example, expand order items to keep the order number on each item. Empty lists produce no rows. Check the counts and choose the fields to keep or rename. **Copy recipe** copies the choices without the records. Check field names before sharing.

Choose **Sample data** to make examples from a local schema or template. Keep the same seed and settings to repeat the result. Review the preview before choosing **Use as input**.

[Text & Encoding](developer-tools.md#text-encoding) shares tabs with [Dev Utilities](developer-tools.md#dev-utilities). Under **Options**, choose how to read or save older text files. Use **Save input as…** to change the encoding alone. [Logs & .env Compare](developer-tools.md#logs-env-compare) and [HAR & JWT Inspector](developer-tools.md#har-jwt-inspector) share another row. Open a large log in sections, then choose **Save all matches…** to include the whole file in the search. In **HAR & JWT Inspector**, paste the shared key of a token to check its signature. The check covers tokens signed with one shared key (HS256, HS384 and HS512), and the key is used once and never saved. Tokens signed with a pair of keys are named as not supported here. Check sensitive details before sharing a result.

To copy a test email into a note or document, open the message and choose **Dev tools → Send to** (copies plain text only, without headers or attachments). To [preview a test email](developer-tools.md#test-emails-locally), open **Email Sandbox**. To [make a QR code](developer-tools.md#qr-barcodes), choose **QR & Barcodes**. Use **Check image** to read a saved code from a picture. For [printable labels](developer-tools.md#plan-a-batch), choose **Batch**, review the layout and choose **Export PDF…**. [Browse all Developer Tools](developer-tools.md).

## Capture

A recording goes on when you close its tab. Wait until it is saved before you close QuireHut. Cancelling discards that take. A new recording starts from the beginning.

- **Screen picture.** Press **Take a screen picture** and choose what to share when the system asks. **Save picture…** keeps it.
- **Recording.** Turn on **Record the microphone** for your voice, then **Start recording**. You can pause, stop or cancel. A recording is stored in segments and can use the free space on the disk, leaving a reserve. If the finished file cannot be saved, those segments stay so you can try again or discard that take. Save it before closing the application.
- **Picture.** **Open a picture…**, then **Annotate or redact** (use **Solid** to remove what is underneath), **Read the text**, pick a colour or measure. Choose **Area** to drag a rectangle, then save or annotate only that part.
- **On Mac**, a missing permission is the usual reason that no picture arrives. Allow QuireHut under **Screen & System Audio Recording** and open it again. If a request is refused, check **System Settings → Privacy & Security**. Look under **Microphone** or **Screen & System Audio Recording**. If you cancelled the request yourself, you can simply try again.
- **On Windows**, **Record only an area** lets you draw the area after choosing the screen or window, and **Record computer sound** adds what the computer plays. The page says whether that sound is really being recorded. These two are not available on macOS or Linux.
- **On Linux**, recording needs the GStreamer “bad” and “libav” plug-ins and the desktop's screen sharing. A recording can't play in the window, and needs **Repair** before trimming or converting.

## When something is missing

| Message | What to do |
| --- | --- |
| This older or rarer format can't be read | Files ending in .doc, .xls, .ppt or .odp. Save them as .docx, .xlsx or .pptx in the program they were made with |
| A language for text recognition is missing | Add its file in Settings, Text recognition |
| A video is stored as HEVC | Choose Original to copy it into another format, or extract its audio. To convert or trim it, record with the phone's setting for the most compatible format |
| HEIC can't be opened | This computer has no support for iPhone photos in HEIC format. Export the photo as JPG from your phone |

## Your data

Temporary results use a private folder. Recovery copies can outlive a session, depending on the tool and your settings. **Settings** can clear them now. If QuireHut closes unexpectedly, unsaved decisions from comparing two tables are offered on Home; opening them compares the same data again and applies them. Saving an Excel or JSON report, closing the tab or turning off **Keep unfinished work** removes them. **History** lists the files you opened and saved, including spreadsheets, Word documents, videos and recordings. Developer Tools adds ordinary files such as text and JSON, and leaves out settings files such as .env. You can open them again, remove one, clear the list, or turn it off under **Settings**, **Privacy**. Clearing does not securely erase a disk or backups.

### Recovery and sync safety

Closing the main window or choosing **Quit** checks for unsaved work and running tasks. On Linux and Windows, use **File → Quit QuireHut** or Ctrl+Q. On Mac, use ⌘Q. If a warning appears, choose **Keep open** to return and save. **Close anyway** confirms discarding the listed work. Asking to quit again does not confirm it for you.

If the main window stops answering when you try to quit, choose **Wait** to give it more time or **Cancel** to stay open. **Force quit** stops running work and can lose unsaved changes. Only existing recovery copies can be restored. If the window starts responding again, quit normally.

An open Browser asks about its own drafts, downloads and websites with unsaved changes. **Keep open** cancels quitting. **Send to Studio** sends only the Browser draft and keeps Browser open; review and save the new document before asking to quit again. Text you typed on a website is not transferred.

If Browser hasn’t answered after three seconds, choose **Wait** to give it more time or **Cancel** to stop the request. **Force close Browser** stops downloads and can lose unsaved work. QuireHut stays open. Reopen Browser to check the last saved draft, if any, before trying to quit, disable Browser or reset features again.

If Browser loses contact with QuireHut, choose **Keep open**. Copy your writing, paste it into another document and save it before closing Browser. The clipboard may clear when Browser closes. **Return to QuireHut** and the Studio commands disappear. The disconnected window can no longer save recovery copies. Close it before opening Browser again.

When **Keep unfinished work** is on, Home offers individual scanned pages from an interrupted session. Open **Recent captures** for recordings. No scan or recording runs again automatically. A recording that was cut off may not play. Turning recovery off clears edit and scan recovery copies.

If QuireHut cannot clear all the copies, it tries to restore your previous setting. It cannot bring back copies already removed. Save open work before trying again.

An unexpected shutdown leaves retained recovery copies for the next start when **Keep unfinished work** is on. Recovery is not a saved file and may not include the latest change. Save important work yourself.

With **Keep unfinished work** on, Home also offers unsaved picture edits and the fields of a form you were building. Choose **Open with changes** or **Discard**. The original has to be where it was and unchanged. **Undo** right after opening returns to the original.

A mirror checks that it can read the source and makes copies before deleting files. Review any skipped files or conflicts. If the folders changed, compare them again. For archives, clearing the selection means **Extract all**.

If the first folder holds only hidden or system files, nothing is deleted from the second. Check the names and reasons in the sync preview. Deleting more than half of either folder needs separate confirmation.

For ambiguous reconciliation dates, choose the date order for each table. Check unresolved dates before accepting the result.

## Browser and Writing Assistant

Browser is a separate window that opens websites as they are, with tabs, bookmarks, downloads and sign-ins. It is a **Preview**. It works on Linux, and on a Mac with macOS 14 or later. On Windows and on older Macs, Browser keeps your bookmarks and opens websites in your default browser.

New profiles start with Browser **Off**. Open **Settings → Manage Features** and choose **Enable** to add **Browser** to **All tools**. When you update QuireHut, your saved Browser choice (enabled or off) carries over automatically. Versions 1.3.2 and 1.4.0 turned Browser off, so you may need to turn it on again.

If you disable Browser in **Settings → Manage Features**, QuireHut removes **Browser** from **All tools** while keeping your bookmarks, tab addresses, site choices, sign-ins and any retained draft on this device. Choose **Enable** anytime to bring it back.

**Before upgrading from 1.3.0 or 1.3.1:**

1. In both versions, Browser drafts last only while the window is open. Choose **Copy draft** and paste the text into a document, or choose **Send to Markdown Studio**. Save important drafts and any articles you sent to Markdown Studio as files. Sending alone doesn’t save a file.
2. Close Browser before installing the update.

Your bookmarks and saved tabs stay when you update.

Writing Assistant remains available independently. Enable **Writing Assistant** in **Settings → Manage Features**, select plain text in Markdown Studio’s source view and choose **Rewrite**. The edits use rules on this computer.

### Open a website {#try-browser-on-linux-or-windows}

Once Browser is enabled, search for **Browser** on Home or open it from **All tools**. The separate window starts on a local new tab. Choose **More → Return to QuireHut** to bring the main window forward.

Type an address or a few words into the address bar and press Enter. Typing sends nothing. A website opens at once, and a search sends your words to the search engine you chose. If the words look like a password or a key, Browser asks first, and **Don’t send** is selected.

Use the up and down arrows to move through your bookmarks, recent history and open tabs. Click a suggestion or press the right arrow at the end of your text to accept it. Escape restores the address.

Choose **More → Browser settings** to change the search engine or the theme, or to search for a setting. Use **More → Zoom** to change the size of a page. Browser remembers the size for that site outside private tabs.

**What websites can do here.** Websites run as in other browsers. They can store cookies, play media and connect to other services. Browser always blocks the camera, the microphone and reading your clipboard. A site asks before it uses your location or shows notifications. No website can reach your own computer or the devices in your home or office network.

**If a website does not work,** choose **More → Open in default browser…**. Check the displayed address first. It may be shorter, because private details are left out. Your sign-ins stay separate there.

These things do not work in Browser yet:

- Video calls and anything else that needs a camera or microphone.
- Passkeys on a Mac.
- Films and series with copy protection, as on most streaming services.
- Addresses on your own network, such as a router or a printer, and addresses made only of numbers.

Nobody has tried signing in to a Google account yet. Google may refuse it. Use your default browser for that.

**On Linux,** websites need three parts of your system: WebKitGTK 4.1, bubblewrap and xdg-dbus-proxy. Many desktops have them already. The download does not contain them. If one is missing, Browser names it and offers your default browser. Install it with the software app of your system. On Ubuntu and Debian, this command installs all three: `sudo apt install libwebkit2gtk-4.1-0 bubblewrap xdg-dbus-proxy`.

### Profiles and private tabs

A profile keeps its own cookies and sign-ins after you close Browser. You start with **Personal**. The round button with a letter, beside **More**, shows the profile. To keep work apart, choose it, then **Add profile…**, and give the profile a name. Choose the button again to open a tab in another profile.

To sign out everywhere in a profile, choose the bin beside the profile, **All site data** and **All time**. You can also remove just cookies or cached files. On Linux, only cached files offer shorter time ranges. To remove data for one site, choose the symbol beside its address and check the site name. This includes its subdomains. On Linux, this can also sign you out of other sites in the same profile.

Save your work first. All website tabs in that profile go to sleep and lose unsaved text. Bookmarks, history and downloaded files stay.

Choose **More → New private tab** for a tab that leaves no cookies, history or bookmarks. Private tabs share one temporary session, which ends when you close the last one. Files you download stay. The site and your network can still see your visit. Writing Assistant is not available there.

### Save a download {#save-a-download-in-the-linux-preview}

Files go straight to your **Downloads** folder. An existing file is never replaced; the new one gets a number. Open the download button in the toolbar to see progress, **Cancel** a file or choose **Show in folder**. You can download several files at once.

On Linux, opening a PDF link downloads the file. Look for **PDF saved** in the toolbar. On a Mac, right-click a link or image and choose **Download Linked File** or **Download Image** when offered.

Browser marks the file as coming from the internet, so your system can warn you when you open it. Browser never opens a file by itself, and **Done** does not mean that a file is safe.

If a download stops, choose the link on the page again. Browser cannot continue a half-finished file. Closing Browser during a download asks first.

To give a website a file, use its own upload button. Your system’s file window opens. The site may receive the file as soon as you choose it.

### Keep a page as a file

Choose **More → Save page as PDF** to keep the page in your Downloads folder. The PDF has pages of paper and can look different from the website. For a picture, choose **What you see** beside **Capture** in the same menu. On a Mac you can also choose **Whole page**. A very long page may only fit in a PDF.

When the file is ready, open the list of downloads and choose **Open in QuireHut** to work on it in the PDF or picture tools. The same button appears for every finished download that QuireHut can open. Browser never opens a file by itself.

If you moved or changed the file, choose **Open** in the main window and select it again. Browser won’t open a replacement with the same name.

### Tabs and bookmarks

Choose **+** for a new tab. To open a link in another tab, right-click it, or hold Control (Command on a Mac) while you click. The new tab uses the same sign-in. Windows that a site opens for a sign-in also appear as tabs.

Right-click a tab to duplicate, pin, mute or move it. While a tab plays sound, the command bar also offers **Mute all tabs**. A small sign shows which tab plays sound. Drag a tab to move it. Choose **Reopen closed tab** to bring one back, or pick one of the last closed tabs on the new tab page.

If a site warns about unsaved changes, Browser asks before it closes the tab or opens another page. **Stay** keeps the page open. Some sites never warn. Save your work on the site first.

Use the star to bookmark a page. Choose **More → Bookmarks and history** to search bookmarks and visits. History starts off in each profile. **Record history this session** forgets visits when Browser closes. **Keep history on this device** saves the listed visits and future ones in this profile.

Remove one address or all visits to a site, or choose **Clear history** for the last hour, the last 24 hours or all time. Each address appears once, at its last visit. **Clear all history** also removes the saved tab list and recently closed tabs across profiles. **Stop and clear history** turns recording off for this profile and leaves those tabs alone.

Browser leaves private details out of everything it keeps. An address with a question mark, a long code or a sign-in in it is not kept in full. The star then saves the start page of the site and says so. A tab that Browser offers next time opens that start page too, and a closed tab with such an address cannot be reopened.

If an older bookmark may contain private details, Browser hides it. You can still open the other bookmarks. The list becomes read-only to keep the original intact.

On a new tab, **Add shortcut** saves a bookmark. Drag shortcuts to reorder them, or right-click to edit, move or remove one. Choose **Customize new tab** to start with a blank page or to hide favorites and recent pages.

To find your tabs again after closing Browser, open **Browser settings** and turn on **Offer open tabs next time**. The next window then offers them, and each one loads only when you open it. Private tabs are left out. The choice starts off. Turn it off to remove the list and stop saving tabs. Clearing all history removes the list too, but Browser saves open tabs again while the choice stays on.

If Browser says the saved tabs changed elsewhere, copy any new addresses you need and reopen Browser. Restore or dismiss the previous list before saving a new one.

### Put tabs at the side or in groups

Right-click a tab and choose **Tabs at the side**, or use **Browser settings**. Drag the edge to change the width. A narrow strip shows only symbols. On Windows the tabs stay on top.

To make a group, drop a tab on the middle of another one, or right-click a tab and choose **New group with this tab**. Give the group a name and a colour. Click its name to fold it, and drag it to move all its tabs. **Close and keep** asks before closing the tabs and putting the group on the new tab page. Save your work first. Browser keeps the addresses, not what you typed on the pages. One click brings the group back. Only the first tab loads, and the others load when you select them.

A group holds tabs of one profile. Private tabs, pinned tabs and local projects cannot join. A kept group saves shortened addresses, like bookmarks. The menu says so before you close the group, and Browser leaves a tab open when its address can’t be kept. Kept groups stay when you clear history. They go when you erase all site data of their profile for all time.

### Find anything from one field

Press ⌘⇧K on a Mac or Ctrl+Shift+K to open the command bar. It finds open tabs, groups, bookmarks, the last 100 recorded visits, closed tabs and commands. It searches only on this computer. Use the arrow keys and Enter, or Escape to close it.

### More room for the page

Press ⌘⇧D on a Mac or Ctrl+Shift+D for the compact view. One line with the name of the site stays above the page, so you always see where you are. Point at it to bring the bars back, or press ⌘L or Ctrl+L.

### When a page doesn’t load

A bar under the address says what went wrong, such as a typing mistake in the name, no connection or a certificate that is not valid. Browser never opens a page with a bad certificate. If nothing else was open in the tab, choose **Open in default browser…** there. Otherwise the page before stays in view, and **Open in default browser…** under **More** is for that page. Press Escape to close the bar.

### Read two tabs side by side

Open two tabs, then choose **More → Split view**. Both pages stay in view. Drag the line between them to give one page more room, or double-click it for two halves. **Swap panes** changes their sides and **Close split** returns to one page. To open a link there at once, right-click it and choose **Open Link in Split View**. The toolbar belongs to the current tab. To use it for the other page, choose its tab. On Linux you can also click that page. A private tab can only be paired with another private tab.

### Darken a page

Choose **More → Darken page** to darken the current site. Browser remembers the choice for that site only. Pictures keep their colours, so a dark logo can be hard to see. The contrast theme leaves pages as they are. Private tabs do not offer this. To remove a saved choice, open **Bookmarks and history** and look under **Site preferences and permissions**.

### Continue in Markdown Studio

Choose **More → Send to Markdown Studio** to open the text of the page as a new Markdown document in the main window. It is taken from the page you see, without loading the page again. The document includes the address only when that is safe to save. Check the text and the file name before sharing. You can also send a draft from Writing Assistant. Private tabs cannot send anything.

If Studio doesn’t confirm the transfer, choose **Retry** in Writing Assistant or **More → Retry sending to Markdown Studio** for a page. After confirmation, choose **Show in Studio** for a draft or **More → Show in Markdown Studio** for a page. This returns to the open document without replacing your edits.

If you’ve moved to another page in the same tab, choose **More → Retry previous page in Studio**. Browser sends the text it kept from the earlier page. If Studio already opened it, choose **Show previous page in Studio**.

Until Studio confirms a recovery copy or you close the document in Studio, Browser keeps the tab awake and won’t erase its profile’s site data. Closing the tab, its group or the window asks before discarding Browser’s copy of the page text.

If you close the Studio document, Browser won’t reopen it. Copy your draft or edit it to send a new version. Reload a page to send a fresh copy.

Some pages change shape on the way. Code keeps its line breaks. Table captions appear above the table, and merged cells become blank cells. If a few rows are much wider than the rest, you may see a list instead of a table. Pages without readable text, such as a map or a game, send nothing.

With **Keep unfinished work** on, Browser reports whether Studio has a recovery copy. With it off, save the document before you close it.

In Markdown Studio, select words in the source and choose **Send to** on the bottom bar. Choose **Notes & Reminders** or **Document Studio** to copy just those words.

### Keyboard shortcuts in Browser

Use Control on Linux and Windows, and Command on a Mac. They also work while a website has the keyboard.

| Shortcut with Command or Control | Action |
| --- | --- |
| L | Go to the address bar |
| T or Shift+N | Open a normal or private tab |
| W or Shift+T | Close the tab or reopen a closed one |
| R or Shift+R | Reload, or reload everything afresh |
| F | Find text on the page |
| D | Bookmark the page |
| H (Y on a Mac) | Open bookmarks and history |
| J | Open downloads |
| P | Print the page |
| Shift+A | Find an open tab |
| Shift+S | Open or close the split view |
| Shift+K | Open the command bar |
| Shift+D | Turn the compact view on or off |
| 1 through 8 or 9 | Select a numbered tab or the last tab |

On a Mac, press ⌘[ to go back or ⌘] to go forward. To use the trackpad, turn on **Swipe between pages** in **System Settings → Trackpad → More Gestures**.

In **Find in page**, press Enter for the next match and Shift+Enter for the one before. Escape closes it. [All Browser shortcuts](shortcuts.md#browser)

### Manage memory

Use the down arrow at the end of the tab strip to search open tabs by name or site. A check mark shows the current tab. Press Enter for the first match or Escape to cancel.

Open **More → Tabs and resources** to see all tabs. Right-click a tab and choose **Put to sleep** to free its memory. It loads its page again when you select it, and text you typed there can be lost. A tab that plays sound, downloads a file or is pinned cannot sleep.

Tabs do not go to sleep on a timer. Browser asks before putting a tab to sleep. Choose **Keep awake** if you still need to save your work. When you wake a tab, Browser tries to return to the same place on the page.

### Test a local project on Linux

This is for developers and works on Linux only. Enable Browser explicitly in **Settings → Manage Features**.

1. Run a trusted local HTTP project. Its first page must be HTML and each response must include the header `QuireHut-Project: allow`. To try the included development fixture, run `python3 scripts/browser-fixture.py` from the source folder.
2. Enter the printed address in a normal Browser tab. Check the project and port before choosing **Open isolated session**. This sends the first request. The page can run scripts and make requests to that project.
3. In the fixture, choose **Admin**, then **Open another session**. Review the same address again and choose **Student** in the new tab. Use **Reload** on the test page to check the sign-ins. Sign out of Admin and verify Student stays signed in.
4. Save any work before closing a session. Closing the tab ends its temporary sign-in. Stop the test server with Ctrl+C when finished.

Use fictional accounts. The project header cannot prove the identity of a local service. Close the tabs before you reuse a server port. Same-origin WebSocket connections require the opt-in header on the upgrade response too. Downloads and file selection stay off in a local project.

### Rephrase a selection

To rewrite text without Browser, enable **Writing Assistant** in **Settings → Manage Features**, select plain text in Markdown Studio’s source view and choose **Rewrite**. The following steps need Browser to be enabled.

1. Enable **Writing Assistant** in **Settings → Manage Features**. Open a normal new tab in Browser and choose **More → Writing Assistant** for a draft. You can pin the pen to the toolbar in **Browser settings** on wider windows.
2. Select the words you want to change. Right-click and choose **Rephrase**, or choose **Rewrite** in the draft. Check **Original selection**.
3. Choose **Basic edits** for simple offline English edits. For local AI, choose **Local Ollama** and enter a model name already installed in your running service. Only use a local service you trust. It could pass your text on.
4. Choose **Generate**. Check names, amounts, links and dates. Edit the suggestion, choose **Regenerate** for another attempt or **Cancel** to keep your text.
5. Choose **Replace** to change the selection. Use **Undo** to restore it. **Copy** lets you use the suggestion elsewhere. You decide when to send your reply.

On Linux you can also select words in a plain text box of a website and right-click to rewrite them. Check the result, because this is new. Rich editors, private tabs and fields for passwords or payment are left out. On a Mac, write in the Browser draft and copy the text to the website.

**Keep unfinished work** lets Browser keep one local draft as you type and after a pause. It can’t recover a temporary draft from 1.3.0 or 1.3.1. Check the recovery message. If a different draft is already saved, recovery pauses to protect both copies. Copy the text you need before choosing **Replace saved copy with this draft**. **Retry saving** tries again after an error. Turning recovery off stops new Browser draft copies but leaves an earlier copy unchanged. **Discard and close** can remove the matching recovery copy, even if you restored it from a previous session. Save important text yourself; text you typed on a website is not recovered.

**Manage Features** can disable either tool independently. Disabling Browser or choosing **Reset feature settings…** asks an open Browser to close first. **Keep open** cancels the change. Only the local copy of the **Browser guide** can be removed and reinstalled offline. Its original stays in the application.
