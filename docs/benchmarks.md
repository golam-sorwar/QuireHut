# Local engine checks

## Large table comparison on Linux

In a separate Linux debug run with 100,000 rows on each side, cancelling 100 milliseconds after dispatch previously let all three comparisons finish. After the fix, all three returned cancelled. The median acknowledgment took 21 milliseconds and cancellation finished in 778 to 1,341 milliseconds. With the worker already running, the median acknowledgment took 15 milliseconds. All three workers stopped in 297 to 688 milliseconds. Other builds ran at the same time.

The Linux x64 debug worker and Chromium harness compared two synthetic 300,000-row CSV files by key, with the second in reverse order. The first review appeared after 34.19 seconds. The first reply was 202,160 bytes. Page navigation became available after both source rechecks, at 48.005 seconds. Individual page replies took 10 to 82 milliseconds.

An independent reader checked the full export from page 600: 299,996 matches, three changes and one row unique to each side. The five exceptions took 114 milliseconds to export as CSV. The full 234,457,832-byte JSON export took 13.869 seconds. Cancelling a second export took 34 milliseconds to acknowledge and 133 milliseconds to finish. No cancelled file remained. This was one stress run alongside other builds, not a comparison of packaged releases.

## Desktop workspaces on macOS

On an Apple silicon Mac, the page files and the debug desktop, worker and command line executables totalled 271,598,756 bytes before the workspace changes and 278,052,770 bytes afterwards. Compressing each file separately with Node’s default gzip settings gave 72,032,854 and 73,347,545 bytes. The first build used the original Computer Care base. The second includes subsequent changes from that branch. Neither measurement includes installer packaging or signing.

The local Chromium harness reloaded Home five times per build. The median time from navigation to the first visible main heading was 375.8 ms before and 52.6 ms afterwards. These warm reloads depend on cache state and other work on the computer. They do not measure a cold desktop launch.

## Spreadsheet Studio on macOS

A debug run of `node tests/ui/run.mjs workbook-million` used a CSV with a heading and one million data rows in two columns. The first cells appeared after 252 ms and indexing finished after 387 ms. A keyboard edit to the last row took 129 ms, undo 47 ms, redo 24 ms and Excel save with verification 6,875 ms. At those six points the three worker processes together used 101, 120, 114, 81, 81 and 51 MiB of resident memory. These samples include shared pages and exclude the browser and harness. They do not measure peak memory. A separate reader checked each saved row after the timed save.

On 27 December 2026, an 11-core M3 Pro with 18 GiB of memory ran `FF_PROFILE=debug node scripts/measure.mjs --sheets` and the same command with `--long`. Local tests ran in parallel. Each command generated its own CSV with ten columns and one million orders plus headings. The [timings](performance.md#spreadsheet-studio) include local requests through the broker. The search used an eight-digit order code. Sorting used quantity and campus. Totals for the two summaries were 3,000,000 units and 3,750,000 after pricing. The memory sample sums resident sizes of the harness and its direct children after indexing. The extended run created a new workbook with one million formulas, opened it again and indexed a second CSV with five million orders.

In a separate browser run, `FF_MILLION_ROWS=1 node tests/ui/run.mjs spreadsheet-calculate` opened a seven-column CSV with a million orders in 1.884 s. After filtering the list to 500,000 rows, calculation and summary took 2.562 s. Writing and checking the new Excel copy took 9.976 s. An independent reader checked cell types and leading zeros. A second pass checked every formula address and cached amount in the output column. The original CSV hash was unchanged.

The `answer-sheet` workflow with `FF_MILLION_ROWS=1` served a JSON array with a padded identifier and quantity over loopback. The timed interval started after the initial answer arrived and ended when the last rows became visible in the grid. The transfer took 3,432 ms. The largest page response measured for API and table commands was 78,748 bytes.

With workbook editing, Word formatting and the response transfer included, the built page and three debug executables totalled 291,304,682 bytes or 76,061,930 bytes after compressing each file separately. The preceding build measured 288,466,486 bytes and 75,516,029 compressed bytes. The median of five warm Home reloads was 36 ms, compared with 44.8 ms in the preceding run. These measurements exclude the installer. Load on the machine varied.

## API project checks on Linux

Five paired runs measured user and system CPU time for `projectProblem` in Node 24.22.3 on a shared Linux machine during other builds. The order alternated. The synthetic projects followed `api-secrets.test.ts`. One had 500 requests and 20 environments, each with a variable containing 15,000 copies of the same query parameter. The other had 150,000 quoted variable references in one JSON body and 50 environments.

| Project | Median CPU time before | Median CPU time after |
| --- | ---: | ---: |
| Repeated parameter | 6,032 ms | 737 ms |
| JSON body | 4,559 ms | 3,005 ms |

Every run stopped at the first request with the same warning that the project could not be fully checked. The JSON scan now locates names in the whole body once instead of twice. Its CPU time varied from 2,898 to 6,966 ms before and 2,221 to 4,487 ms afterwards. These measurements exclude project creation and the interface.

Five more pairs isolated the cost of decoding consecutive identical query parameters after the name check had been improved. In the 1,500-request case from `api-forms.test.ts`, median CPU time fell from 663 to 220 ms. Both versions stopped at request 35. With just the final ten requests, the check found the password in the last one.

## HTML messages in Email Sandbox on Linux

On 30 December 2026, a development build of the mail reader read made-up HTML messages on a shared virtual Linux machine with 4 cores of an Intel Xeon at 2.10 GHz. Other programs were running, and single runs of the same message differed by up to a third. The timer covered `parse_mail`, which makes the plain text, the preview and the list of links. The messages that took seconds before the change were timed once. Every other figure is the lowest of two or three runs. A KB is 1,024 bytes here.

| Message | Size | Before | After |
| --- | ---: | ---: | ---: |
| Ordinary paragraphs | 800 KB | 52 ms | 59 ms |
| Ordinary paragraphs | 4,096 KB | 292 ms | 296 ms |
| Only comments that never close | 800 KB | 70 ms | 55 ms |
| Only comments that never close | 4,096 KB | 298 ms | 277 ms |
| A comment that never closes before each style | 200 KB | 1.61 s | 15 ms |
| A comment that never closes before each style | 800 KB | 26.1 s | 48 ms |
| A comment that never closes before each style | 1,600 KB | 100.9 s | 96 ms |
| A comment that never closes before each style | 4,096 KB | 640.3 s | 247 ms |
| The same inside the text of one link | 800 KB | 76.6 s | 112 ms |
| 100 links, each with 64 KB of unclosed comments and `é` as its text | 6,403 KB | 2.27 s | 0.70 s |

The slow messages repeat `<!-- a <style>b</style> `. A single pattern used to find comments, scripts, styles, the head and the title. After each style it searched to the end of the message again for the end of the comment, so four times the size took about sixteen times as long. An unclosed script, style, head or title before each closed comment took 1.6 to 2.0 s at 200 KB and 27 to 32 s at 800 KB. The reader now looks for each kind of closing from where its last search ended. An opening without a closing still hides nothing.

The earlier pattern was slower still when a letter outside ASCII stood beside the openings. With `é` in each repeat, the 200 KB message took 21.6 s before and 14 ms after. At 800 KB the earlier reader gave no answer within 4 minutes, and the new one took 44 ms. The last row of the table repeats `<!--é` in each link text. An ordinary message of that size took 0.52 s before and 0.56 s after. The reader now finds openings without a pattern, so such a letter costs no more than any other.

A message of nothing but unclosed comments was never slow and takes about the same time as before. The reader stops at the last `>`, because nothing after it can be hidden.

The new reader looks at every `<` before the last `>`, so messages full of them now take longer in a development build. A second check on the same machine timed 4,096 KB of each. Unclosed comments with one `>` at the end took 95 ms before and 304 ms after. Nothing but `<` with one `>` at the end took 113 ms before and 801 ms after, or 90 ms and 193 ms with the mail reader optimised. Ordinary paragraphs took 329 ms before and 353 ms after. All of these times still grow in step with the size.

For every message in this table the plain text has the same length as before. Tests compare the new reader with the earlier pattern on 50,000 short made-up texts, and on every character up to U+30FF in each place of a name, after it and inside a closing.

These runs time the reader alone. They do not measure the built desktop program or an optimised build.

## API Studio on macOS

With history enabled, a debug build received a 104,857,600-byte binary response over loopback in 44, 130 and 199 ms. The timer covered the private file write and serialising the first 64 KiB for the page. Other builds ran during this test. It used synthetic data without secret patterns and did not time durable storage or a separate download.

On the combined build, five more loopback runs took 103, 54, 99, 34 and 37 ms through the first response window. The median was 54 ms. After timing, the harness requested the last 64 KiB of every file. Both windows matched the original bytes on all five runs.

Using the same size calculation as the desktop workspaces above, the API build measured 283,468,696 bytes or 74,440,692 bytes compressed. Adding the workbook, document and notebook changes brought the combined total to 285,750,280 bytes or 74,935,347 bytes compressed. The median of five warm Home reloads on the combined build was 37.9 ms. These are development builds.

## Desktop assets

Using the same desktop production build on macOS, the entry script fell from 395.93 to 357.41 kB. The entire built page grew from 8,083,109 to 8,189,791 bytes against `8de35da`. The latter count includes styles, pictures and views loaded on demand. Installer sizes need separate measurements for each system.

## Picture encoding on macOS

Five paired runs used the 4,000 × 3,000 RGB photo from `scripts/measure.mjs`, quality 85 and the release encoder libraries on an Apple M3 Pro. The previous preset copied RGB to RGBA and used speed 6. The large-photo preset used RGB directly, 8-bit output, speed 9 and four threads. Median encoding time fell from 5.01 to 2.88 seconds. Output changed from 914,309 to 887,396 bytes. Peak resident size across the five new processes was at most 284,377,088 bytes. The mean absolute channel difference between decoded outputs was 1.21 on a 0–255 scale.

This isolated test timed the encoding step after JPEG decoding. Other jobs were running. It excludes the app, final metadata and disk write. It does not establish a twofold speedup or perceptual equivalence for all pictures.

With two encoder threads for each preset, the same five-pair comparison measured medians of 22.95 and 7.85 seconds. Output fell from 909,629 to 886,681 bytes. The new processes peaked at 227,639,296 bytes or less. This run overlapped other builds. Limiting encoder threads on this Mac does not reproduce a two-core computer.

## Mac disk image compression

Five pairs of synthetic images contained the same test executable, generated JPEG and seven PDF fixtures. Median disk image size was 4,577,347 bytes with UDZO and 3,843,997 bytes with ULMO. Median mount and copy times were 5.24 and 4.48 seconds on the same Mac under load. Every copied file matched its source byte for byte. This small sample does not predict installer size or installation time for the full app.

## Saving reading positions on macOS

A generated 75-page PDF padded to 200,000,000 bytes was opened twice by the reading tools in one session. We then saved 50 successive page positions. In one debug run on this Mac, the two initial lookups took 984 ms before and 611 ms after. The 50 updates took 28.68 seconds before and 0.18 seconds after. A counter recorded 52 full reads of the PDF before and one after.

This measures file checks and saving reading positions. It excludes drawing pages. The app checks the file size, modification time and file identity before reusing a digest.

## Scanned PDF scrolling on Linux

Run `node tests/ui/scrolling.mjs` after building the web assets, debug harness and worker. If reusing a fixture folder, refresh it with `python3 tests/fixtures/make.py "$FF_FIXTURES"`. The test moves down ten pages and back three at 24 animation frames per page. It checks the full-resolution marker after the reversal. It measures coverage at one point near the centre, excluding gaps between pages.

One Linux x64 comparison used Chromium at 1280 × 800, the production web assets and debug Rust binaries. The CPU was a Xeon Platinum 8573C with a four-core quota. A memory check ran concurrently. Each 120-page scan repeats one 12 MP JPEG with alternating edge marks. The control file has 38 lines of text per page. Each pass had 299 samples. The starting revision was `7d63beb`.

| Document and scale | Missing before | Missing after | Preview only after | p95 frame interval before → after | Final detail wait before → after |
| --- | ---: | ---: | ---: | ---: | ---: |
| Text 1× | 0 | 0 | 0 | 17 → 17 ms | 0 → 0 ms |
| Text 2× | 0 | 0 | 0 | 33 → 33 ms | 0 → 0 ms |
| Scan 1× | 135 | 0 | 3 | 17 → 17 ms | 0 → 0 ms |
| Scan 2× | 269 | 32 | 197 | 17 → 33 ms | 1,102 → 54 ms |

At 2× the longest gap fell from 23 samples to eight. More frames showed content, but most of those showed a preview and the p95 frame interval increased. Under simultaneous compilation a separate pass still missed 106 samples at 1× and 95 at 2×. These results cover a browser harness. Native web views and varied real scans need separate checks.

`FF_PROFILE=debug node scripts/measure.mjs --long` opened a synthetic 100-page scan. The first page took a median 0.11 s in five runs. Over 600 open, draw and close cycles the harness and direct workers rose from 148 to 211 MiB RSS, sampled every 20 cycles. The late growth estimate was 72.6 KiB per cycle, below the 256 KiB alarm. After viewer shutdown RSS fell to 26 MiB and the next open restarted the viewer. This excludes the web view and does not rule out smaller leaks.

## Worker dependencies on Linux

With identical local debug settings and the reader changes, removing unused ONNX attention operators and the optional ZIP encoder reduced the worker from 155,347,712 to 152,672,600 bytes. The earlier reader at `7d63beb` was 155,279,256 bytes. Release installer savings remain unmeasured. The installed library check found no byte-identical shared libraries under the extracted 1.1.0 Debian app directory. It ignores aliases and does not analyse static code inside different binaries.

## PDF scrolling on macOS

Two generated 75-page PDFs ran in Chromium with the local worker at double pixel density. Each file had five passes before and five after the change. Each pass moved ten pages in 240 animation frames, then jumped to page 75. A point 21 pixels to the right of the centre fell on a page for 230 frames. Gaps between pages were excluded.

| File and window | Frames without a canvas at that point before | After |
| --- | ---: | ---: |
| Dense text, light, 1280 × 800 | 210 of 230 | 0 of 230 |
| Scanned pages, dark, 900 × 600 | 206 of 230 | 0 of 230 |

The counts were the same in all five passes. The reader now asks for visible tiles during scrolling and reuses pending requests in overlapping areas. This check measures canvas coverage at one point. It cannot establish when every pixel appeared in a native window.

## PDF memory on macOS

Five paired runs on an Apple M3 Pro with 18 GiB used one synthetic 300 × 400 point PDF padded with whitespace before the final cross-reference pointer to exactly 200,000,000 bytes. Each debug process retained the original buffer, opened the file with PDFium and rendered at 72 DPI. The median peak resident size from `/usr/bin/time -l` was 416,677,888 bytes with a separate copy and 216,629,248 bytes with shared input. This isolates the renderer. It excludes the web view and other app processes.

A separate `FF_PROFILE=debug node scripts/measure.mjs --long` run on the same Mac used a generated 100-page scan. The first page took a median 0.03 s over five runs. Combined harness and worker RSS was 158 MiB after warm-up, 165 MiB after 120 open and close cycles and 16 MiB after the viewer stopped. The highest ten-cycle sample was 170 MiB. The viewer restarted on the next open. Other tests ran concurrently.

## QuireHut Computer Care Recovery on macOS

The local debug harness measured 2,050 synthetic package cache entries with 4,297,064,456 logical bytes in 0.34 seconds. Sparse files made this a test of record handling and same-volume moves. It does not measure storage bandwidth or reclaimed space. One item stayed unselected. A selected file replaced after preview stayed in place. The other 2,048 moved in 15.00 seconds. After restarting, restoring them took 14.83 seconds. An independent content check verified the results.

A second run stopped the test process during a move and again during restoration. Recovery found 100 held files after the first restart and 79 after the second. All 481 original contents matched after the final restore. This covers two interruption points on a single machine.

A later comparison on an Apple M3 Pro with 18 GB of memory and macOS 27.3 moved 2,000 synthetic cache files with debug builds. Writing each folder to disk once for each batch, instead of once for each file, brought the time from 13.3 to 13.7 seconds down to 1.5 to 1.6 seconds, with one run of 3.0 seconds. Runs of the earlier version that skipped files are left out. Every run of the new version moved all 2,000. Other programs were running. Windows and Linux were not measured.

## QuireHut Computer Care folder review on macOS

The debug browser harness on an Apple M3 Pro checked 120 synthetic directories with 200 one-byte files each. A preliminary walk returned progress at 1,973 files. While paused, cancellation took 45 ms from the local request to the cancelled reply. Three subsequent recursive metadata requests took 84, 70 and 70 ms. Each reported 24,000 files, 24,000 logical bytes, zero skipped entries and 100 displayed top-level rows.

Timing used a monotonic clock around the local request. Generation and browser rendering were excluded. The files were freshly written and the filesystem cache was warm. Other checks were running. A large, remote or cold drive can take much longer.

## QuireHut Computer Care Space Map on macOS

An Apple M3 Pro with 18 GB of memory and macOS 27.3 read a generated tree of 70,002 small files. The optimised builds of the earlier and the new code ran by turns, three times each with seven readings. The first reading of all is left out, because it filled the filesystem cache. The earlier code took 174 to 276 ms, with a median of 183 ms. The new code took 60 to 73 ms, with a median of 66 ms. Both found the same files and bytes.

With debug builds, the map of the whole drive of that Mac, about 640,000 files, took 23.1 to 23.8 seconds before and 6.6 to 7.1 seconds after. A saved map was read in 0.8 to 2.2 ms. Drawing the page is not included. Other programs were running. Windows and Linux were not measured.

## QuireHut Computer Care checks on Linux

The Linux desktop checked 4,500 generated Chromium cache entries split between native, Snap and Flatpak locations. Each build ran three times in a fresh profile, with three checks per launch. These are medians for stripped development builds with the same runtime files. The timings end when the desktop accessibility service sees the result. The filesystem cache was not cleared between runs.

| Measurement | 1.8.0 | Earlier review | 1.9.0 candidate |
| --- | ---: | ---: | ---: |
| Launch to Home | 1.50 s | 1.38 s | 1.44 s |
| First check | 1.14 s | 1.22 s | 1.17 s |
| All nine checks, median | 1.07 s | 1.09 s | 1.07 s |
| Peak memory | 378 MiB | 395 MiB | 387 MiB |
| Computer Care open | 358 MiB | 368 MiB | 364 MiB |
| Computer Care hidden | 367 MiB | 381 MiB | 370 MiB |
| Computer Care closed | 364 MiB | 378 MiB | 368 MiB |
| Home idle, one core | 0.3% | 0.2% | 0.4% |
| Installed files | 442.5 MiB | 441.1 MiB | 441.1 MiB |

Memory includes child processes, counting shared pages proportionally where permitted and using resident size otherwise. Samples were taken about every 50 ms. Settled readings cover seconds 12 to 22 after each change. Idle use on the candidate was 0.1% with Computer Care open, 0.2% hidden and 0.2% closed. Launch times varied from 1.36 to 6.83 seconds. The candidate acknowledged Stop in a median of 95 ms. These measurements do not cover installer sizes or other systems.

Unlike 1.8.0, a full recheck measures the drive again. Classifying entries once reduced the separate drive measurement from 0.62 to 0.41 processor seconds. Both reviews counted 45,612 files and 5,191 folders and skipped 5,590 entries. Checking the browser cache alone took 0.42 processor seconds in both. Sharing identical advice reduced the original reply from 1,721,460 to 848,857 bytes without removing individual entries or their checks.

Across the first 360 consecutive checks, median processor time per check was 1.38 seconds in 1.8.0, 1.91 in the earlier review and 1.70 in the candidate, summed across processes. The main application alone used 0.44, 1.07 and 0.85 seconds respectively.

Memory did not reach a clear plateau. Comparing the first and last 30 of the first 120 checks, median memory rose by 8 MiB in 1.8.0 and 23 MiB in both review builds. Over 720 checks, the candidate rose from 422 to 462 MiB, compared with 412 to 443 MiB in 1.8.0. In the last 120 checks the main application stayed within 208 to 210 MiB by 30-check medians, but the web view continued to grow. One minute after closing, the candidate used 433 MiB against 411 MiB in 1.8.0.

After 30 open, check and close cycles, no worker remained. Median memory immediately after the last five closes was 433 MiB in 1.8.0, 458 MiB in the earlier review and 415 MiB in the candidate. A separate allocator probe before the PDF Studio merge found 6.4 MiB of live allocations in the main application after 60 checks and closing, both before and after tuning. The allocator still held unused memory. This probe did not measure the web view.

## QuireHut Computer Care duplicate search on Linux

The debug browser harness searched a made-up library of 60,800 files on a virtual Linux machine with four processors and 8 GB of memory. It held 400 pairs of equal files of about 200 KB. The version before and the new one ran by turns, twice each, with a warm filesystem cache.

| | Version 1.5.0 | In parts |
| --- | --- | --- |
| First groups to review | 5.3 and 6.2 s | 0.49 and 0.51 s |
| All parts | 5.3 and 6.2 s | 6.7 and 6.8 s, in six parts |
| Groups that could be reviewed | 80 of 400 | 400 of 400 |
| Peak memory of the harness | 38 and 39 MiB | 41 MiB |
| Time until Stop answered | 11 ms | 10 and 11 ms |

The search of the whole library took longer, because each part looks at the files again. The time a person needs to review the groups is not included. Windows and macOS were not measured.

## Mixed order on macOS

On an Apple M3 Pro with 18 GiB, macOS 27.3 arm64, a debug CLI run compressed the synthetic `mixed-order.pdf` from 1,490,780 to 481,403 bytes with `compress --max 500000`. The 4.98 s run overlapped other tests. The original SHA-256 stayed unchanged. Generate the file with `python3 tests/fixtures/make.py <folder>`.

qpdf accepted both files. Poppler at 288 DPI showed no changed samples in the six-point text or receipt. The mean absolute RGB differences on a 0–255 scale were 0.893 for the large photograph and 0.255 for its thumbnail. Maximum channel differences were 38 and 8. Both placements still used the same image object. The link and extracted text matched. Tesseract read order 48213 and total 186.40 from the compressed scan.

A second run added a QR code from Developer Tools, the synthetic logo, an editable Reference field with value 0048213 and an Order details bookmark using PyMuPDF. The 1,506,061-byte input became 490,529 bytes under the same cap in 1.21 s. The maximum process RSS was 365,330,432 bytes. The field value, link, bookmark, original hash and extracted text matched. qpdf accepted both copies. At 288 DPI the QR, logo, field, tiny text and receipt regions matched pixel for pixel. The photo and thumbnail mean absolute differences were 0.8931 and 0.2552. macOS Vision decoded `order-48213` from both QR crops. These separately timed runs used different inputs under different loads.

## JSON Studio formatting on macOS

Node 24.24.0 on macOS ran the default formatter on compact arrays of generated records with an integer id, a name consisting of Sample, a space and the id, and an enabled flag alternating from true. IDs began at zero. After one warm-up, five runs gave a median of 0.42 ms for 100 records (4,431 bytes) and 28.58 ms for 10,000 records (482,781 bytes). The timed function parsed, indexed and formatted the source. Parsing each result independently and compacting it returned the input. These figures exclude file access, worker startup, transfer, debounce and rendering.

## Earlier Linux run

These measurements come from a single Linux development run. They cover individual engines. They do not measure packaged application performance.

## PDF compression

The test generated one 894,762-byte PDF with a 1600 × 1200 textured JPEG and searchable text. PDFium reopened every output, extracted matching text and rendered the page at 144 DPI. PSNR covers only the picture region. Higher RGB PSNR indicates pixels closer to the original rendering.

| Method | Output bytes | Reduction | RGB PSNR | Elapsed |
| --- | ---: | ---: | ---: | ---: |
| Ghostscript 10.05.1 ebook | 71,987 | 91.95% | 29.82 dB | 337 ms |
| QuireHut Screen | 66,400 | 92.58% | 32.11 dB | 79 ms |
| QuireHut with a 100,000-byte target | 93,054 | 89.60% | 38.48 dB | 1,412 ms |

The target search kept more detail on this page and finished 6,946 bytes under budget. Ghostscript timing includes launching the process and reading the output. QuireHut ran in memory. The presets have different quality settings, so the timings cannot establish a general speed advantage. This fixture does not establish how small a particular customer PDF can get.

With the project PDFium engine and Ghostscript installed, run the following command.

```sh
cargo test -p ff-pdf --test compression_benchmark -- --ignored --nocapture
```

## Image and media checks

An isolated build with HEIF enabled passed eight selected image regressions in 30.75 seconds. They covered HEIC input, JPEG density and progressive encoding, exact WebP graphics, animation timing and transparency, long GIF inspection and rejection of lossy changes in lossless mode. Four selected image tests also passed in the workspace.

An isolated FFmpeg 7.1.5 test used one second of synthetic 160 × 96 video at 24 fps with a sine tone. All 23 outputs reopened with FFprobe in a 53.07-second run. The cases covered 17 formats, three codec selections, a hardware request, a trim with resizing and frame-rate adjustment, and audio filtering. A hardware request can fall back to software.

Video work was measured on 23 December 2026 on a shared Linux machine with 4 cores and a debug build of the application. The footage is made up: a moving pattern with a white frame and a tone at every full second. Times include the check that plays the result from start to end. The last column is how far the sound was from its picture at the beginning, in the middle and at the end, read with another FFmpeg.

| Work | Seconds | Result | Sound against picture, ms |
| --- | --- | --- | --- |
| 60 s of 1080p30, two parts removed, MP4 | 27.6 | 64.5 MB | 0.1, 0.0, 0.0 |
| The same clip, at most 20 MB | 29.1 | 18.5 MB | 0.1, 0.0, 0.0 |
| The same clip as a small WebM | 121.9 | 6.7 MB | 7.1, 7.0, 7.0 |
| The same clip copied to MKV | 3.1 | 133 MB | 0.4, 0.4, 0.4 |
| Two such clips joined, picture copied | 13.7 | 266 MB | 0.1, 0.1, 0.0 |
| 20 s of 2160p30, MP4 | 39.9 | 112 MB | 0.1, 0.0, 0.0 |
| The same with a part removed, at most 8 MB | 15.6 | 7.5 MB, 1080p | 0.1, 0.0, 0.0 |
| Half to triple speed, 60 s | 9–15 | – | within 25 |

In a file of 4.8 GB and 36 minutes, the list of tracks took 0.1 s, twelve pictures along the file 1.3 to 2.2 s, the loudness curve 4 to 11 s, and a sample of five seconds from minute 33 took 2.2 to 3.5 s, over two runs. The largest process used 274 MiB with 2160p, 191 MiB with 1080p and 95 MiB with the 4.8 GB file.

The checks leave encoding by graphics cards, real HDR footage, battery impact, high-volume recovery and desktop responsiveness unmeasured. Successful probing alone cannot establish audiovisual quality.

## Mac startup and viewer lifetime

A locally staged 301 MiB app used optimized arm64 binaries, embedded desktop assets, bundled engines and a separate application identifier and home. On the M3 Pro above, the first visible main window appeared 2.019 s after spawning the executable. Three subsequent launches took 0.601 s, 0.618 s and 0.665 s. The probe polled for a normal window belonging to that process. This excludes installer checks and opening a document.

After 12 s to settle, the main process used 0.033% of one core over 120.11 s. Samples every five seconds showed RSS falling from 80,928 to 21,248 KiB. WebKit services were excluded and other builds ran during sampling. The Mac installer trial now records CPU time and RSS for one minute after opening a test document.

On the same machine the debug harness and direct workers used 165 MiB at baseline and 194 MiB after 120 open, render and close cycles. The viewer was still running after 20 seconds without a document. With the shorter idle period for an empty viewer, the repeated test started at 171 MiB, held at 181 MiB from cycle 70 through 120 and fell to 9 MiB after viewer shutdown. Reopening rendered the first tile again. These measurements include concurrent builds. They cover one generated 100-page scan and exclude the web view.

## Continuous integration

On Apple silicon with four build jobs and four test threads, 1,502 Rust tests took 269.6 seconds with Cargo. Two runs against the same programs with nextest took 160.1 and 153.3 seconds. With external libraries retained, the workspace compile samples were 128.3, 115.7 and 113.8 seconds before setting the CI development profile for the imaging and resize packages to level 1, and 92.4 and 84.0 seconds afterwards. These samples exclude hosted queues, setup, browser tests and packaging.

The two-package experiment missed the restoration test’s 60-second deadline on Linux with the optional models installed. CI now keeps imaging at level 2, runs that test on its own and uses level 1 only for resizing. The two-package compile times above do not measure this configuration.

With the revised settings on Apple silicon, four nextest threads ran all 1,502 enabled tests in 157.7 seconds. This run used the local translation and restoration models and the media engine. The model installation and use test took 7.1 seconds. These times exclude compilation.

## Browser preview on Linux

### Earlier Home and practice tab measurements

This is a development check on x86-64 Linux 6.18.64 with WebKitGTK 2.52.6, Xvfb at 100% scaling, an isolated profile and external networking blocked. The debug builds used embedded desktop assets, no debug symbols and no incremental compilation. The original executable at fa7e3b3 was 91,205,120 bytes and the preview was 94,108,168 bytes. These numbers exclude other installer files.

| Three runs per build | Median window appearance, range in ms | Median process tree PSS, range in MiB |
| --- | --- | --- |
| Original Home | 1,079 (737–1,113) | 230.14 (228.23–233.00) |
| Preview Home with Browser closed | 614 (607–796) | 233.21 (229.79–234.00) |

Home used the same display and profile settings. Window appearance means a visible window, without checking readiness. The memory reading followed a 14-second settling period. Each run had three one-second CPU samples, too few for the idle target. Runs were sequential with varying machine load. Neither a startup improvement nor a regression follows from those timings.

To repeat the older three-run helper workload, build with the `browser-fixtures` feature and run `python3 scripts/measure-browser.py target/debug/QuireHut --fixtures --cycles 3` on an isolated Linux X11 display with xdotool. The process tree includes the helper, view and network processes. Median time to the controls signal was 971 ms (812–1,244). Median total PSS was 170.56 MiB blank, 294.03 MiB with the two roles and Guide, 258.37 MiB after unloading Guide and 296.63 MiB after restoring it. The restored view was created in 46 ms (21–50). These checks measure view creation, not the first usable paint. The helper figures are standalone totals. They do not measure incremental cost with the editor open.

An earlier prototype completed 30 cycles, including checks at 5, 30 and 60 seconds after final close with no helper descendants left. The later writing build needs the full packaged test on every platform before a release comparison. No competitor or hardware savings are inferred.

### Websites on macOS

A release build and Safari opened the same ten public pages one after another on a virtual Mac with Apple silicon and macOS 27.3: a news site, an encyclopedia article, a code repository, a question site, a newspaper, a shop, a standards body, developer documentation and two product sites. Nobody signed in. Sixty seconds after the last page, `footprint` gave the memory of the application and of all its web processes.

| One run each | Browser | Safari |
| --- | ---: | ---: |
| Empty window | 88 MB, 4 processes | 156 MB, 10 processes |
| One page | 484 MB, 5 processes | Not measured |
| Ten pages | 3,659 MB, 15 processes | 4,034 MB, 19 processes |

The Browser process itself used 51 MB. Websites change, so the totals cannot be repeated exactly. With one still page in view, the process used between 0 and 2.4% of one core in samples of five seconds. The goal is below 1%.

### Sleeping tabs on macOS

Automatic sleep was an experiment. The download has no timer because the engine cannot reliably rule out unfinished work. The last row does not describe the installed app.

Version 1.7.0, the new release build with its default settings and an experimental build with a 30-minute timer opened the same 25 public addresses in the same order on the virtual Mac described above, with eight seconds for each. Nobody signed in or touched a page. The list repeats the video site and the search site, and includes a design tool whose start page never stands still. After the tenth and the last page, each waited five minutes. Only the experiment ran for 30 more minutes. `footprint` gave the memory of Browser and its helpers. Processor time covers 20 seconds after opening and 60 seconds after a wait, in percent of one core.

| One run each | 1.7.0 | New defaults | Timer experiment |
| --- | ---: | ---: | ---: |
| Empty window | 94 MB | 84 MB | 84 MB |
| One page | 379 MB, 1.1% | 387 MB, 0.6% | 425 MB, 0.7% |
| Five pages | 1,589 MB, 12.0% | 1,460 MB, 11.6% | 1,633 MB, 44.8% |
| Ten pages | 4,200 MB, 56.8% | 4,115 MB, 57.2% | 4,357 MB, 60.2% |
| Ten pages, five minutes later | 3,496 MB, 56.5% | 3,432 MB, 53.7% | 3,618 MB, 57.2% |
| 25 pages | 7,675 MB, 29.6% | 7,633 MB, 28.4% | 7,495 MB, 29.9% |
| 25 pages, five minutes later | 6,380 MB, 31.6% | 6,283 MB, 26.9% | 6,296 MB, 28.0% |
| 25 pages, 30 more minutes later | Not measured | Not measured | 1,147 MB, 23.1% |

With the new defaults, no tabs slept and there were 32 processes after five minutes. In the timer experiment the process count fell from 32 to 8. The goal of 10% of one core with ten tabs after five minutes was missed. With a still page in front instead of the last website, no process used more than 0.8% in a separate sample.

We repeated the first five sites five times, alternating which went first, 1.7.0 or the experiment. The median processor readings over 20 seconds were 13.5% and 21.1% just after opening, then 8.9% and 11.6% a minute later. The worst later readings were 11.7% and 20.3%. The page in front changed between runs. These samples do not show a processor saving.

In a separate run with the new defaults, we put 20 copies of the same small page to sleep by hand. Five other tabs stayed awake, including a form with an unfinished comment. Memory fell from 1,292 to 815 MB and rose to 824 MB after waking one tab. The comment stayed in the form. Processor use over 60 seconds rose from 1.5% to 5.8% of one core. These small pages are not comparable with the 25 websites above.

### Downloads and long histories on Linux

These are release builds on a virtual Linux machine with four processors and 8 GB of memory. A test of the guard alone moved 2 GiB between two ends on the same computer. It took 3.351 seconds before and 1.114 seconds after the change, as the median of nine rounds, and the processor time fell by 64%. A real connection is slower than both, so only the processor time helps there.

With 20,000 recorded visits, the toolbar was ready after 402 ms before and 358 ms after the change, as the median of 25 starts. Without visits it took 357 and 358 ms.

### Size of the program

Against version 1.7.0, the trial program without signatures went from 44,389,120 to 40,561,008 bytes on macOS with Apple silicon, and from 54,598,888 to 50,791,016 bytes on Linux. The 15 pictures of Computer Care took 4,536,030 bytes in 1.7.0 and 2,698,075 bytes in 1.9.0. They now take 440,644 bytes. These are not installer sizes.

Version 1.7.0 itself grew from 42,819,848 to 43,894,848 bytes on macOS against version 1.5.0, and from 53,557,496 to 54,301,032 bytes on Linux. Later repairs added a little more.

### Linux project sessions

Build with `cargo build --locked -p quirehut-desktop --features tauri/custom-protocol,project-preview` after the desktop frontend build. On an isolated X11 display at 100% scale with xdotool and loopback available, run `python3 scripts/measure-browser.py target/debug/QuireHut --project --cycles 3`. This starts the packaged-code helper entry point from the debug binary and a temporary synthetic server. It verifies the initial guest, two separate sign-ins, each reload and independent logout. The server stops before sampling the two loaded pages.

Three earlier Linux x86-64 debug trials with WebKitGTK 2.52.6 and external networking disabled returned the following standalone helper process-tree measurements.

| Measurement | Median | Range |
| --- | ---: | ---: |
| Controls ready | 1,018 ms | 857–1,259 ms |
| Blank PSS | 172.68 MiB | 172.04–173.51 MiB |
| Two local sessions PSS | 274.36 MiB | 273.09–275.26 MiB |

The server reported eight matching role checks per cycle and no requests to the second test origin. No tracked descendants remained at 5, 30 or 60 seconds after the last exit. GLib logged a D-Bus name release warning at shutdown. One CPU sample per stage cannot establish steady idle use. These runs do not cover production packages, arbitrary sites, the main window or other platforms.

### Browser helper with the standard tab controls

The restart and CPU checks use the standalone Linux debug executable with the practice tabs hidden. Its size was 95,784,552 bytes and its SHA-256 was `9d8bb73a2b8a749dfd78b9fa1fe938e57753e06857041192a5b35fccb64546a3`. Both runs use the same snapshot in a Debian 13 x86-64 VM, Linux 6.18.64, WebKitGTK 2.52.6 and Xvfb at 100% scale. The VM reported a Xeon Platinum 8573C with a quota equivalent to four logical cores and 16 GiB of memory. Other development work ran on the machine. External networking was disabled.

Run on an isolated X11 display with xdotool installed. Each command creates a separate temporary profile.

```sh
python3 scripts/measure-browser.py target/debug/QuireHut --cycles 30 --after 5 30 60
python3 scripts/measure-browser.py target/debug/QuireHut --samples 60 --after 5
```

Each cycle launches a new helper, checks Library, opens a private tab, switches between it and the original tab, then opens and closes a third tab. It checks that closing restores the private neighbour, returns to the ordinary tab, opens and dismisses Resources and requests shutdown. Both tabs are blank and no website is loaded. The controls signal comes from the helper. Tab timings include keyboard input and detection of a changed native window title. They cannot establish first paint or website readiness. PSS sums proportional memory across the helper and its descendants. The main QuireHut window, Home, installer and incremental cost above an open editor were outside these runs.

| Standard controls, 30 launches | Median | p95 | Range |
| --- | ---: | ---: | ---: |
| Helper readiness | 1,286 ms | 2,638 ms | 850–3,198 ms |
| First visible tab title | 1,311.5 ms | 2,767 ms | 858–3,256 ms |
| New private tab | 68.5 ms | 169 ms | 45–487 ms |
| Switch to ordinary tab | 56.5 ms | 138 ms | 32–310 ms |
| Switch to private tab | 57 ms | 163 ms | 31–261 ms |
| Return to neighbour on close | 43.5 ms | 267 ms | 33–738 ms |
| Helper process exit | 34.5 ms | 215 ms | 15–225 ms |
| One blank tab, total PSS | 173.1 MiB | 174.5 MiB | 119.3–176.2 MiB |
| Two blank tabs, total PSS | 183.0 MiB | 184.2 MiB | 127.0–186.9 MiB |

All 30 cycles completed. The p95 is the 29th observation in ascending order. Excluding the first launch, 21 of 29 restarts missed the provisional one-second readiness goal, with a median of 1,217 ms. The median blank PSS for the first five and last five launches was 173.1 and 173.7 MiB respectively. Shared page attribution varies with machine load. Restarting each cycle cannot rule out memory growth in a continuously open browser.

The process tracker found no remaining descendants after any of the 29 intermediate exits or at 5, 30 and 60 seconds after the final exit. The executable digest was unchanged. Some cycles logged accessibility bus connection warnings. Screen reader access remains unverified.

The separate CPU trial took 60 samples per stage, at least one second apart, with the window focused. It used the whole tracked process tree and treated 100% as one logical core. One blank tab missed the provisional 0.5% target. The helper and WebKit content process each had a median of 0.91%, while the network process recorded no measurable CPU ticks. These readings include the first seconds after opening or switching tabs.

| One sustained trial | Median CPU | p95 CPU | Peak CPU | PSS at end of stage |
| --- | ---: | ---: | ---: | ---: |
| One blank tab | 1.821% | 4.537% | 7.405% | 175.8 MiB |
| Two blank tabs | 1.733% | 7.154% | 11.493% | 186.2 MiB |

### Local development and hot reload

A separate Linux debug build with SHA-256 `110d651a02ab607a39e9b056b7034aa79b48dc8b1952c9caed69208c957a9f9e` opened a synthetic Vite 8.4.5 application at an approved loopback origin. The test server opted in with `QuireHut-Project: allow` on HTTP responses and the WebSocket upgrade. It observed one request for `/class`, a WebSocket connection and a second load of `/main.js` after the module changed. The page reported `START-DRAFT` before the edit and `MODIFIED-DRAFT` afterwards. The text field retained its value without a second page load. The server checked both HTTP and upgrade requests for proxy credentials and found none.

A separate controlled page received a same-origin WebSocket update while HTTP and WebSocket attempts to two other loopback ports failed. Neither test listener received a request. These are functional checks of the tested development server and local route. They do not measure update latency or establish compatibility with every Vite configuration.

### Direct downloads in the Linux preview

These checks used a Linux x86-64 debug build with WebKitGTK 2.52.6 and Xvfb. The executable SHA-256 was `814f1667a57d42ef0496469d1aa96662818300574cfead3e8bea97931dd8a0e2`. The HTTPS fixture in `scripts/browser-fixture.py` ran in a disposable network namespace with only loopback and a test certificate trusted inside that environment.

- Saving a direct attachment produced the exact 28 fixture bytes with owner-only read and write access. The source attribute contained only the HTTPS origin. An existing 24-byte file retained its original digest. Retrying with a different filename succeeded.
- A response that ended after 8 of 28 bytes showed **Failed**. Cancelling at the chooser, cancelling in Resources and stopping the helper during a transfer left no final file or partial directory in the test folder. Neither the scripted request nor the embedded frame opened a save dialog.
- A 917,504-byte transfer completed in a background tab and matched every byte of the fixture. A second transfer continued across a tab switch. Its details stayed out of a private tab's Resources panel. Closing the source tab prompted first. Escape left the transfer running.

In a separate single run of `python3 scripts/measure-browser.py target/debug/QuireHut --project --cycles 1 --samples 3 --after 1 5 30 60`, the standalone helper signalled readiness after 1,484 ms. The blank process tree used 176.5 MiB PSS. Two local sessions used 278.5 MiB PSS. The three one-second CPU readings as percentages of one logical core were 0, 0 and 0.86 for blank and 0, 0.867 and 0 for two sessions. Shutdown took 20 ms. No tracked descendants remained at any of the four checks. This short sample cannot establish sustained idle use, packaged performance or the cost of an active transfer.

### Temporary session navigation and reset

On the isolated Linux x86-64 display with WebKitGTK 2.52.6, the previous preview at `fb5d1c8` opened a second, signed-out tab when the address bar was used to revisit the same HTTPS page. The debug executable with SHA-256 `aff1b9fe5ff7fca13dda8bd782e293a5c342ea0637eedc5659f29d6f0d205072` kept the synthetic sign-in in one tab. **New session** opened a separate guest session. Resetting that tab after a second sign-in returned it to Guest on the next visit. The first tab retained its sign-in. Cookies, local storage, IndexedDB and a request to the server agreed. The HTTPS fixture also verified that **Open another session** proposed the current path after navigation from `/class` to `/downloads`.

For the local project regression, run `python3 scripts/measure-browser.py target/debug/QuireHut --project --reset-session --after 1` on an isolated X11 display with external networking disabled. Cancelling preserved the second sign-in. Confirming cleared it and left the first signed in. These synthetic checks do not establish compatibility with external identity providers.

Three standalone runs used `--project --cycles 3 --samples 3 --after 1 5 30 60` without reset. The first run overlapped other tests. Memory covers the tracked process tree. Readiness measures the native handshake.

| Measure | Median | Range |
| --- | ---: | ---: |
| Ready | 1,054 ms | 1,024–1,995 ms |
| Blank tab PSS | 174.8 MiB | 174.2–178.3 MiB |
| Two local sessions PSS | 276.5 MiB | 276.1–279.5 MiB |
| Helper shutdown | 33 ms | 33–65 ms |

Across nine one-second samples per stage, median CPU use was 1.585% of one core with the blank tab and 0% with two local sessions. Peaks were 3.517% and 2.733%. The blank tab missed both the provisional readiness and CPU goals. These samples are too short to assess sustained idle behavior.
After the last shutdown no tracked descendants remained at 1, 5, 30 or 60 seconds.

### Navigation with an unsaved draft

Run `python3 scripts/measure-browser.py target/debug/QuireHut --draft --cycles 3 --samples 3 --after 1 5 30 60` with the Linux project preview on an isolated X11 display. The local fixture registers a navigation warning after typing. In three runs on Linux x86-64 with WebKitGTK 2.52.6, Enter on Stay and Escape kept the draft page open. Only Leave requested the next page. The new page reported matching Guest state in all four checks.

| Debug helper measurement | Median | Range |
| --- | ---: | ---: |
| Readiness handshake | 1,029 ms | 845–1,744 ms |
| Blank tab process tree PSS | 177.9 MiB | 177.2–181.0 MiB |
| After leaving the draft, one local page open | 233.6 MiB | 232.3–236.5 MiB |
| Helper shutdown | 32 ms | 32–64 ms |

Across nine one-second samples for each stage, median CPU use was 1.742% of one core on the blank tab and 0% after leaving the draft. Peaks were 6.051% and 0.910%. The blank tab exceeded the provisional CPU and readiness goals. A short sample just after startup cannot establish sustained idle cost. No tracked descendants remained after one second in any run or at 5, 30 and 60 seconds after the last run. These figures cover a standalone debug helper before a final toolbar spacing and tooltip adjustment. They do not measure packaged startup or memory added to an open desktop.

### Opening links in separate sessions

On an isolated Linux X11 display at 100% scale, start the HTTPS server as described in `scripts/browser-fixture.py`. Redirect its output to a new `fixture.jsonl` and run the following from the same loopback-only namespace with the test certificate trusted only there.

```sh
python3 scripts/measure-browser.py target/debug/QuireHut --links fixture.jsonl --cycles 3 --samples 3 --after 1 5 30 60
```

Each run rejected a restricted link, cancelled the native link menu’s review and opened an approved link using Ctrl+click. The second tab started as Guest. After a Student sign-in there, the first tab still reported Admin on reload. A middle-click in a private Student tab opened a fresh private session. The fixture checked the cookie, local storage, IndexedDB and server value, using fictional roles. No unexpected request reached the fixture.

| Linux x86-64 debug helper with WebKitGTK 2.52.6 | Median | Range |
| --- | ---: | ---: |
| Readiness handshake | 919 ms | 814–1,334 ms |
| Blank tab process tree PSS | 177.4 MiB | 176.6–179.9 MiB |
| Four interactive sessions PSS | 366.6 MiB | 366.4–369.3 MiB |
| Helper shutdown | 19 ms | 16–32 ms |

The nine one-second CPU readings per stage had medians of 3.234% of one logical core at startup and 11.266% just after opening the fourth tab. Peaks were 9.316% and 20.689%. These initial samples include work immediately following a transition. They cannot establish sustained idle usage or a comparison with other browsers.

A separate run with `--samples 15 --after 1 5` averaged 0.716% of one core over the final ten one-second samples with four tabs. The blank window averaged 2.188% over its final ten samples, still above the provisional 0.5% goal. These are short observations on a virtual display. No tracked descendants remained at the one-second checks or at 5, 30 and 60 seconds following the last shutdown of the three-run series.
