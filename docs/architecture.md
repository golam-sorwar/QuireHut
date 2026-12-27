# Architecture

## Processes

```
Page (Vue)  ──typed commands──▶  Broker (in the desktop shell)  ──framed messages──▶  Workers
   handles only                   files, sessions, queue, saving                       parse and process
```

- **Page** (`apps/desktop/src`): draws the interface. It holds random handles, never paths, and cannot reach files, the shell or the network.
- **Broker** (`crates/broker`): owns opened files, document sessions, settings, recipes and folder rules. It is the only part that turns a handle into a path.
- **Queue** (`crates/jobs`): runs one worker per item, limits how many run together by processor, memory, disk and graphics card (`profile.rs`), and handles order, pause, cancel and retry. `transfer.rs` copies between folders. `notes.rs` keeps what a crash would lose; the broker offers it again.
- **Workers** (`crates/worker`): `quirehut-worker view` keeps open documents ready; `quirehut-worker job` does one task and exits, which returns all of its memory. Untrusted files are parsed only here.
- **Export** (`crates/export`): writes beside the destination, reads back, compares and moves into place. `transfer.rs` does this for plain copies and never follows a link.
- **Command line** (`crates/cli`): the same operations, queue and saving, without the page.

`crates/core/src/ops.rs` defines every operation as plain data. The editor, tools, batches, recipes and the command line all send these values to `crates/worker/src/pipeline.rs`, so a result never depends on where it was started. TypeScript types are generated from Rust by the tests.

`crates/harness` serves the real page and broker to a browser for tests. It is never packaged.

### System Care

SystemCareView hosts six lazy panels between Overview and Safety Net. The scene and Ask Care routing tables have no filesystem access. Each tab provides one care run. Its shared plan groups opaque item identifiers from cache, browser, exact copy, project and verified leftover previews. Selection stays in the tab as the person changes rooms. App removal remains separate. Care Check uses the existing broker commands for inventory, short activity and workspace observations, monitor status, Recovery and two independent cache plans. The page renders each completed reading and records gaps. Cancelling invalidates the run and dismisses any late plans. A single review submits the selected groups in order. Progress events carry only an item token and status. Final receipts determine which items can be restored. Preferences store source exceptions and optionally dated size totals. Each tab owns a review revision and revocable folder access. The guide uses the selected goal and a recent snapshot to suggest panel destinations. It initiates no changes. The existing broker supplies workspace counts, disk readings, queue reservations and settings. The mail service counts automatic starts without returning project names, credentials or message contents. Changing scope drops obsolete replies. Closing the tab releases its folder access.

The Speed room combines whole-machine samples with process groups during the visible interval. The panel retains per-process observations only in memory.

The device request reads fixed OS sources for product version, build or kernel release and the processor model. It reports the executable architecture, parallelism available to the process, measured total memory and uptime. Battery and thermal details use optional platform readings. Unavailable values stay null. The scheduler’s fallback memory budget never supplies a device reading.

The broker’s insight module bounds native drive, file-use and backup queries. It returns app labels, dates and availability signals. Explicit archive comparison uses two live folder grants and produces no removal tokens. Each exact-copy group has its own keeper. Rechecking shares a read budget across groups. The project catalogue checks file structure and build evidence again at move and restore. Downloads moves use a separate local journal because the destinations remain normal user folders. The window’s bounded activity list holds only categories, times and counts. Recovery reads the authoritative receipts again after a restart.

The command line depends on the broker for read-only System Care queries. The care subcommand accepts space, speed or caches and an optional JSON flag. It asks for aggregates without opening a desktop workspace, creating a cleanup plan or returning local names.

- **Space** uses two bounded metadata walks. The home map uses fixed roots and a separate choice for personal locations. The first home reading can be replaced by a longer, cancellable reading of the same scope. File allocation and volume capacity are distinct. Missing attribution remains visible. The picker walk starts recursively and can reuse a bounded child summary. An explicit scan exposes cumulative counts and a pause flag only while a review is active. Each listed child directory has an opaque token tied to the parent grant. The broker revalidates the directory and parent before descending. Revoking a grant also releases descendants and reference protection. The map uses the reported rows. Archive comparison requests a second revocable folder grant and compares top-level metadata. Saving a reading persists only aggregate values, time and the subfolder choice in settings. A separate content request groups same-size files by SHA-256. For optional photo similarity, the broker stages a bounded snapshot and asks a dedicated viewer worker for pixels. It compares small colour grids and returns previews. Map results confer no cleanup authority. A full comparison can issue scoped member tokens for a separate broker review after the person names a keeper and extra copies.
- **System Cleanup** shares a brief device sample with the device dialog. Quick scan keeps only counts from an on-demand app inventory alongside the cache review. The cache scan alternates between sources within a shared budget. Session protections and age filters narrow the selection. The broker also checks saved exceptions and reference folders on changes. Additional model, editor, project and Trash measurements grant no move authority. It uses separate cache rules. Copies can also come from a native file picker. The broker binds each one-use plan to file identities. Personal copy consent expires after five minutes and binds the retained reference. The age of a cache snapshot never replaces identity checks. Applying a selection consumes the plan. It writes and rereads a local receipt before exclusive same-volume moves. Recovery checks the objects present against the receipt after a restart. Cache deletion requires a separate command.
- **Apps & Startup** separates bounded display inventory from action checks. Platform adapters read app names and login evidence. A short-lived broker table resolves measurement and icon requests without exposing paths. The Windows adapter uses typed local shell and scheduler interfaces. Process-local comparison tokens let the page correlate data folders without receiving personal directory names. The panel compares inventory snapshots or selected apps. Icon requests resolve inventory tokens in a fresh scan. Only small images reach the page. Linux uses the viewer worker for decoding. The shell can open fixed management destinations. A separate removal review resolves one installation in the broker. The page returns a plan and typed name. The broker rechecks the inventory and native identity before requesting Trash, Windows Installer or user Flatpak removal. A fresh absence check gates a separate cache review. Leftovers reuse cleanup plans and Recovery with a distinct stored name and no purge operation.
- **Privacy** reuses the cache workflow for browsers. History owns count-only previews, change detection and one in-memory undo list. The panel can also retain an aggregate comparison point while visible. Sharing checks reuse the existing document and photo inspection commands. A separate picker can transfer a fresh selection to the existing cleaning tools for an explicit export. The comparison shows counts or presence indicators.
- **Performance** combines job events and queue order with differences between successive system CPU counters. macOS power and available memory estimates are for display and review timing only. They do not change the job scheduler. The drive indicator compares available bytes with the capacity reported to the current account. Speed changes use the existing settings service. The panel compares short windows around a marked delay or a speed change. A separate on-demand activity command joins two process samples by identifier and start marker and groups the results by display name. Apps & Startup can compare those names with the inventory.
- **Maintenance** has a visible-panel timer for temporary space. Enabling background checks replaces that timer with one broker schedule shared by all tabs. A worker samples space and CPU while QuireHut is running, publishes revisioned events and drops obsolete samples. The desktop shows alerts in the app. A six-entry tray submenu uses the existing monitor and queue updates and routes fixed destinations to the open workspace. It does not create another sampling loop. The panel previews proposed thresholds against recent samples and uses workspace readings to check readiness for the selected task. Only the settings persist. Neither mode needs a folder grant or installs a system service.

## Engines

| Need | Choice | Why |
| --- | --- | --- |
| PDF structure and editing | lopdf, with our own content walker | Real edits need the exact operators and shared resources, which rendering libraries hide |
| PDF drawing and text positions | PDFium | Fast, permissive licence. It is also the second opinion that reopens every PDF we write |
| JPEG, PNG, WebP, AVIF | mozjpeg, oxipng, libwebp, ravif | Small files, permissive licences |
| HEIC | libheif, linked dynamically | Reading only. LGPL, and HEVC patents need a decision by the owner, so it is off in macOS and Windows packages |
| Colour | moxcms | Pure Rust profile conversion |
| SVG and text on pictures | resvg | No scripts, no external files |
| Markdown | `crates/convert/src/markdown` reads a file into a tree with the place of every part in the source, using the parser that was there already, and prints the tree with the layout of web pages | One reading for every use. The source is never written from the tree, so what is not understood stays, and a command changes only the bytes it needs |
| Office and web pages to PDF | Our own reader and layout in `crates/convert/src/builtin`, or LibreOffice, if installed | Nothing to install. LibreOffice keeps more of the layout; it runs with a fresh private profile and macros disabled |
| Text recognition | A small build of Tesseract, compiled by `scripts/tesseract.mjs` | Comes with the languages listed in `packaging/engines.json`; more are files. The system's Tesseract is used when there is no bundled one |
| Video and sound | FFmpeg as two separate programs, compiled by `scripts/ffmpeg.mjs` | LGPL parts only, no network code, and only the formats that are offered or commonly read. H.264 comes from the system on macOS and Windows and from OpenH264 on Linux. FFmpeg on the computer is used only when ours is missing |
| Background removal | U²-Net (small) through tract | 4.4 MiB model, runs on the processor |
| Archive check | The main PDF/A-2b rules in `crates/pdf/src/archive.rs`, and veraPDF, if installed | The built-in check needs nothing; veraPDF is complete and independent |
| Spreadsheets and comparisons | `crates/convert/src/data` and `diff.rs` | One table model for import, match, export and the extra text sources |
| Folders, archives and offline copy lists | `crates/export` (`folder_diff`, `sync`, `archive`, `manifest_transfer`), called by the broker | The worker does not see these paths. ZIP, TAR and TAR.GZ only |
| Developer Tools workspaces | `apps/desktop/src/components/devtools`, `apps/desktop/src/lib/devtools`, `crates/worker/src/tools.rs` and `crates/worker/src/codes.rs` | Six shortcuts share four workspace layouts. The broker supplies handles for text files and code images. The worker limits and decodes each picture. `crates/worker/src/text_files.rs` reads complete log sections at byte offsets and checks text conversions. A dedicated cancellable worker renders label sheets through `crates/convert/src/devtools/labels.rs` and reopens the staged PDF. JSON Studio and Email Sandbox keep separate views. |
| Developer tools, letters and icon sizes | `crates/convert/src/devtools`, `templates.rs` and `crates/imaging/src/assets.rs` | Offline text tools, generated letters, and a check of each declared picture size |
| Local Email Sandbox | `crates/mail` with SQLite, SMTP capture, MIME parsing, validation and REST API; `crates/broker` owns project/command integration and events | Loopback capture for test apps, with no delivery to real recipients, owned by the broker and stored locally |
| Signatures | RustCrypto (CMS, PKCS#12, RSA, ECDSA) | Maintained, no system dependency |

## Decisions worth knowing

- **Interrupted commands** publish versioned state through the export layer. A separate private receipt records each temporary copy and its file identity. A progress list alone cannot authorise removing a file.
- **Updates** download to a temporary file in the native shell. The verifier reads a memory mapping. A raw Linux AppImage is staged and checked on its destination volume before an atomic rename.

- **Paragraph editing** (`crates/pdf/src/block.rs`, `reflow.rs`) groups text operators into lines and paragraphs, lays the new text out again, and repaints only the lines that changed, at the place of the original operators. Unchanged lines keep their bytes. Underlines, links and what follows move along.
- **Fonts** are chosen in this order: the paragraph's own embedded font, the same font elsewhere in the document, the same font on this computer if its licence allows embedding, and last a similar included font, which is reported. A letter is used only when the embedded font really contains its outline.
- **Every edit is checked.** The page is read again afterwards. If any text, picture or shape that was not part of the change differs, the edit is undone and refused.
- **Single lines** can still be replaced in place. Shared page content is copied first, so a change on one page never appears on another.
- **Redaction** rebuilds marked documents from pictures. Text and vectors are lost, which the interface says. A mode that keeps vectors would need independent proof for every hiding place first.
- **Size limits** are met by searching encoder settings and measuring finished files, never by estimating. If nothing fits, the smallest measured result is reported and nothing is relaxed silently.
- **Undo** replays edits from the original and keeps recent states ready. A worker crash loses nothing that was accepted.
- **Editing and saving** a session exclude each other, so a change can never be lost or wrongly shown as saved.
- **Signatures** in an edited copy are removed and reported, because editing breaks them. Signing is always the last step.
- **Finding a sheet of paper** refuses to guess. It needs a convex, filled, bright shape with an abrupt edge, otherwise the picture is left alone.

- **JSON Studio** keeps one source string and source ranges for each value. The exact JSON parser retains number spelling and repeated keys. Larger previews use a local web worker with revision checks. The native worker reads bounded text through broker handles and runs XML, YAML and TOML conversion. The broker stages saved text through the existing developer tool command.
- **Markdown Studio** keeps the text in the page and in the worker, and sends only changes (`crates/broker/src/markdown.rs`, `apps/desktop/src/lib/markdown/desk.ts`). Undo in the page is immediate. The worker reads again only the parts around a change (`crates/convert/src/markdown/again.rs`), which a test compares with a full reading over random changes. The broker keeps the steps, so that a crash of the worker or the application loses nothing.
- **The reading structure** of a PDF is made while the text is read (`crates/convert/src/builtin/tags.rs`), so its order is that of the source and not of the page. Every word knows its element, and everything else is written as decoration. Only Markdown uses it so far
- **Pages of a Markdown document** are a finished draft (`crates/broker/src/publish.rs`). The preview shows that file, and saving or printing uses the same one. It is tied to the text, its files, the fonts, the settings and the version, and is refused when one of them changed. All settings are one list (`apps/desktop/src/lib/markdown/publish.ts`), shared by Convert, Batch and Markdown Studio.
- **The source editor** is a native text field with transparent letters over the same letters in colour. Input methods, spelling and screen readers work as in any text field, which an editor drawn by ourselves would have to rebuild.

## Known risks

- The RSA implementation is not constant-time in every step. Someone would need to measure precisely on the same computer during the moment of signing. Moving to system keychains would remove the risk.
- Windows workers are not cut off from the network by the system.
- PDFs vary without limit. The test files are synthetic, so real documents will show cases these tests do not.
