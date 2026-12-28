# Privacy and local storage

QuireHut processes documents on your device. It requires no account and includes no advertising or usage analytics. You decide which files to open, where to save results and whether to check for updates.

File tools work offline after installation. QuireHut is free to use under the [Apache 2.0 licence](https://github.com/golam-sorwar/QuireHut/blob/main/LICENSE). You can [inspect the source](https://github.com/golam-sorwar/QuireHut) and read the [security policy](https://github.com/golam-sorwar/QuireHut/blob/main/SECURITY.md).

## Before opening sensitive material

- Review **Settings → Privacy**. Turn off history if you do not want recently used files listed. Turning history off asks QuireHut to clear the existing lists. If removal fails, entries may return when you turn history back on.
- Review **Keep unfinished work**. Turning it off trades crash recovery for less retained data. Review existing recordings in **Recent captures** and discard unwanted local copies. Changing the setting does not remove previously retained captures.
- Choose a destination you control. A folder synchronised by your operating system or another program may upload the files you save there.

## What can remain on disk

| Feature | What to check |
| --- | --- |
| QuireHut Computer Care | A saved warning choice and a login reminder contain no app or file names. The tab can show device details, folder and file names, app names and icons, running names, startup entries, sizes, processor use and queue readings. Close it before sharing your screen. Similar-photo checks make temporary local copies. Blurred previews still contain picture data. The smaller map checks known locations. Turning on **Look at my folders** allows a wider check of names and sizes in your home folder and app locations on connected local drives. Visible labels, including large file names and drive names, may reveal personal information. A map reading alone cannot authorise opening or changing a file. The private document check uses names in a selected folder. Checking PDF text needs a separate file choice. File use checks can show app names. Backup checks may show a date. Changes this session holds actions and counts in this window. Downloads undo keeps a local record of the names and locations needed to return files. Ask Care matches your question on this computer. A report goes to the clipboard only when you choose to copy it. |
| [Computer Care permissions](help.md#choose-what-computer-care-can-check) | Folder and protected app data preferences are saved separately on this computer. A saved yes allows a check. On a Mac, **Permissions** looks for access to Desktop, Documents and Downloads or separately to Mail, Messages and Safari folders. It checks directory access and sends only a category and result to the page. It does not read messages. **Stop checking** changes the app’s preference. To revoke macOS access, change the system setting too. |
| Large file selection | For up to ten minutes QuireHut can keep file locations, sizes and dates in memory for the current map. Choosing the containing folder lets it check the selected files again before handing them to the requested tool. Opening or exporting a file can add it to your recent list if history is on. |
| Care Check | With **History** enabled, the last 24 checks can retain dates and totals for standard caches, browser caches and Recovery. No individual names are saved in these readings. Turning history off stops new entries. Use **Clear history** to remove previous readings. The **Ignore list** remembers source labels separately. |
| Developer & AI tools | A review can show local model labels and sizes. It leaves conversations and model contents alone. |
| Saved readings | **Save totals** keeps the time, file count, total size, available space and whether you included subfolders. File and folder names stay out of these readings. Remove individual readings in **Track folder size**. |
| Check before sharing | The inspection can reveal that a photo contains a location or that a document has signatures. Leaving the check clears the comparison. |
| Background checks | If enabled, QuireHut saves your schedule and warning settings and resumes on launch. Up to 20 checks stay in memory. Turning checks off, changing the schedule or quitting clears them. Warnings can appear in the app and tray menu. The tray can also show memory, power and current work. |
| System Cleanup | Recovery keeps moved files on the same drive, along with a record of the original locations and any copy kept in place. These can reveal personal information and survive a restart. Restore batches from **Open Recovery**. Only standard and browser cache batches offer permanent deletion. |
| Browser checks | The cache check uses standard profile locations, file names, ages and sizes. It leaves cookies, passwords, browsing history and saved sessions alone. Cached files can contain private material, including while held in Recovery. The site reset guide uses only your answers. |
| PDF reading places | With file history on, QuireHut stores a file location, a check of its contents, marked pages, notes and the last page read on this computer. The PDF stays unchanged. Replacing a PDF in QuireHut carries the notes forward. After an outside change, you choose whether to keep earlier notes. **Clear private notes** and turning off file history both remove these records and any older notes saved by name. If there are notes, you see the counts and can cancel first. Damaged notes are deleted only after you confirm twice. |
| History | Recent file entries can reveal names and locations. Removing an entry leaves the saved file in place. |
| Recovery | Draft text, pasted table rows, edits, scans and recordings may remain locally. Sensitive-data detection is imperfect. Review [recovery settings](help.md#your-data). |
| Developer Tools | JSON Studio and Text & Encoding remember appearance preferences. A saved [pipeline preset](developer-tools.md#text-encoding) contains its name and settings. Input text stays out of the preset. Check text before copying or saving it. Since version 1.0.0, [logs and settings](developer-tools.md#logs-env-compare) keep recognised secrets hidden in ordinary copies and saved reports, even after you reveal them on screen. Older versions can include revealed values. Review each report. A Wi-Fi picture, copied text and printed labels can contain passwords. **Save all matches…** in Log Filter includes matches outside the displayed section. |
| Email Sandbox | Test messages and attachments stay on this computer until removed by you or your [storage settings](developer-tools.md#mail-projects). Other programs on this computer can read or change mail while the local service is running. Use made-up messages. |
| Clipboard and exports | Copies can remain in clipboard history, backups, shared folders or other applications after you close QuireHut. |

**Privacy → Review recent list** shows a count. After you clear the list here, QuireHut keeps one undo copy in memory. Restore it before quitting. Discarding the undo copy, removing entries in History or turning history off ends undo. Restoring keeps newer entries and can fail if the combined list would exceed 200 entries.

The app review looks at names in standard locations and can display publisher, size and recorded use where available. It can match a data folder to a current or earlier app label without displaying unrelated folder names. Leaving the panel clears the two readings. A privacy comparison you choose to keep also clears when you leave its panel. A saved job speed remains in Settings.

App removal uses macOS Trash, Windows Installer or Flatpak when supported. These tools can leave their own records or files outside QuireHut. Uninstalling an app does not guarantee removal of its data. QuireHut’s separate leftover check looks for older cache entries in specific known layouts. The check can recognise an isolated cache for a verified Flatpak installed for your account. Those files may still contain private material after you move them to Recovery.

Clearing history or deleting a file does not securely erase a disk or its backups.

## Network access

File tools keep working offline. You control these optional connections.

- **Browser preview** starts with a local page. Typing sends nothing. Confirming a page or search can share your address, search words and normal connection information with the selected site or search engine. It may keep them. The text reader does not load site scripts, cookies or external images. Opening your usual browser uses its own settings and may contact other sites. Each reader keeps its Back and Forward list in memory while open. Browser can reopen up to 20 recently closed eligible addresses during this session. Optional session history starts off. Clearing history also clears recently closed addresses. Bookmarks persist in your local Browser data folder until removed. Saved addresses omit queries and fragments. A path can still contain private information. Private reader tabs skip bookmarks, recent history and reopening. They do not hide requests from the site or your network.
- **Writing Assistant** starts off. The offline demo and Markdown rewrites stay in the application. In Browser, **Local Ollama** sends your reviewed selection, writing instruction and model settings to the service on this computer when you choose **Generate** or **Regenerate**. The service could store or forward them. Avoid sensitive information. QuireHut does not save a prompt history. Browser drafts are temporary. Other applications may be able to read text you copy.

- **Checking for updates** and **downloading an update** contact GitHub Releases. GitHub receives normal request information such as your IP address. Both **Check automatically** and **Download in the background** start off under **Settings → Updates**. Your documents are never sent with these requests. [How updates work](help.md#updates).
- File tools work locally. The release checks exercise local tasks. They cannot rule out every connection attempt on every system.
- [Email Sandbox](developer-tools.md#email-sandbox) works only on this computer. Start it yourself or turn on **Start automatically with QuireHut** for a project. It answers this computer only, never delivers a message and never checks online blacklists. Choosing an outside link copies the address without opening it.
- This documentation site uses GitHub Pages. Search runs in your browser. The [download page](start.md) uses local browser information to highlight a likely operating system. You choose the installer. The site includes no third-party analytics. GitHub serves the pages and receives normal web requests. [GitHub privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

## Share a file safely

Use solid redaction to remove sensitive content, save a new copy and reopen the saved file to verify it. Look for hidden details too, such as the author name, attached files and hidden text. If you ask for support, send a made-up example instead of the original.

[Technical safeguards, for IT](security.md) · [Report a security issue privately](https://github.com/golam-sorwar/QuireHut/security/advisories/new)

In the optional Linux project preview, choosing **Open isolated session** sends a request to your local server before Browser can check whether it opted in. Its scripts and forms can then send information to the same project. That server may keep or forward it. Each session uses temporary site data and skips bookmarks and history. Closing a session cannot remove information already saved by the project.
