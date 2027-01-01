# Performance

In a [large table comparison](benchmarks.md#large-table-comparison-on-linux), QuireHut showed the first page of a 300,001-entry report in 34.19 seconds. Later pages took 10 to 82 milliseconds each. This was one Linux test with a development build, not a desktop startup measurement.

On the same platform, six comparisons of 100,000 rows per side stopped within 1.35 seconds of choosing Cancel, including three stopped while the rows were still arriving.

The [mixed order benchmark](benchmarks.md#mixed-order-on-macos) took 4.98 s on macOS arm64. The maximum resident set reported by `/usr/bin/time -l` was 327,254,016 bytes. This is a debug process measurement and does not establish a combined peak for all processes.

In a [75-page PDF scrolling check](benchmarks.md#pdf-scrolling-on-macos), pages kept drawing while the reader moved. In each pass through dense text, the number of frames missing the sampled part of a page fell from 210 out of 230 to zero.

In a [reading position check](benchmarks.md#saving-reading-positions-on-macos) with a 200 MB PDF, saving 50 page positions took 0.18 seconds, down from 28.68 seconds. The reading tools read the whole file once across opening and those updates. This was one debug run on a Mac.

In a [200 MB PDF rendering check](benchmarks.md#pdf-memory-on-macos), sharing the input reduced median peak memory from 397.4 to 206.6 MiB. In a separate debug run, the local engine and its workers used 16 MiB after the last viewer stopped. Both checks exclude the desktop window.

In a [12 MP AVIF encoding check](benchmarks.md#picture-encoding-on-macos), the median fell from 5.01 to 2.88 seconds. The encoded file was 2.9% smaller. Check fine detail in the exported picture before sharing.

## Reading scans on Linux

In a [scrolling check](benchmarks.md#scanned-pdf-scrolling-on-linux) at double display density, the number of samples without a page image fell from 269 to 32 out of 299. Previews filled 197 of the samples while details loaded. Frame times still varied, especially under load. A separate 600-cycle check measured 211 MiB of resident memory at the end and 26 MiB after the viewer stopped.

## QuireHut Computer Care

On one Mac, [a grouped cache review](benchmarks.md#quirehut-computer-care-recovery-on-macos) measured 2,050 generated files in 0.34 seconds. Moving 2,048 of them took 15.00 seconds. Restoring them took 14.83 seconds. The files used little real space. A later version moved 2,000 similar files in about 1.6 seconds, where the earlier one took about 13.5 seconds on the same Mac. These times measure a local move and restore, without a permanent deletion.

A [folder review on macOS](benchmarks.md#quirehut-computer-care-folder-review-on-macos) measured all 24,000 generated files in 70 to 84 ms on a warm drive. A cancelled, paused review returned in 45 ms. These timings cover the local folder request only. They do not measure a full Care Check or predict results on other computers.

Reading a generated folder tree of 70,002 files with an optimised build took a median of 183 ms before the map read on several threads and 66 ms after. On the same Mac, the map of the whole drive went from about 23 seconds to about 7 seconds with a debug build. See the [map measurements](benchmarks.md#quirehut-computer-care-space-map-on-macos).

## Desktop workspaces

The [local desktop check](benchmarks.md#desktop-workspaces-on-macos) measured a 1,314,691 byte increase after compressing the built page and three debug executables. Installer sizes and cold launch times can differ.

## Spreadsheet Studio

In a separate two-column test on a Mac, changing the last of a million records took 129 ms. Undo took 47 ms and redo took 24 ms. Saving and checking a new Excel copy took 6.88 seconds. See the [editing measurements](benchmarks.md#spreadsheet-studio-on-macos) for the scope of this test.

Two runs on a Mac with debug binaries and other tests running gave these results. The [local workbook checks](benchmarks.md#spreadsheet-studio-on-macos) describe the fixtures and what each timer includes. The second run also checked a full Excel copy and a larger CSV.

| Task                                              | First run | Extended run |          Target |
| ------------------------------------------------- | --------: | -----------: | --------------: |
| Preview a CSV                                     |     83 ms |       210 ms |          300 ms |
| Index a million CSV rows                          |    493 ms |     1,137 ms |        1,000 ms |
| Harness and worker resident memory after indexing |   290 MiB |      271 MiB |         600 MiB |
| Filter one column                                 |    168 ms |       160 ms |          100 ms |
| Search ten million cells for a code               |    267 ms |       688 ms |          300 ms |
| Sort numbers                                      |    421 ms |       434 ms |          300 ms |
| Sort text                                         |    485 ms |       482 ms |        1,000 ms |
| Find duplicates                                   |    355 ms |       412 ms |          500 ms |
| Group by two columns                              |    972 ms |     1,003 ms |          300 ms |
| Calculate amounts and group                       |  1,818 ms |     2,450 ms | 450 ms combined |
| Create and check a new Excel copy                 |         — |    22,452 ms |        8,000 ms |
| Preview the Excel file                            |         — |        66 ms |          300 ms |
| Index a million Excel formula rows                |         — |    52,613 ms |        3,000 ms |
| Index five million CSV rows                       |         — |     2,882 ms |        5,000 ms |

The filter, numeric sort, grouping, calculation and full workbook operations exceeded their targets. Search and CSV indexing varied between runs. Saving a fresh workbook takes different work from changing one cell in an existing file. These measurements do not establish release performance or peak memory.

## API Studio

In a [Linux check of API projects](benchmarks.md#api-project-checks-on-linux), median CPU time fell from 6,032 to 737 ms for a repeated query parameter. Both versions stopped when they could not finish checking the project for passwords. In a separate project with 1,500 requests, grouping identical query parameters reduced the median from 663 to 220 ms. Each comparison covered five pairs of checks.

A local test transferred one million records to Spreadsheet Studio in 3.43 seconds, including the jump to the last row. The largest measured response to the page was 78,748 bytes.

A 100 MiB local binary answer reached the private file and returned its first 64 KiB in a median of 130 ms during parallel builds. Five runs on the combined build gave a median of 54 ms on the same Apple silicon Mac. This measures a debug build against a loopback server without secret matches. It does not predict internet transfer time.

In a project with 500 requests, one letter typed into an address took 3.9 ms of work in the middle, and 13.8 ms before only the changed request was written again. A JSON answer of 1 MB could be read, folded and searched as a whole 209 to 304 ms after **Send** in three runs, while other programs were being built on the machine. Both were measured with a debug build on a shared virtual Linux machine without a graphics card, against a server on the same machine.

## Email Sandbox

In a [Linux check of HTML messages](benchmarks.md#html-messages-in-email-sandbox-on-linux), an 800 KB message with a comment that never closes before each of many styles was read in 48 ms, down from 26.1 seconds. An ordinary message of that size took 59 ms. At 4,096 KB the times were 247 ms and 640 seconds. The check timed the mail reader alone in a development build, without the desktop program.

## JSON Studio

[Formatting 10,000 generated records](benchmarks.md#json-studio-formatting-on-macos) took a median of 28.58 ms in the local processing function. The page schedules larger previews after a pause in typing and discards superseded results. This measurement excludes the interface.

## Developer Tools

Opening Developer Tools with JSON Studio reads 134 kB of scripts, down from 551 kB. The other tools read between 99 and 302 kB, and Email Sandbox is the largest. These are sizes of the built files before compression. They are not a time.

## Video editor

No speed or memory measurements were recorded for the Video editor in this set of checks.

## macOS engine sample

Run `FF_PROFILE=debug node scripts/measure.mjs` after `cargo all`. On the same Mac, resizing a 12 MP JPEG to 1920 pixels took 0.34 s. Encoding to at most 200 KB took 2.85 s. The highest sampled combined resident memory of the harness and direct workers was 276 MiB. The first tile of a 100-page scan took 0.03 s. Cancelling AVIF took 0.01 s. Resident memory rose from 165 to 175 MiB over 30 further openings and closes. Two endpoints cannot establish whether growth continues. Repeat on release builds and measure native startup and idle CPU separately.

A local development launch on the same host reached a visible 1254 × 784 window in 4.468 s including the build and development server. The window appeared 1.309 s after first observing the native process. A single sample 12 s later showed 0.0% CPU and 134,240 KiB RSS for that process. This sample excludes WebKit helpers. See the [isolated app sample](benchmarks.md#mac-startup-and-viewer-lifetime) for warm launch and two minutes of main process CPU measurements.

## Earlier Linux measurements

Measured on 22 December 2026. These are results from a virtual Linux machine without a graphics card. **Release results on the reference Mac and Windows laptop are pending**, so the brief's targets are not confirmed there.

## Engine

Measured on 4 × Intel(R) Xeon(R) Processor @ 2.10GHz, 16 GiB, linux x64.

| Measurement                      | Result                | Target           |
| -------------------------------- | --------------------- | ---------------- |
| 12 MP JPEG to 1920 px JPEG       | 0.48 s                | within 3 s       |
| 12 MP JPEG to at most 200 KB     | 1.93 s                | no target        |
| Highest memory during these jobs | 165 MiB               | below 512 MiB    |
| First page of a 100-page scan    | 0.07 s                | within 1.5 s     |
| Memory after 30 more openings    | 422 MiB, then 428 MiB | no steady growth |
| Cancelling a running AVIF export | 0.02 s                | within 2 s       |

Repeat with `node scripts/measure.mjs`.

## Queue, copies and starts

Measured on 23 December 2026 on the same kind of machine, a virtual one with 4 cores that other builds used at the same time. Load is the average of one minute. These are development builds, whose own code is not optimised.

| Measurement                                   | Result                                               | Load       | Target                |
| --------------------------------------------- | ---------------------------------------------------- | ---------- | --------------------- |
| 5,000 small pictures resized and saved        | None lost; 4,718 of them in 76 s                     | 3.4 to 8.7 | no target             |
| Pausing, reordering and cancelling that queue | 6 ms, 0.2 ms and 25 ms; 22, 7 and 58 ms at load 12.8 | 3.4        | 150 ms for cancelling |
| 50 heavy AVIF exports of 1.4 MP with Balanced | 482 s, never more than 2 at once                     | 9.8        | bounded               |
| Cancelling an AVIF export, 10 times           | Heard after 0.07 ms, 1.2 ms at most                  | 7.7        | 150 ms                |
| 30 openings and closings of the engine        | 28 ms in the middle, no open files or folders left   | 7.7        | no growth             |
| Window drawn, 30 starts after the first       | 0.62 to 1.24 s, 0.97 s in the middle                 | 4          | within 2 s            |
| Idle processor use over 30 s, Home screen     | below 0.1% of one core                               | 4          | below 1%              |

The first five are printed by `FF_FULL=1 cargo test -p ff-broker --test queue -- --test-threads=1 --nocapture`. The window was drawn on a virtual screen without a graphics card, and each start ended by a signal.

## Packaged application, Home screen

| Measurement                                    | Result           | Target                        |
| ---------------------------------------------- | ---------------- | ----------------------------- |
| Window drawn, five starts after the first      | 0.48 to 0.53 s   | within 2 s                    |
| Window drawn, first ever start (earlier build) | 2.7 s            | no target                     |
| Memory, all processes                          | 211 MiB          | **200 MiB, missed by 11 MiB** |
| Idle processor use over 30 s                   | 0.1% of one core | below 1%                      |

Memory is proportional set size: 101 MiB web view page, 78 MiB application, 21 MiB web view network process, 9 MiB worker. Without a graphics device the web view emulated one, which took 382 MiB in total. The application now turns that off in this case only. Figures with a real graphics card will differ.

The background shapes move only when **Movement** is set to **More**. Moving all the time, they kept a processor core busy where there is no graphics card.

## Writing Markdown

Measured on 23 December 2026 with `FF_PROFILE=release node tests/ui/writing-speed.mjs` on 4 × Intel(R) Xeon(R) Processor @ 2.10GHz, 16 GiB, linux x64, in Chromium with source and preview side by side. Other programs were running on this machine. “Key” is the time from pressing a key to the end of the next drawn frame, over 120 keys (60 for 10 MB).

| Document                       | First view | Key, median | Key, p95                     | Preview behind the key, p95            |
| ------------------------------ | ---------- | ----------- | ---------------------------- | -------------------------------------- |
| 100 KB                         | 0.29 s     | 17 ms       | 31 ms (target: below 100 ms) | 61 ms                                  |
| 1 MB                           | 0.69 s     | 27 ms       | 62 ms                        | 134 ms                                 |
| 10 MB                          | 2.2 s      | 24 ms       | 43 ms                        | 396 ms                                 |
| Table, 200 rows of 12 columns  | 0.30 s     | 18 ms       | 35 ms                        | 1.7 s: it waits for a pause in writing |
| Table, 5,000 rows of 6 columns | 0.33 s     | 16 ms       | 88 ms                        | 1.0 s                                  |

Opening 10 MB took 119 MiB more in the page and 364 MiB more in the worker and the application core together. After opening and closing a 1 MB document 30 times, the page held 10.8 MiB of live data, after 10 times 10.4 MiB; the worker and the core stayed at 85 MiB.

A change to a document with more than a thousand messages, such as broken links, makes the engine read all of it again. At 10 MB that takes about 1.2 s, during which writing goes on and the preview waits.

## Batch

500 photos of 1600 × 1200 pixels, resized to 800 × 600 with the balanced setting: 17.6 s. One extra damaged file was reported by name and did not stop the others. All originals were byte-identical afterwards.

## Text recognition

Error rates on synthetic pages of four lines. The degraded copy has half the resolution, a slight turn, blur, noise and low contrast. Real scans will be harder.

| Language   | Clean: characters | Clean: words | Degraded: characters | Degraded: words |
| ---------- | ----------------- | ------------ | -------------------- | --------------- |
| English    | 0.0%              | 0.0%         | 0.0%                 | 0.0%            |
| Portuguese | 0.0%              | 0.0%         | 0.0%                 | 0.0%            |
| Spanish    | 0.0%              | 0.0%         | 0.9%                 | 5.0%            |
| Bengali    | 0.7%              | 4.5%         | 0.7%                 | 4.5%            |

Use `FF_PROFILE=debug node scripts/measure.mjs --long` to sample memory after each ten openings, check that the viewer stops once no document remains and render a tile again. When all document sessions are closed the viewer now becomes eligible for shutdown after ten seconds of inactivity. The broker checks every five seconds. Open sessions keep the selected resource profile.

## Continuous integration

The [local build and test measurements](benchmarks.md#continuous-integration) cover Rust checks on Apple silicon. Hosted runners vary in speed and availability. The job summary separates waiting for a runner from time spent on the job. The compiler report records which libraries needed work even on a cache hit.

## Browser preview

In [three Linux development runs](benchmarks.md#browser-preview-on-linux), median Home memory was 233.21 MiB with Browser closed, compared with 230.14 MiB on the original build. Both missed the 200 MiB target in this environment. No separate Browser helper was present on Home. In the standalone Browser, median process memory fell from 294.03 to 258.37 MiB after unloading the inactive Guide. The role sessions stayed loaded. Those runs used earlier test pages. Packaged startup and real-site workloads remain unmeasured.

In the separate [Linux project session check](benchmarks.md#linux-project-sessions), the standalone debug helper used a median 172.68 MiB PSS when blank and 274.36 MiB with two local sessions. The pages were loaded from a small test application. These totals do not estimate memory use on general websites.

In [30 later Linux debug runs](benchmarks.md#browser-helper-with-the-standard-tab-controls), median Browser readiness was 1.29 seconds, with a median 173.1 MiB for a blank tab. A separate 60-second sample measured 1.82% of one core at idle. Both readiness and idle use missed the early goals. No helper descendants remained at 5, 30 or 60 seconds after the final close. These figures exclude the main window.

In [three runs with four interactive HTTPS tabs](benchmarks.md#opening-links-in-separate-sessions), the standalone Linux debug helper used a median 366.6 MiB PSS. Median readiness was 919 ms and shutdown took 19 ms. Each tab had its own temporary sign-in store. All pages used a small isolated fixture. Results on complex websites may differ.
