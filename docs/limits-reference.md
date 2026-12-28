# Limits in the code

The [everyday page](limits.md) lists the limits people meet. This one names every limit with the file and the text that sets it.

`cargo test -p ff-broker --test limits` checks that this table matches the code.

## Kinds

- **User setting:** a value somebody chose. It is never exceeded, and never applied without being shown.
- **Format limit:** the file format or its readers can't store more.
- **Safety measure:** keeps one file from using up the memory or the disk of the computer. The message says how much is needed and what to do instead.
- **Concurrency:** how much happens at the same time. All of the work is still done.
- **Display:** how much is shown at once. The rest is counted and can be reached.

## Removed

| Was | Now |
| --- | --- |
| At most 20,000 files from a folder, and the rest left out without a message | Every file |
| At most 2,000 empty pages in a new document, and 1,000 inserted | A million in one step, because of memory |
| At most 5,000 forms filled from a data file | Any number |
| 10 × 10 pages on a sheet or contact sheet | As many as leave 2 mm for each |
| Posters of at most 20 × 20 sheets | Any number |
| Search stopped at 5,000 matches without a message | 100,000, and a message beyond that |
| Pages to pictures at 1,200 DPI at most, and 16,384 pixels on a side | As much as fits in memory |
| 50 key sentences | Any number |
| Six favourites | Any number |
| 1,000% in a batch | 2,000%, as elsewhere |

## Email Sandbox

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| SMTP message up to 50 MiB | safety measure | `crates/mail/src/smtp.rs` `MAX_MESSAGE_BYTES: usize = 50 << 20` | Allow for encoded attachments and headers |
| One line of an SMTP message up to 2 MiB | safety measure | `crates/mail/src/smtp.rs` `MAX_DATA_LINE_BYTES: usize = 2 << 20` | The sender gets error 500 and the attempt is listed. Wrap long lines, as mail libraries do |
| Embedded image up to 2 MiB | safety measure | `crates/mail/src/store.rs` `MAX_INLINE_IMAGE_BYTES: usize = 2 << 20` | Use a smaller image |
| Embedded images up to 10 MiB combined | safety measure | `crates/mail/src/store.rs` `MAX_TOTAL_INLINE_BYTES: usize = 10 << 20` | Reduce image sizes |
| Up to 50 embedded images | safety measure | `crates/mail/src/store.rs` `MAX_INLINE_IMAGES: usize = 50` | Use fewer images |
| Image attachment preview up to 8 MiB | display | `crates/mail/src/store.rs` `MAX_IMAGE_PREVIEW_BYTES: usize = 8 << 20` | Save larger files separately |
| Image preview up to 10,000 pixels per side | display | `crates/mail/src/store.rs` `MAX_IMAGE_DIM: u32 = 10_000` | Reduce the dimensions |
| Image preview up to 40 megapixels | display | `crates/mail/src/store.rs` `MAX_IMAGE_PIXELS: u64 = 40_000_000` | Reduce the pixel count |
| PDF attachment preview up to 20 MiB | display | `crates/mail/src/store.rs` `MAX_PDF_PREVIEW_BYTES: usize = 20 << 20` | Save larger files separately |
| Text attachment preview up to 512 KiB | display | `crates/mail/src/store.rs` `MAX_TEXT_PREVIEW_BYTES: usize = 512 << 10` | Save to read the rest |

## QuireHut Computer Care

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| 256 Downloads choices | safety measure | `crates/broker/src/system_care/cleanup/tidy.rs` `MAX_ROWS: usize = 256` | Limit the reviewed set |
| 4,096 Downloads entries | safety measure | `crates/broker/src/system_care/cleanup/tidy.rs` `MAX_CHECKED: usize = 4096` | Top level only, about three seconds |
| 2,048 Downloads records | safety measure | `crates/broker/src/system_care/cleanup/tidy.rs` `MAX_RECORDS: usize = 2048` | Outstanding undo records, up to 4 MiB |
| 25,000 project entries | safety measure | `crates/broker/src/system_care/cleanup/catalog/project.rs` `let mut left = 25_000` | Stop after about five seconds |
| 40 archive examples | safety measure | `crates/broker/src/system_care/duplicates/archive.rs` `EXAMPLES: usize = 40` | Review partial comparisons separately |
| Three seconds for native observations | safety measure | `crates/broker/src/system_care/insight.rs` `Duration::from_secs(3)` | An unanswered query remains unknown |
| 64 recent actions | safety measure | `apps/desktop/src/lib/system-care/timeline.ts` `slice(0, 63)` | Window only |
| 20,000 entries for private work or the home Trash | safety measure | `crates/broker/src/system_care/mod.rs` `MAX_ENTRIES: usize = 20_000` | Each has its own budget. Windows uses a system bin query |
| 50,000 entries on the first pass, 5,000,000 on the deeper pass | safety measure | `crates/broker/src/system_care/space.rs` `left: if deep { 5_000_000 } else { 50_000 }` | The deeper pass replaces the first. Neither grants file access |
| 5,000 entries per area at first, 2,000,000 on the deeper pass | safety measure | `crates/broker/src/system_care/space.rs` `let mut local = if self.deep { 2_000_000 } else { 5_000 }` | The deeper personal walk counts the home tree as one area. Other areas can still appear |
| 1.25 seconds at first and five minutes on the deeper pass | safety measure | `crates/broker/src/system_care/space.rs` `Duration::from_millis(1250)` and `Duration::from_secs(300)` | Time checked between entries |
| 24 large entries per area with names enabled | display | `crates/broker/src/system_care/space.rs` `top(&mut largest, 24)` | Requires a choice to include the area |
| 24 large file candidates per category | display | `crates/broker/src/system_care/space/selection.rs` `candidates.truncate(24)` | Only eligible visible files receive a temporary selection identifier |
| 32 files from one folder and ten minutes per selection session | safety measure | `crates/broker/src/system_care/space/selection.rs` `tokens.len() > 32` and `Duration::from_secs(600)` | The current map and picker grant must agree. Recheck changed files |
| Three personal and three protected folder probes | safety measure | `crates/broker/src/system_care/permissions.rs` `check` and `probe` | Separate scopes. Each directory access check asks for the first entry, if present |
| 16 local drive roots | safety measure | `crates/broker/src/system_care/apps/discovery.rs` `volumes.iter().take(16)` | Display only. The inventory budget remains shared |
| 1,024 precomputed child entries | display | `crates/broker/src/system_care/mod.rs` `let mut preview_slots = 1024` | Other folders need a fresh walk |
| 1,000,000 entries and 180 active seconds per selected folder | safety measure | `crates/broker/src/system_care/mod.rs` `left: 1_000_000` and `Duration::from_secs(180)` | An explicit review can run longer than an automatic reading |
| Five minutes per pause | safety measure | `crates/broker/src/system_care/scan.rs` `Duration::from_secs(300)` | Resume in time or review the partial result |
| 24 dated Care Check totals and 100 ignored sources | user setting | `crates/broker/src/settings.rs` `care_totals.len() <= 24` and `care_ignored.len() <= 100` | History is opt-in. Only recognised source labels can be ignored |
| 4,096 entries per extra source, 32 models and three seconds in total | safety measure | `crates/broker/src/system_care/cleanup/catalog/extra.rs` `PER_SOURCE`, `MODEL_LIMIT` and `Duration::from_secs(3)` | Metadata review only |
| 24 nested folders | safety measure | `crates/broker/src/system_care/mod.rs` `MAX_DEPTH: usize = 24` | Limit open directory readers |
| Five seconds for the private workspace or home Trash | safety measure | `crates/broker/src/system_care/mod.rs` `Duration::from_secs(5)` | An operating system call may take longer |
| 100 top-level rows | display | `crates/broker/src/system_care/mod.rs` `MAX_ROWS: usize = 100` | Totals can include more rows than shown |
| 180 characters per name | display | `crates/broker/src/system_care/mod.rs` `.take(180)` | Labels cannot identify an object |
| Four reviews, 16 folder grants per broker | concurrency | `crates/broker/src/system_care/mod.rs` `state.running.len() >= 4` | Close an existing review first |
| Five recent readings | display | `apps/desktop/src/lib/system-care/storage/model.ts` | Retained for the current scope in memory |
| 12 saved storage readings | user setting | `apps/desktop/src/components/system-care/storage/SavedReadings.vue` `keep.length >= 12` | Remove a reading before saving another |
| 32 jobs and 256 files | display | `apps/desktop/src/lib/system-care/performance/model.ts` | Limit the visible queue review |
| 100,000 content candidates, 32 MiB for names and 30 seconds to discover candidates | safety measure | `crates/broker/src/system_care/duplicates.rs` `left: 100_000` and `remaining_names = 32 << 20` | Stop early when the candidates fill the path budget |
| 512 MiB per content candidate | safety measure | `crates/broker/src/system_care/duplicates.rs` `FILE_LIMIT: u64 = 512 << 20` | Larger files are skipped in Storage |
| 4 GiB of candidate reads | safety measure | `crates/broker/src/system_care/duplicates.rs` `READ_LIMIT: u64 = 4 << 30` | Hashing and photo snapshots draw on the same budget |
| 90 seconds for content review | safety measure | `crates/broker/src/system_care/duplicates.rs` `Duration::from_secs(90)` | A blocking filesystem call can take longer |
| 40 exact groups | display | `crates/broker/src/system_care/duplicates.rs` `GROUPS: usize = 40` | Other groups are counted |
| 12 names per group | display | `crates/broker/src/system_care/duplicates.rs` `LABELS: usize = 12` | Use a smaller folder to narrow results |
| 16 MiB per photo | safety measure | `crates/broker/src/system_care/duplicates.rs` `PHOTO_LIMIT: u64 = 16 << 20` | Skip oversized previews |
| 64 photo attempts | safety measure | `crates/broker/src/system_care/duplicates.rs` `PHOTOS: usize = 64` | One candidate per distinct content group |
| 128 pixels per preview side | display | `crates/broker/src/system_care/duplicates.rs` `SIDE: u32 = 128` | Compare reduced 16 × 16 colour grids |
| 2 to 32 selected copies | safety measure | `crates/broker/src/system_care/cleanup/mod.rs` `MAX_COPIES: usize = 32` | Choose files together in the native picker |
| 128 MiB per selected copy | safety measure | `crates/broker/src/system_care/cleanup/mod.rs` `t.identity.len > 128 << 20` | Larger files are excluded from moves |
| 512 MiB for copy comparisons | safety measure | `crates/broker/src/system_care/cleanup/mod.rs` `MAX_COPY_BYTES: u64 = 512 << 20` | Counts both sides of each preview comparison |
| 100,000 cache entries in about 15 seconds | safety measure | `crates/broker/src/system_care/cleanup/catalog.rs` `count >= 100_000` | The scanner takes turns across recognised sources within one budget |
| 12 profiles per browser | safety measure | `crates/broker/src/system_care/cleanup/catalog.rs` `profiles.len() < 12` | Chromium includes Default and numbered profiles from the first 128 entries. Firefox examines up to 12 entries |
| 7 days for browser caches, 30 days for other caches | safety measure | `crates/broker/src/system_care/cleanup/catalog.rs` `kind.days() * 86400` | Minimum age by modification time |
| 8,192 cache items per plan | safety measure | `crates/broker/src/system_care/cleanup/mod.rs` `MAX_ITEMS: usize = 8192` | Review another batch separately |
| Eight active nonempty plans | concurrency | `crates/broker/src/system_care/cleanup/mod.rs` `plans.len() >= 8` | Close or finish an earlier review |
| Five minutes per personal copy plan | safety measure | `crates/broker/src/system_care/cleanup/mod.rs` `COPY_LIFETIME: Duration = Duration::from_secs(300)` | A new copy comparison is required after expiry. Cache entries are checked individually again at use |
| 64 Recovery batches | safety measure | `crates/broker/src/system_care/cleanup/mod.rs` `MAX_BATCHES: usize = 64` | Restore earlier batches before adding more |
| 32,768 held items in total | safety measure | `crates/broker/src/system_care/cleanup/mod.rs` `MAX_HELD: usize = 32_768` | Restore earlier items before moving more |
| 8 MiB per local receipt | safety measure | `crates/broker/src/system_care/cleanup/mod.rs` `MAX_RECEIPT: usize = 8 << 20` | A missing or invalid receipt prevents normal recovery |
| 512 entries per app source for action checks | safety measure | `crates/broker/src/system_care/apps.rs` `PER_SOURCE: usize = 512` | Separate from display discovery |
| 6,000 entries per app action review | safety measure | `crates/broker/src/system_care/apps.rs` `TOTAL: usize = 6_000` | Includes skipped names and data candidates |
| 1.5 seconds per app action review | safety measure | `crates/broker/src/system_care/apps.rs` `Duration::from_millis(1500)` | Checked between entries |
| 48,000 entries, 8,192 per source and eight seconds for app discovery | safety measure | `crates/broker/src/system_care/apps.rs` `scan.left = 48000` and `Duration::from_secs(8)` | Display only. A source may have a lower limit |
| Six folder levels for recursive app discovery | safety measure | `crates/broker/src/system_care/apps/discovery.rs` `depth >= 6` | No recursion through links |
| Eight app measurements per request | safety measure | `crates/broker/src/system_care/apps/facts.rs` `tokens.len() > 8` | Up to 80,000 entries and 650 ms per request. Each app has at most 150 ms |
| Fifteen minutes to request an app observation | safety measure | `crates/broker/src/system_care/apps/facts.rs` `Duration::from_secs(900)` | A new inventory replaces the previous references |
| 512 bytes per presentation label | display | `crates/broker/src/system_care/apps/discovery.rs` `s.len() <= 512` | Broader names never grant removal |
| 160 UTF-8 bytes per action label | display | `crates/broker/src/system_care/apps.rs` `s.len() <= 160` | Reject unsupported labels and overlong names |
| Eight apps per comparison | display | `apps/desktop/src/lib/system-care/apps/insights.ts` `comparisonLimit = 8` | Removal remains limited to one app per review |
| 24 icons per request, 48 pixels per side | display | `crates/broker/src/system_care/icons.rs` `LIMIT` and `SIDE` | Unavailable icons use a fallback |
| 512 KiB per Linux icon | safety measure | `crates/broker/src/system_care/icons.rs` `m.len() > 512 * 1024` | Only eligible system PNG files reach a worker |
| 16 open removal reviews | concurrency | `crates/broker/src/system_care/removal.rs` `MAX_REVIEWS: usize = 16` | Close another review before starting a new one |
| Five minutes to request removal | safety measure | `crates/broker/src/system_care/removal.rs` `CONFIRM: Duration = Duration::from_secs(300)` | A confirmation authorises one request for the named app |
| One hour per removal review | safety measure | `crates/broker/src/system_care/removal.rs` `REVIEW: Duration = Duration::from_secs(3_600)` | Verify the result and request any leftover review while the removal review is still open |
| 64 entries in the Mac executable directory | safety measure | `crates/broker/src/system_care/bundle.rs` `index >= 64` | Larger or ambiguous bundles require manual review |
| 2,048 Windows Installer enumeration calls | safety measure | `crates/broker/src/system_care/packages.rs` `for index in 0..2048` | Incomplete enumeration prevents a direct request |
| 512 KiB per Flatpak query | safety measure | `crates/broker/src/system_care/packages.rs` `LIMIT: u64 = 512 * 1024` | Read-only checks have a two-second wait budget. A removal may still run after the five-second wait |
| Eight named app layouts and an isolated Flatpak profile check | safety measure | `crates/broker/src/system_care/cleanup/leftovers.rs` `PRODUCTS` and `isolated_profile` | An exact Flatpak ID must match one indexed cache. Only eligible records enter a separate five-minute plan. No permanent deletion |
| 160 bytes per processor description | display | `crates/broker/src/system_care/device.rs` `raw.len() > 160` | Omit unrecognised or unsafe descriptions |
| 200 recent entries after undo | safety measure | `crates/broker/src/history.rs` `MOST: usize = 200` | Preserve newer entries and refuse a merge over the limit |
| Two app readings in memory | display | `apps/desktop/src/components/system-care/apps/AppInventoryReview.vue` `before.value = now.value` | Cleared on refresh or leaving the panel |
| 16,384 processes per observation, ten groups shown | safety measure | `crates/broker/src/system_care/activity.rs` `MAX_PROCESSES` and `apps/desktop/src/components/system-care/performance/RunningApps.vue` `list.slice(0, 10)` | A display limit is independent of sample coverage |
| 30 queue readings at two-second intervals | display | `apps/desktop/src/lib/system-care/performance/monitor.ts` `sampleLimit = 30` | Sampling stops when hidden or refreshed |
| Five minutes for space estimates | safety measure | `apps/desktop/src/lib/system-care/maintenance/model.ts` `freshness = 5 * 60_000` | Refresh expired measurements |
| 1, 5 or 15 minutes or weekly | user setting | `apps/desktop/src/lib/system-care/maintenance/monitor.ts` `type Interval` | The panel must stay visible. A deferred check retries after one minute |
| 53 elapsed weeks for a weekly preview | safety measure | `apps/desktop/src/lib/system-care/maintenance/model.ts` `week < 53` | Choose a more recent starting date |
| 20 recent space checks | display | `apps/desktop/src/lib/system-care/maintenance/monitor.ts` `historyLimit = 20` | Repeated deferrals of the same check can share a row |
| 1, 5, 15, 30 or 60 minutes while the app runs | user setting | `crates/broker/src/system_care/monitor.rs` `interval_minutes` | One optional schedule across tabs. Quiet hours run from 22:00 to 07:00 local time |
| 1–16,384 GiB and 10–100% CPU | user setting | `crates/broker/src/system_care/monitor.rs` `fn valid` | Zero disables one signal. At least one threshold must be active to enable checks |
| 20 recent background readings | display | `crates/broker/src/system_care/monitor.rs` `HISTORY: usize = 20` | Cleared on changing settings, stopping or quitting |

## Files and jobs

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| Up to 500 reading places per PDF | safety measure | `crates/broker/src/places.rs` `const MAX_PLACES: usize = 500` | Remove a place before adding another |
| Up to 300 characters per reading note | safety measure | `crates/broker/src/places.rs` `const MAX_NOTE_CHARS: usize = 300` | Shorten the note |
| Up to 2,000 reading records | safety measure | `crates/broker/src/places.rs` `const MAX_REFS: usize = 2_000` | Drop older positions without notes first |
| Saved reading records up to 4 MiB | safety measure | `crates/broker/src/places.rs` `const MAX_BYTES: usize = 4 << 20` | Remove unneeded notes |
| Quick look shows 25 rows by 12 columns or 8,000 UTF-16 code units | display | `apps/desktop/src/components/QuickLook.vue` | Open the file for more |
| Code image input up to 8 MiB and 4 million pixels, each side 8 to 8,192 pixels | safety measure | `crates/worker/src/codes.rs` `const MAX_BYTES: u64 = 8 << 20` | Use a smaller PNG or JPEG |
| Code image inspection lists up to 32 results | display | `crates/worker/src/codes.rs` `.take(32)` | Check a smaller region |
| Log sections target 256 KiB or 2,000 lines. A complete event must fit in 1 MiB | safety measure | `crates/worker/src/text_files.rs` `const MAX_RECORD: usize = 1 << 20` | Split oversized events. Section boundaries keep recognised stack frames together |
| Text input and decoded UTF-8 up to 2 MiB. Encoded output up to 8 MiB including the mark | safety measure | `crates/worker/src/text_files.rs` `data.len() > 8 << 20` | Use smaller source files or filter logs before export |
| Printable batches up to 500 records, 1–100 copies each, 5,000 labels and 250 pages | safety measure | `crates/convert/src/devtools/labels.rs` `const MAX_LABELS: usize = 5000` | Split large batches. A single-line caption must fit at 6 pt or larger and contain at most 128 characters |
| Sheet sides 50–500 mm, 1–50 rows or columns, margins and gaps 0–250 mm, cells at least 10 mm per side | safety measure | `crates/convert/src/devtools/labels.rs` `module < 0.2` | Enlarge cells to keep each module at least 0.2 mm. The payload must fit its code type and 4,096 bytes |
| Code batch preview checks 500 records and accepts up to 2 million characters | safety measure | `apps/desktop/src/lib/devtools/codes.ts` `parseBatchInput` | Split the list and check the row count |
| Regex pattern up to 512 characters, input up to 1 million characters, 200 matches, 2 seconds | safety measure | `apps/desktop/src/lib/regex.ts` `testRegexBounded` and `lookRegex` | Simplify the pattern or use a shorter excerpt |
| JSON Studio reads 2 MiB of UTF-8 text per input and saves up to 8 MiB | safety measure | `crates/worker/src/tools.rs` `text.len() > 2 << 20` | Choose a smaller source or selection |
| JSON Studio indexes 100,000 values, with at most 256 container levels | safety measure | `apps/desktop/src/lib/studio/document.ts` and `apps/desktop/src/lib/exact_json.ts` | Select a smaller document. XML is limited to 128 levels |
| Table and CSV accept 250,000 cells. Table shows up to 1,024 columns | safety measure | `apps/desktop/src/lib/studio/transform.ts` | Choose fewer columns or records |
| Repair reviews 131,072 text units. Schema input accepts 65,536 text units and 64 nested levels | safety measure | `apps/desktop/src/lib/studio/document.ts` and `schema.ts` | Use a smaller selection. Units are UTF-16 code units |
| Tree pages contain 180 nodes. Graph pages contain 60 plus ancestors, up to 320 in total | display | `apps/desktop/src/components/studio/Explorer.vue` | Narrow the search or open another page |
| One input file: 2 GB | safety measure | `crates/worker/src/pipeline.rs` `const FILE_LIMIT: u64 = 2 << 30` | A PDF or picture is held in memory while it changes. Split the file first |
| Memory of one task on Linux: 6 GB of addresses | safety measure | `crates/worker/src/sandbox.rs` `const ADDRESS_SPACE: u64 = 6 << 30` | A damaged file ends its own task, not the application |
| Memory of one task on Windows: 4 GB | safety measure | `crates/jobs/src/process.rs` `const MEMORY: usize = 4 << 30` | The same |
| Tasks at the same time: 1, 2 or up to 6 | concurrency | `crates/jobs/src/profile.rs` `(c.cores / 2).clamp(2, 6)` | Settings, then Speed. Any number of files can wait |
| A request of an open document: 30 minutes | safety measure | `crates/jobs/src/viewer.rs` `const LONG: u64 = 30 * 60_000` | Ends a stuck reader. Tasks in the queue have no time limit |
| Drawing a page: 2 minutes | safety measure | `crates/jobs/src/viewer.rs` `const HANG: u64 = 120_000` | The same |
| Structured comparison reports fit the same 64 MiB message budget | safety measure | `crates/core/src/protocol.rs` `pub const JSON_LIMIT: u32 = 64 << 20;` | Report an oversized reply before sending it |
| A message between processes: 64 MiB of text, 1 GiB of pixels | safety measure | `crates/core/src/protocol.rs` `j > JSON_LIMIT \|\| d > LIMIT` | A broken worker can't fill the memory |
| Files in one safe copy: 1,000,000 | safety measure | `crates/export/src/transfer.rs` `const MOST: usize = 1_000_000` | The list is held in memory. Copy part of the folder |
| Folders inside each other in a safe copy: 100 | safety measure | `crates/export/src/transfer.rs` `const DEPTH: usize = 100` | Deeper ones are named and left out. Copy the inner folder on its own |
| Entries named as left out: 1,000 | safety measure | `crates/export/src/transfer.rs` `const NAMED: usize = 1000` | The others are counted |
| Space that stays free for temporary files: 32 MB | safety measure | `crates/jobs/src/queue.rs` `const SPARE: u64 = 32 << 20` | A full system disk troubles every program |
| Numbered copies of one name: 100,000 | safety measure | `crates/export/src/publish.rs` `for k in 1..100_000` | Ends a search for a free name. Choose another folder |
| Length of a file name: 200 bytes and the ending | format limit | `crates/export/src/names.rs` `while s.len() > 200` | File systems allow 255 bytes |
| A recipe file: 1 MB | safety measure | `crates/core/src/recipe.rs` `json.len() > 1 << 20` | Recipes come from other people. A normal one has about 1 KB |
| Settings and folder rules: 4 MB | safety measure | `crates/broker/src/settings.rs` `read_up_to(path, 4 << 20)` | A damaged file can't stop the start |
| Recipe name: 80 bytes | format limit | `crates/broker/src/settings.rs` `n.len() > 80` | It becomes a file name |
| Rows of a list drawn at first: 150 | display | `apps/desktop/src/lib/some.ts` `const PORTION = 150` | More are drawn while scrolling, and every file is worked on |
| History: 200 files | display | `crates/broker/src/history.rs` `MOST` | A private list that can be cleared or turned off |

## PDF

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| New pages in one step: 1,000,000 | safety measure | `crates/pdf/src/pages.rs` `const NEW_PAGES: usize = 1_000_000` | About 1 GB of memory. Repeat the step for more |
| Page width and height: 3 to 14,400 points | format limit | `crates/pdf/src/pages.rs` `(3.0..=14_400.0).contains(&w)` | Readers refuse larger pages |
| Pages of a document: 2,000,000 | safety measure | `crates/pdf/src/doc.rs` `seen.len() > 2_000_000` | A page tree that refers to itself never ends |
| One stream after unpacking: 512 MB | safety measure | `crates/pdf/src/doc.rs` `STREAM_LIMIT: usize = 512 << 20` | A small file can unpack to a huge one |
| Steps to read one page: 5,000,000 | safety measure | `crates/pdf/src/walk.rs` `budget: 5_000_000` | Forms can contain each other |
| Shapes looked at for tables: 1,500 | safety measure | `crates/pdf/src/block.rs` `const MOST_SHAPES: usize = 1500` | Maps have more, and no tables. Their text stays editable |
| Letters in one paragraph: 100,000 | safety measure | `crates/pdf/src/reflow.rs` `text.chars().count() > 100_000` | Setting a paragraph takes longer than it is long |
| One drawn page: 1,536 MB | safety measure | `crates/pdf/src/render.rs` `const PIXELS_MIB: u64 = 1536` | A4 at more than 2,000 DPI. Choose a lower resolution |
| Redaction: 72 to 600 DPI | safety measure | `crates/pdf/src/redact.rs` `(72.0..=600.0).contains(&dpi)` | Every page becomes a picture and is read again |
| Password: 127 bytes | format limit | `crates/pdf/src/protect.rs` `user.len() > 127` | AES-256 in PDF 2.0 |
| Letters in a form field | format limit | `crates/pdf/src/forms.rs` `holds at most {n} characters` | Set by the author of the form |
| Text size: 1 to 1,000 points | safety measure | `crates/pdf/src/draw.rs` `(1.0..=1000.0).contains(&size)` | Larger letters leave the page |
| Matches of a search: 100,000 | safety measure | `crates/worker/src/view.rs` `const MOST_HITS: usize = 100_000` | They travel in one message. Search for a longer text |
| Up to three rendered scan pages and 24 MiB of pixels per viewer | display | `crates/worker/src/view.rs` `Sheets` | Larger pages and pages over 4,096 pixels on either side use direct tiles |
| Up to 96 cached tiles and 64 MiB of pixels | display | `apps/desktop/src/lib/tiles.ts` `budget` | Evict least recently used tiles. Mounted canvases and pending draws can use additional memory |
| Up to eight offscreen pages and 8,192 records | display | `apps/desktop/src/lib/editor.ts` `trimPages` | Retain mounted pages, the current page and active selections and edits separately |
| A drawn part of a page: 4,096 pixels | display | `crates/worker/src/view.rs` `w > 4096 \|\| h > 4096` | The page is put together from parts, at any zoom |
| Steps kept ready for undo: 6 | display | `crates/worker/src/view.rs` `const SNAPSHOTS: usize = 6` | Earlier steps take longer. None is lost |

## Pictures

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| Pixels in memory: 1,536 MB | safety measure | `crates/imaging/src/lib.rs` `DEFAULT_BUDGET_MIB: u64 = 1536` | About 400 megapixels. Small files can claim to be huge |
| WebP: 16,383 pixels on a side | format limit | `crates/imaging/src/codec.rs` `at most 16383 pixels` | Choose another format |
| JPG: 65,500 pixels on a side | format limit | `crates/imaging/src/codec.rs` `at most 65500 pixels` | Choose PNG or TIFF |
| Enlarging: 2,000% | safety measure | `crates/imaging/src/geometry.rs` `above 0 and at most 2000` | Give the size in pixels instead |
| Print density: 1 to 10,000 PPI | format limit | `crates/imaging/src/lib.rs` `(1.0..=10_000.0).contains(ppi)` | Stored as a small whole number |
| Quality: 1 to 100 | format limit | `crates/imaging/src/solve.rs` `quality must be 1 to 100` | The scale of the formats |
| Largest file, lowest quality | user setting | `crates/imaging/src/solve.rs` `b.len() as u64 <= max` | Never exceeded. The result fails instead, with the smallest size reached |

## Conversion

| Limit | Kind | Where | Why, and what to do |
| --- | --- | --- | --- |
| An Office file after unpacking: 2 GB | safety measure | `crates/convert/src/office.rs` `total > 2 << 30` | A small archive can unpack to a huge one |
| A data file for forms: 64 MB | safety measure | `crates/convert/src/formdata.rs` `const LIMIT: usize = 64 << 20` | About a million rows. Split the file |
| Digits of a number in Excel: 15 | format limit | `crates/convert/src/values.rs` `whole.len() + part.len() > 15` | Longer ones stay text, so none is rounded |
| Name of a sheet in Excel: 31 letters | format limit | `crates/convert/src/ooxml.rs` `.take(31)` | Excel refuses more |
| Sentences compared with each other: 3,000 | safety measure | `crates/convert/src/digest.rs` `const COMPARED: usize = 3000` | Longer documents are compared by an even spread, and the result says so |

## Browser preview

- `apps/desktop/src-tauri/src/browser/navigation.rs` accepts up to 8,192 bytes per address command. `address.rs` limits proposed search terms to 32 characters each and rejects words with six or more digits to reduce accidental identifier disclosure. A single word can propose a search only on explicit address entry. `mod.rs` accepts single-line Find text of up to 1,024 UTF-16 units.
- `apps/desktop/src-tauri/src/browser/reader.rs` accepts a 4,096-byte public URL, at most 64 public DNS results and a 1 MiB source. The reader bounds HTML complexity and rebuilt output. DNS, connection and request deadlines are 5, 7 and 20 seconds.
- `apps/desktop/src-tauri/src/browser/library.rs` bounds the bookmark file and toolbar input from disk to 256 KiB. Optional history retains up to 100 distinct addresses in memory. `readers.rs` retains up to 20 eligible closed addresses for this session.
- `apps/desktop/src-tauri/src/browser/writing.rs` bounds selections to 16,384 UTF-16 units, model names to 128 ASCII bytes, language names to 64 UTF-16 units, custom instructions to 1,024 UTF-16 units and complete replies to 512 KiB with at most 32,768 UTF-16 units of suggestion text. Local connect and response deadlines are 2 and 60 seconds. There are no automatic retries.
- `apps/desktop/src-tauri/src/features.rs` uses a fixed 512-byte header and a bounded 64 KiB local record. The Browser guide is compared with the embedded text before use. Only the exact previous guide qualifies for migration. A removed guide stays removed.
- `apps/desktop/src-tauri/src/browser/resources.rs` stores at most 256 bytes of local preferences. Balanced and Save memory target five and two loaded tabs respectively, with minimum inactivity periods of 15 and three minutes. These are adjustable modes, with no limit on open tabs. The scheduler releases one eligible page at a time and waits at least 10 seconds between releases. Optional Linux budget checks use process-tree proportional set size (PSS), measured in MiB. Zero disables the budget. A measurement expires after 60 seconds.
- `apps/desktop/src-tauri/src/browser/session.rs` saves at most 32 open tabs in 32 KiB when the person opts in. `site_prefs.rs` keeps up to 256 sites for each choice in 32 KiB.
- `apps/desktop/src-tauri/src/browser_process.rs` passes up to 8 MiB to Markdown Studio in one handoff, which leaves room for a 1 MiB page with its Markdown signs. A longer text is refused with a reason. A helper that does not close within three seconds is ended.
- `apps/desktop/src-tauri/src/browser/public_proxy.rs` restricts each interactive Linux preview session to 32 simultaneous public HTTPS connections on port 443. Request headers and establishing an upstream connection each have a 10-second deadline. WebKit handles TLS.
- `apps/desktop/src-tauri/src/browser/local_proxy.rs` bounds the optional Linux development relay to 16 concurrent connections per session, 64 KiB HTTP parser buffers, 10 seconds to receive request headers and 30 seconds to obtain response headers. Bodies stream. Same-origin WebSockets require an approved initial page, a validated upgrade and a matching opt-in response. A reviewed project requires an explicit port of 1024 or higher, excludes reserved services and uses IPv4 loopback only.
- `apps/desktop/src-tauri/src/browser/downloads.rs` accepts one active transfer per interactive public tab. A one-use click expires after 30 seconds. Transfer updates are spaced at least 250 ms apart while receiving data. `download_file.rs` reads back 64 KiB at a time and accepts a filename of up to 255 bytes. The filesystem may require a shorter name.
- `apps/desktop/src-tauri/src/browser/readers.rs` accepts a session name of up to 40 Unicode characters for a compact tab label. Control and direction override characters are rejected to keep the name separate from the trusted origin. An empty name restores the default.
- The optional Linux picker in `attachments.rs` accepts recent input for two seconds and checks the active document again on return. The writing review in `selection.js` avoids copying a field larger than 1,048,576 UTF-16 units for revision checks. Use the manual draft for a shorter selection.
