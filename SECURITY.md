# Security policy

## Report a vulnerability

[Send a private vulnerability report to the maintainer](https://github.com/golam-sorwar/QuireHut/security/advisories/new). Sign in to GitHub and select **Report a vulnerability**. Avoid public issues, discussions and pull requests for suspected security problems.

Include the affected version, operating system, expected behaviour, observed impact and the shortest steps to reproduce it. Use fabricated examples. Remove personal details, credentials, private paths and document content from logs and screenshots.

If you accidentally exposed a credential, revoke or rotate it immediately. Never include the credential in your report.

## Notebook backups

The backup is an unencrypted ZIP. It includes saved Markdown with its original metadata and links, and supported notebook pictures referenced by those notes. It does not follow attachment links. The broker checks the reviewed file list and contents again, rejects changes and inspects the staged archive names and sizes before publishing to a new name. Treat the archive as private.

## Private reading records

Word table associations stay in the private reading records. A successful Word save issues a single-use receipt for eligible table positions. A separate command checks the receipt, destination, published digest, physical file identity and known source references. Replacing the document with identical bytes does not transfer the association. If the drive cannot identify the file, only the table values survive. No identifier is added to the Word file. Clearing history removes associations and pending receipts without deleting separate note links or changing saved documents.

The broker checks the opened file identity and matches its canonical path and SHA-256 digest before returning stored reading places. Equal names or equal bytes in another folder do not transfer a note. The page receives an opaque reference. Explicit renames inside the app update stored locations. The broker reuses a digest for an open file only while its identity, length and modification time match. A successful in-place save carries the record to the saved bytes. After an external change the reader sees only a count until they request the earlier notes. Earlier name-only entries need a decision before migration.

Reading records are local application data and may contain sensitive text and file paths. They are separate from PDF annotations. Clear private notes removes the stored records. Turning off file history also disables persistence. Both actions require confirmation if there are notes. The broker rechecks the counts and revision under the same lock used for deletion. Damaged records are never replaced by a new note, and are deleted only after a separate confirmation that matches the content reviewed. If the records are locked or access is denied, nothing is deleted. Neither case shows their content or location. The viewer excludes working copies from this store.

## Opening files from the desktop

The desktop accepts native paths and local file URLs. It rejects URLs with remote hosts and never downloads a document. Only file URLs are decoded. The broker still gives the page handles and sends documents to a worker for reading.

For an icon containing an opaque RGB PNG, the worker requires one matching size and checks the entry boundaries and picture dimensions before reading pixels.

## QuireHut Computer Care

Windows Storage settings use a fixed local destination. The page cannot supply a destination or arguments. Linux storage checks are plain text that a person may copy. QuireHut Computer Care never executes that text.

On macOS, the broker checks separate saved choices for personal folders and protected app data. These choices do not grant operating system access. A Permissions request selects one of two fixed scopes. Directory checks on a local home folder return status and category only. A successful sample cannot attest to Full Disk Access or every child. System settings shortcuts accept no supplied URL, and opening Full Disk Access requires an affirmative protected-data choice. Turning off checks leaves system permissions unchanged. Users can revoke access in system settings. An update may require another prompt.

Expanded discovery is read-only. App names, aliases, launcher labels, scheduling evidence and estimated sizes cannot authorise uninstall or cache removal. The broker bounds observation requests, keeps locations private and never runs a discovered command. Connected-drive entries are display only. Map selections cannot authorise changes. To open a selected large file through the folder shortcut, the broker checks its temporary identifier and requires a fresh native choice of the same immediate parent. It rechecks the local path, identity, size and modification time. Replacing the selection session or changing the access preferences invalidates previously issued identifiers. The optional login reminder stores one choice without a name or command.

The automatic map reads bounded metadata from known local roots. A saved folder opt-in enables the wider home walk and app discovery on connected local drives. Recognised protected locations on macOS require the separate protected-data opt-in. Hidden space groups measured areas. It can direct the user to a separate matching cache plan but cannot authorise removal. A positive external-drive signal grants no access. Native file-use checks return only bounded app labels and a display name for the selection. They do not close programs or eject drives. Backup checks return a source label and date when available. The results contain display labels and aggregates and confer no move authority. The read-only command line returns aggregate measurements without paths, names or cleanup plans. Ask Care can route to a screen but cannot invoke a change. Its cancellable review combines separate broker-issued plans. The broker rechecks source exceptions and reference folders before moving an item or permanently discarding a cache. Ignore entries contain recognised source labels. Progress events carry opaque identifiers and outcomes, with no paths. App and folder names are excluded from optional aggregate history.

The Downloads organiser checks selected top-level local files, binds moves to verified directory and file identities, and writes undo information before moving. Its private journal contains names and identity data. Changing a destination, replacing a file or occupying its old name can block a move or restore. It never removes folders. Project cleanup requires an explicit grant and selected build files with matching format and source evidence. Archive comparison requires separate read access to both folders. The session timeline holds no paths, file names or authority to undo. A separate PDF privacy check passes the explicitly selected document through the worker and reports categories.

Restores and final cache deletions are limited to the reviewed item identifiers. The broker serialises changes and Recovery reads with a profile lock. A stopped Unix deletion can be rolled back on the next Recovery review. The final Unix removal is name-based inside the private directory. A process with write access to that directory could interfere. A changed or unreadable object requires inspection. Windows uses a verified file handle for deletion.

The folder picker grants read access scoped to QuireHut Computer Care. Metadata review skips detected links and placeholders. A nested folder needs a token issued for a listed direct child, a live parent grant and a new identity check. The selected root can be protected against cleanup while its grant is live. Content comparison is a separate request. It reopens candidates under the granted root and checks identity before and after reading. Optional photo previews use private temporary copies and a dedicated worker. The page receives display labels and small previews. A storage provider may still fetch content for a mounted or synced location.

Archive checks use a separate folder selection. Saving a storage reading retains totals, time and the subfolder choice without paths or folder identifiers. A folder grant alone cannot authorise a move. Exact comparisons can supply scoped member tokens for a separate review with an explicitly chosen keeper. The broker also accepts a separate native selection of copies or a fixed set of recognised cache layouts in the current account. Plans are single-use. Personal copy consent expires after five minutes. Older cache readings remain reviewable. It rechecks identities, app activity and eligibility, and compares each selected copy byte for byte with the retained reference before a move. Cache locks are best-effort signals. Close applications using the cache before moving or restoring it.

Recovery stores files and receipts under the local application configuration. Receipts include original locations, identity metadata and any retained reference. Protect that directory and its backups. The broker writes and rereads a receipt before starting exclusive same-volume moves. It checks each result individually. There is no overwrite, recursive removal or cross-volume copy fallback. A failed operation may leave a partial batch. Restoration refuses occupied names. Permanent deletion requires a separately confirmed standard or browser cache batch. App leftovers, project files and extra copies are ineligible. File and directory checks cannot exclude all races with concurrent processes. Deletion provides no secure erasure.

The app inventory reads labels and metadata without running discovered programs or reading startup commands. Data-folder matches use process-local tokens. The management shortcuts open fixed system settings or folders. QuireHut does not edit startup entries. A separate removal review requires a unique inventory entry. The broker checks a short-lived, single-use plan and the exact confirmation name, then rechecks the installation. The Mac Trash action supplies the reviewed name on explicit confirmation. Windows Installer and Flatpak require typed confirmation. These checks do not authenticate the publisher.

- **macOS** uses a file reference and the system Trash API for eligible user-owned bundles. It checks the bundle and executable identities and looks for running apps. There is no recursive deletion fallback.
- **Windows** invokes the system copy of Windows Installer for a verified MSI product code. It ignores uninstall command strings in the registry. The installer can prompt for privileges, run package actions or affect other users.
- **Linux** uses a fixed Flatpak executable and a restricted environment. The request names one current-account app deployment and omits data deletion. It cannot remove a system installation.

Icon requests accept inventory tokens only. The broker resolves them again and returns small PNGs. Windows uses a restricted set of local resources without running the registered program. Linux checks system ownership, permissions and file identity before sending a private copy to a worker. Icons and names cannot authenticate an app or authorise its removal.

An accepted removal request does not establish absence. A fresh check must find no remaining matching installation in the covered sources before the broker will inspect a supported leftover cache. It rechecks absence before applying the selection. Only recognised older cache records with the expected index layout can move to Recovery. For a user Flatpak, an additional rule checks an exact package identity and requires an unambiguous indexed cache under the isolated profile. Folder-name matches alone grant no access. Missing lock markers cannot rule out active use. Restoring a batch cannot reverse an uninstall.

Extra model and project checks and system Trash measurements are read-only. Settings and Trash shortcuts accept no URL or path from the page. Display metadata from package registrations and the Mac index is advisory. Browser checks target eligible cache files, which can contain sensitive data. They exclude cookies, credentials, history and session stores. Manual site review uses fixed choices.

The recent-list preview returns a count and opaque token. Clearing requires the reviewed list to still match. One undo copy remains in broker memory until restoration, discard, a conflicting history edit or exit. Speed changes persist through the existing settings service. Monitoring and comparisons are local and initiate no network requests.

The on-demand activity review returns grouped program names, counts and resource readings. It excludes process identifiers, arguments, environment variables and executable paths from the response. When private working-set counters are missing on Windows, the fallback queries only QuireHut’s own working set. A matching name grants no control over a process. Sharing checks use the existing file inspection pipeline and leave the selected originals unchanged.

Device details use local OS and processor metadata. The broker omits host names and hardware identifiers. Optional background monitoring samples aggregate CPU counters, space on the temporary drive, memory and power while QuireHut runs. Tray actions only request fixed sections. It persists only its configuration. Readings and warnings stay in memory. Monitoring has no permission to initiate cleanup or app removal.

## JSON Studio

File handles travel through the broker. The worker bounds UTF-8 reads and rejects XML document types and external entities. The editor treats text as data. Schema references are refused and generated code and SQL are never run. Copy and save are explicit and can include secrets. CSV export prefixes potential spreadsheet formulas with an apostrophe. Review exported data before opening it elsewhere.

API answer transfers cover recognised secrets. Review unfamiliar fields before sharing. Choosing the original can expose private data. Request history records local or remote scope, method, outcome and numeric observations without addresses or bodies. A missing response to a write cannot establish whether the server applied it. Check the server before sending again.

Live messages are checked before display and export. Protected deliveries cannot be replayed. A recognised private multipart field hides the body because the boundary is not trusted. For delimited replies, the separator declaration is not a column heading. The worker checks the real headings again on large transfers to a spreadsheet.

API Studio also treats explicit cookie values, authorization tokens and decoded Basic passwords as sensitive when checking replies and captures for later requests. A request that exceeds the protection budget is refused. This cannot detect arbitrary transformations made by a server.

Quick note checkpoints follow **Keep unfinished work**. They can contain sensitive text. The broker checks the saved revision before replacing or discarding a checkpoint. Recovery is local, not an encrypted vault. Turning recovery off removes the checkpoint.

## Documents and notebooks

Desktop reminder actions use a number for one alert in the running application. They open a review of the current reminder. They never change a note or mark a task complete by themselves. A forced exit after a frozen window does not grant permission to delete recovery copies.

When saving a Word copy or personalised letters, the broker records the destination identity at file selection. It serialises publication of these outputs and checks any approved replacement again after staging. A new destination uses a no-replace operation. Checking an existing file and renaming its replacement are separate operating system operations.

For editable spreadsheets, the worker accepts a bounded list of cell changes and a numeric formula subset. It cannot follow a reference to another file or run a macro. Workbook copies may still contain macros, external links and hidden data. Imported formulas are protected from direct replacement. Replacement needs the original file grant, revision checks, a verified copy and a separate backup. Drafts are keyed to the source revision and sheet. Private response files are excluded from spreadsheet recovery.

Worker processes read documents and create temporary preview PDFs. A preview is read-only. Exports check the input identity before publication. Linked notes use local file references checked by the broker. Private comments stay separate from the source file. Spreadsheet workers read data without executing macros. The windowed reader exports visible rows as CSV. For CSV and TSV input, a new Excel copy can include a calculation entered by the user. Source text stays data. The worker limits formulas to a restricted arithmetic grammar and checks the new workbook before publication. The notebook keeps Markdown and pictures under a selected folder. It checks revisions before saving edits and keeps deleted notes in that folder. Reminder notifications contain a generic message. Local recovery, version history and reminder files may contain sensitive text.

Workers parse notebook imports before the user approves them. Office files, PDFs and web pages are read as data: no script runs, no address is opened, and a picture comes only from the file itself or from the same ZIP file. Text in them is escaped, so it can't become a link, a picture or HTML in a note. Import writes new notes. Undo checks their revisions before moving them to Deleted. A linked table stores a copy of the selected values in the note. Refresh requires a separate action. Words that text recognition found in the pictures of notes are stored unencrypted with the settings, in `note-pictures.json`. They are removed when the notebook is opened after the picture was deleted or replaced.

Word review preserves unedited parts of a document, including hidden text. A saved Word copy is not a redacted document. Letters omit a whole paragraph if it contains hidden runs. Check documents for private information before sharing.

## Developer Tools

Email Sandbox and the design preview share a sandboxed frame and an offline content policy. Only the mail viewer can measure its rendered document for keyboard link controls. Neither preview can run scripts or submit forms. Sending a test message to a note or document copies the plain-text part, which can include sensitive information. The user must choose the destination.

Email Sandbox limits concurrent connections, recipients and large messages. It checks attachment names and content types again before serving a download, including attachments saved by an earlier version. Captured messages stay local.

Email Sandbox REST and the API mock server validate a matching loopback Host and reject browser and forwarding metadata before reading the body or choosing a route. This includes same-origin browser requests; these are native test-client services, not Browser projects. Response policies deny framing and cross-origin use. Mock routes cannot override the protected response headers. SMTP rejects HTTP protocol traffic and accepts loopback peers only. These checks do not authenticate local programs. Do not expose these services beyond loopback.

API Studio's local HTTP client and command line connect only to loopback. Unlike the mock server and Email Sandbox REST API, the webhook inbox requires a per-start `X-QuireHut-Token` header. **Copy token** supplies it to the local test client; every start creates a new token. The inbox validates a matching loopback Host and rejects Origin, Referer and Sec-Fetch metadata. The token stays in memory and is masked in captured messages and exports. It is not a boundary against a local program that obtains it. Do not expose the inbox through a public proxy. Use synthetic records. The project and recovery formats keep only the names of secret slots. Treat ordinary request data, response downloads and chosen files as sensitive.

The desktop connection gate is the exception for requests to other servers. Permission starts off. Only explicit sends, runs, connections and sign-ins may start traffic. The gate checks the destination against the requested origin, warns before unencrypted HTTP and requires certificate verification for HTTPS. Redirect handling is manual and bounded to ten hops. Changing scheme, host or port drops trust for the rest of the chain. Browser sign-in uses a loopback callback, state and PKCE. The worker imports bounded collections without executing scripts. The page never gains a general network permission.

The desktop masks recognised values in ordinary log and environment reports even during a local reveal. The HAR export uses the full masked recording across filters and pages. Masking can miss private fields. JWT claims are unverified, and exporting them can expose personal information. A Wi-Fi code or its exported text can disclose the password.

Log sections are read through broker handles. The broker checks source identity before and after each read. Changed files must be reopened. Text conversion rejects malformed input and unrepresentable characters. Label PDFs are staged and reopened before publication. Cancelling an active export discards its staging file.

Code images are read in the isolated worker. The reader checks the file size, image type and dimensions before decoding. A decoded link stays inactive. HTML previews use a sandboxed frame with remote content blocked. Replacement previews run in the same time-limited worker as regular expression searches.

The per-request **Omit session cookies** option bypasses session cookie reads and writes, including on redirects. It does not remove an explicit Cookie header. The option lives only in the open session. Response masking and cross-origin redirect protections still apply.

## Supported versions

Security fixes target the [latest stable release](https://github.com/golam-sorwar/QuireHut/releases/latest). Older versions have no guaranteed backports. Reports affecting the development branch are welcome. If you use 0.4.0, update before relying on redaction.

## What happens next

The maintainer reviews the private report, may ask for more detail and coordinates a fix and disclosure with the reporter. Please keep details private while a fix is prepared. Fixes and advisories can be followed through [releases](https://github.com/golam-sorwar/QuireHut/releases) and [security advisories](https://github.com/golam-sorwar/QuireHut/security/advisories).

[Security model and platform limits](docs/security.md) · [Privacy and local storage](docs/privacy.md) · [Verify a download](docs/start.md#check-the-download)

## Release automation

Publication requires an explicit owner dispatch on the current main commit. The controller checks the draft identity and signed updater payloads independently. The final publication job checks the release again before making it public. Failure recovery reads GitHub metadata and logs from the trusted workflow without running proposed code or retrying publication. A designated merge requires clean checks and any reviews required by the repository rules. The download page is built from the public release, so a release needs no personal token.

Follow the [automation pause procedure](docs/signing.md#pause-automation) to stop queued or running work. The workflow state checks use existing Actions access. They grant no additional merge, draft or publication authority.

## Browser preview

The [Browser rules](docs/specification-notes.md#a1-isolate-private-services) require isolation before any connection to a private service, including after a redirect or a change of address. Only an explicitly chosen local project may reach its one approved origin. Report unexpected connections even if the page cannot read the response.

Opening an address does not authorise saving or sharing it. Report a secret in a saved address, handoff, title or diagnostic, or a sign-in return address sent to another application. Only independently approved Personal and Work profiles may retain their own isolated engine data. Private and Local stay temporary. This grants no new network access or approval to enable profiles.

Search checks run locally, including checks for alternate spellings of local hosts and credential names. They cannot identify every secret. A sign-in handoff must not use a later history entry or an unopened restored address. Private changes to Reader width, spacing, theme and search engine stay in memory until the last private tab closes. Memory management settings remain shared.

The current development source forces Browser off in public release builds on Linux, macOS and Windows, including Reader Mode. The release manifest records `off` for every system; the build rejects Browser trial features in the release profile. This does not certify or describe a previously published installer. Compatible local trials need both an explicit enable choice and the native runtime gate. Earlier automatic readiness is not consent. macOS remains unavailable without an approved engine floor. Disabling Browser or resetting feature settings preserves saved Browser data; reset leaves Browser off.

The main window can request offline writing rules only while the feature is enabled. The native command accepts no model, URL or custom prompt. Browser retains its separate reviewed local-model action. A failed request never selects another provider.

Writing Assistant remains available independently for offline edits in Markdown Studio. Browser drafts and local-model requests require an enabled compatible trial. The owner-approved web exception is limited to deliberate browsing and reviewed local writing requests. The main window, file broker and document workers keep their existing restrictions. In trial code, Reader Mode rebuilds inert text. Interactive browsing needs the Linux preview, which is not published and uses separate sandboxed WebKitGTK sessions and authenticated per-tab proxies. It does not expose Tauri IPC. An explicitly shared attachment becomes visible to a public page. Local projects have no file picker. The Linux preview can save direct HTTPS attachments after an explicit link click and native destination choice. Report unexpected prompts, file replacement or exposure of a local path to web content.

In the Linux preview, opening a website link in another tab requires a user gesture and a separate destination review. The new session receives no cookies from the original. Report any link that skips review, silently leaves private browsing or opens a privileged address.

The Linux preview checks that both sandbox helpers are executable. Before publishing a download it rechecks the staged file, the exact `user.xdg.origin.url` and the absence of `user.xdg.referrer.url`. A leftover partial file blocks publication. These checks do not certify the contents as safe.

Reader Mode sends an honest `QuireHutReader/<version> (+https://github.com/golam-sorwar/QuireHut)` User-Agent. External handoff opens only the reviewed safe address, which may omit private details or use a site root. If no safe address exists, handoff is unavailable rather than falling back to the rejected original. No sign-in state is transferred.

Reader refuses overlapping table cells and [bounds expansion](docs/limits-reference.md#browser-preview) when filling gaps from merged cells. It sends unusually sparse tables as lists so a short article cannot fill the preview with empty cells.

Markdown Studio keeps working copies of received Browser text in memory rather than writing them to its working folder. Recovery can still write a copy when enabled. Browser warns before closing a tab or window with an unconfirmed article transfer. The copy held for retry is not crash recovery.

With **Keep unfinished work** on, a non-private Browser draft can remain in its private local data folder. Turning recovery off stops new copies without deleting an earlier Browser draft. A conflicting saved draft pauses recovery until explicit replacement. A transfer to Markdown Studio removes the matching Browser recovery record only after the broker confirms durable receipt for that exact transfer and revision; newer edits stay separate. Opening a tab alone is not proof of recovery. Explicit discard checks the saved revision before removal. Website fields and sign-ins are not recovered. Disabling Browser and resetting features are not general data-erasure actions.

Read the [Browser security notes](docs/security.md#browser-and-writing-boundary) for routing and permission limits. Verify behavior on each shipped engine before enabling it. An isolated helper is still a user process. Private pipes cannot protect against a malicious executable running as that user. Report a profile crossover, private-service request, unrequested disclosure, surviving relay or unexpected permission grant privately.

## Shutdown and test services

Native Quit and main-window close request the same unsaved-work review. Repeated requests do not authorise discard. Broker shutdown clears retained recovery copies only after an approved exit or when recovery is off. An unexpected shutdown with recovery on leaves those copies available; it does not guarantee the latest edit reached a checkpoint. Retained copies may contain private document content.

An open Browser trial also has to approve closing before Quit, disable or feature reset proceeds. Keep open, Send to Studio, failed preparation or a missing acknowledgement cancels the action. Sending keeps Browser open for review. Silence never authorises discard. Explicitly forcing an unresponsive helper to close cancels the original action and can lose work since the last recovery copy.

Debug trials cannot install updates. The packaged updater requires the helper to exit and takes its lifetime lock before installation. It rechecks unsaved work before replacement. If a helper or new work blocks installation, the download remains ready for this session.

The unshipped harness binds to IPv4 loopback and validates Host, Origin, request method and fetch metadata before broker access. Only matching-origin page requests or authenticated test-driver requests can call command, event and capture routes. Native dialog answers, file injection, clipboard controls and shell logs require the driver's per-run bearer token, passed on standard input rather than the command line. The development proxy does not forward those controls and rejects page-supplied authorization. Do not expose the harness through a public proxy. Its checks are not a boundary against hostile local programs or a compromised harness page.
