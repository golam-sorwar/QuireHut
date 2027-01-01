---
outline: 2
---

# Developer Tools {#developer-tools-and-email-sandbox}

Open **All tools → Developer Tools**. Choose a tool from the list or type a task such as **Base64** or **cron** in **Search tools**. The shortcuts below follow the app’s order. The two text shortcuts share one set of tabs. Logs, settings, browser recordings and tokens share another. Switch tabs to return to a draft.

Most tools here have the label **On this computer**: they need no connection. Tools that connect say so before they do. [What connects and when](privacy.md#at-a-glance-what-connects-and-when)

If your copy has **Structured Data** and **Code from JSON** as separate tools, those tasks now share [JSON Studio](#json-studio). Check the [release notes](https://github.com/golam-sorwar/QuireHut/releases) for your version.

Choose **Pin tools** to put shortcuts first for this session. Use the arrow keys to move through the list and Escape to leave it. Unpin a tool to put it back in its usual place.

**Expand workspace** in the top right gives the current tool the whole window. **Restore workspace** or Escape brings back the list without losing your input or the open email. If a dialog or search box is open, close it first. Hover over a compact toolbar button to see its name.

Try **Load example** before pasting your own data. It replaces the example fields. In Email Sandbox, use [Send sample email](#test-emails-locally) instead. Copy and save are manual. Check the output for private information before sharing it.

## JSON Studio {#json-studio}

JSON Studio combines **Structured Data** and **Code from JSON**. Choose **Load example** to explore two orders. For your own data, paste into **Input**, drop one UTF-8 file or choose **Open**. Switch views to work on the same data. The original stays on the left until you edit it or choose **Use as input**.

In **Table**, select **Open in Spreadsheet Studio** to pass the filtered rows and visible columns into a new tab (keeping leading zeros such as `00042` and long numeric identifiers). **Create sample data** makes five rows using the table shape, **Send sample email** delivers to a running local Email Sandbox project, and **Show original data** returns to the source.

For a list inside a reply, choose **Records**, then the list you need. Open **Sheet types** to keep a column as text. Ordinary numbers can be used in sums. In an editable sheet a missing field leaves a blank cell. A row with no fields shows `Missing` so it survives saving. Empty text shows as `""` and a null value as `null`. Text that could be mistaken for one of these values appears in quotes, such as `"null"`. Keep the original JSON. Large tables open for review only.

![JSON Studio with the tools in the sidebar and an order formatted beside its source](screenshots/json-studio.png)

### Format and check JSON

1. Choose **Format → Beautify** and set the indentation. Try **Compact** for fewer lines or **Minify** to remove spacing. Key order, repeated names and number spellings such as `1.00` are preserved by default.
2. Open **Options** to sort keys, keep short arrays on one line, change Unicode escaping or choose line endings. Turn off **Live** and choose **Process** to run on demand.
3. For a syntax error, inspect the first reported line and column. If **Review fixes** appears, compare the proposal with your input before choosing **Apply fixes**. **Undo** restores the previous input after an applied change.
4. Choose **Copy** or **Save…** on the result. **Copy input** takes the source instead. Save work you need before closing the tab. Only appearance preferences are remembered.

To check the shape of the data, paste a local JSON Schema under **Format → Options**. You can use `type`, `properties`, `required`, `items`, `additionalProperties`, true or false, and references to definitions inside the same schema. Select an issue to find it in the input. Unsupported rules, missing definitions and outside references stop the check. QuireHut downloads nothing.

### Explore, edit or export a selection

- **Tree** and **Graph** share a selection. Search for a key or value, then select it to find the source. Copy its value, JSON Pointer or path. Repeated names can share the same path. Choose **Edit**, enter a JSON value and review the result of **Apply edit**.
- **Table** works on records. With the example loaded, filter for `Luna`. Click a heading to sort, then hide any columns you want to leave out. **Copy** and **Save…** export the visible columns of matching rows as CSV. Filtering searches hidden columns too.
- **Generate Code** uses the whole input, or choose **Generate from selection** on a record or array. Use the × beside the path to return to the full input.

### Compare two versions

In **Compare**, put the second document in **Compare against JSON**. Try `{"qty":1}` and `{"qty":1.0}`. **Semantic** treats the numbers as equal and ignores object key order. **As written** shows the spelling change. Its whitespace option ignores spacing outside strings.

Arrays normally compare in order. If records move, set **Match arrays by** to a unique field such as `id`. For a patch, clear that choice. In **Options**, choose JSON Patch or Merge Patch. Check the scope and preview before applying. Merge Patch deletes a field set to null. Use JSON Patch to store an actual null.

To try a patch you already have, use **Format → Paste a patch…**. JSON Patch accepts add, remove, replace, test, move and copy. A failed test stops the whole patch and leaves your input unchanged. Preview the result before applying. **Undo** restores the earlier input. Save a separate file to keep the changes.

### Convert formats or generate code

For a large **.jsonl** or **.ndjson** file, choose **Open**. Above 2 MiB the editor stays unchanged. QuireHut checks each line, counts empty or invalid lines and lists the first 50 rejected line numbers. **Cancel inspection** leaves partial counts. Use UTF-8 and split records larger than 1 MiB. This checks the spelling of the data, not whether it meets a schema. A large **.json**, **.geojson** or **.topojson** file is checked in the same way as one document. It stops at the first problem and shows where it is.

Under **Convert → Other format**, choose **Transform** to pick a list and map fields to new names. A missing field stops the result. **Copy recipe** and **Paste recipe** reuse your choices. To make examples, select **Sample data**, supply a local schema or template and set a count and seed. Some rules cannot produce a sample. Simplify the rules or lower the count.

**Convert** supports YAML, TOML, simple XML, CSV and JSON Lines. Choose the format and check the direction arrow. **Use as input** moves the result to the editor and reverses the direction. CSV options include the delimiter, header, flattened objects and text for null values. Imported CSV fields are strings. Spreadsheet formulas get a protective apostrophe on export.

Check numbers, dates and key order after YAML or TOML conversion. XML import drops the root name and comments and groups repeated tags into arrays. Namespaces, mixed content and attributes other than `type` are unsupported.

**Generate Code** offers TypeScript, Dart, PHP, SQL, JSON Schema, Python, Go, Rust, C#, Java, Kotlin and Swift. **Options** changes with the target. For example, choose nested models, a PHP namespace, or a SQL dialect and statement type. If a column mixes large integers with decimals, select a narrower sample. Check optional fields, numeric ranges and database constraints. QuireHut never runs the generated code.

Use the [JSON Studio shortcuts](shortcuts.md#developer-tools) to find and replace, jump to a line, beautify, process or save. Drag the divider or focus it and use the arrow keys to resize the panes.

[JSON Studio file limits](limits.md#json-studio) · [All Developer Tools](#other-tools)

## Text & Encoding {#text-encoding}

Choose **Transform → Base64**. Paste `Hello`, choose **Encode** and check for `SGVsbG8=`. Choose **Use as input** to decode the result, or **Undo** to return to the original. Base64 is reversible. Keep private details out of shared examples.

- **Open** reads a [text file](limits.md#developer-tools). Under **Options → Open as**, choose **Auto · Unicode** for UTF-8 or a file with a UTF-16 byte order mark. For unmarked UTF-16, choose LE or BE. For older files, try Windows-1252 or ISO-8859-1. Reopen after changing the setting. Turn off **Live** to edit without refreshing the result. Choose **Process** before copying or saving. **Options** includes padding, line wrapping and strict error handling for Base64. Choose the standard or URL-safe alphabet beside the direction.
- **Convert a file’s encoding** — Open a file and check accented letters and punctuation. Under **Options → Save as**, choose the destination encoding. **Save input as…** saves the source text without applying the transformation. **Save…** on the output saves the processed result. For Unicode you can choose a byte order mark. It starts on for UTF-16. If a character cannot be represented, the save stops. Choose UTF-8 to keep it.
- **URL** encodes a single value. Try `tea & cake` to get `tea%20%26%20cake`. Use **Form +** for form fields or **Query round-trip** for repeated keys, blank values and fragments.
- **HTML entities** handles escaped characters as plain text. **Unicode** shows code points and hidden characters. Review changes before applying a different normalization form. **Case**, **Escape** and **Statistics** help with naming, string literals and counts.
- **Lines** can trim spaces, remove empty lines, sort and remove duplicates. Paste `pear`, `apple` and `pear` on separate lines. Choose **Sort A→Z** and **Keep first** for two distinct lines.
- **Add step** collects transformations. Choose **Pipeline** to review and reorder the steps. If one fails, correct it before continuing. **Save preset…** saves the settings separately from the input. Use **Load preset…** to repeat the process on another list.

![The Lines tab sorts seven lines and removes two duplicates while keeping the input visible](screenshots/developer-lines.png)

[All Developer Tools](#other-tools)

## Logs & .env Compare {#logs-env-compare}

Choose **Log Filter** or **.env Compare**. The same row also opens [HAR Inspector and JWT Decoder](#har-jwt-inspector).

- **Log Filter** — Paste a short excerpt or open large logs directly. Choose the file encoding beside **Open**. Auto reads UTF-8 and recognises UTF-16 with a byte order mark. Pick a level and enter a search term. **Options** lets you narrow the time range and include entries without a time. Browse matching events in groups of 200. **Fold repeats** groups similar messages. Use **Raw lines** for context or **Copy masked JSON** for the selected event. For pasted text, **Copy** and **Save…** use the filtered report.
- **Read a large file** — The read-only input shows one section at a time. The position bar shows the first line and how far you have read. Use **Next section**, **Previous section** or **First**. **Find next match** searches later sections using the current filters. **Stop** keeps the displayed section. Reopen a file if it changes on disk. Use **Clear** to return to pasting.
- **Choose the report scope** — **Copy section** and **Save section…** cover all matches in the current section, including other event pages. **Save all matches…** scans the whole file from the beginning and saves a masked UTF-8 report. If the [report limit](limits.md#developer-tools) is reached, narrow the filter or save sections separately.
- **.env Compare** — Enter `PORT=3000` under **Baseline** and `PORT=4000` under **Compare with**. Choose **Changed** to see the difference. **Swap** reverses the comparison. Review duplicate keys and parsing warnings. The status filter changes the table. The masked report includes all compared keys. Use **Keys template** for names without values.

![A UTF-16 log filtered to show an error and its stack frame near the end of the file](screenshots/developer-log-file.png)

![The settings comparison shows changed, added, removed and unchanged keys for two example environments](screenshots/developer-settings.png)

**Before sharing** — Source text can contain private details. Since version 1.0.0, **Reveal locally** affects the result on screen. Copy and Save still mask recognised secrets. Add custom sensitive names under **Options**. Older builds can include revealed values in the output. Turn reveal off and check the actual report for private paths, identifiers and unusual fields.

[All Developer Tools](#other-tools)

## HAR & JWT Inspector {#har-jwt-inspector}

**HAR Inspector** reads a local browser recording without repeating its requests. Choose **Load example**, then filter for failed requests. Select a row to inspect the address, headers, query, request, response or recorded timing. **Options** changes the sort order. **Compare** accepts a second recording. A missing duration is unknown. A hidden or omitted body may leave little to inspect.

**Copy** and **Save…** always produce the masked report for **all requests**, including other pages and filtered-out entries. Review it before sharing. The [command line](cli.md#compare-and-inspect-files) also creates masked reports.

**JWT Decoder** displays the stated algorithm, issuer, subject, audience and times. **Show token** temporarily exposes the original text. Leave it off when sharing your screen. **Open timestamp** takes the stated expiry to **Unix Time** in seconds. Use **Restore previous input** to return to the earlier time and unit.

Decoding does **not** check the signature. Dates do not prove a claim is genuine. Copied and saved claims may identify people. Use the sample when testing.

[All Developer Tools](#other-tools)

## Email Sandbox {#email-sandbox}

**On this computer.** Capture messages from a development app on this computer. The sandbox listens on this computer only. It accepts mail for any recipient and never forwards it. Use made-up addresses and content. Messages and attachments stay on disk after you stop capture.

The four buttons at the top open **Inbox**, **Connection setup**, **Failure simulation** and **Activity and storage**. Hover over each icon to see its name.

[Start a test](#test-emails-locally) · [Inspect a message](#inspect-a-message) · [Test retries](#test-retries) · [Projects and storage](#mail-projects) · [Troubleshooting](#mail-troubleshooting)

### Test emails locally {#test-emails-locally}

1. Open **All tools → Developer Tools → Email Sandbox**. Use the default project or select an existing one. Choose **Start** and check that **SMTP** shows **Running**.
2. Open **Connection setup**. Under **Verify with a synthetic sample**, choose **Send sample email**. Open **Inbox** and look for **QuireHut sample email**. This confirms that the sandbox can capture mail before you change your app.
3. Return to **Connection setup → Copy configuration**. Choose your framework under **Setup for** and select **Copy configuration**. Apply it only to your local test app. If you enabled SMTP authentication, use **Copy with credentials** and keep the result private.
4. Trigger a different message in your app, such as a password reset for `you@example.test`. Find it in **Inbox** and [inspect the message](#inspect-a-message). The built-in sample alone cannot confirm your app's settings.
5. Keep QuireHut running while you test. Choose **Stop** when finished. You can also start or stop SMTP and the API separately in **Connection setup**.

| Default setting | Value |
| --- | --- |
| SMTP host and port | `127.0.0.1` on `1025` |
| Encryption | Plain SMTP. Turn off TLS and STARTTLS for this local connection. |
| SMTP authentication | Off unless enabled in **Project settings** |
| Local REST API | `http://127.0.0.1:8025` when enabled and running |

Use the addresses shown for your project if they differ. Examples use saved settings. Choose **Save and apply** after edits. Setup includes Laravel, PHP, Node.js, Python, Django, Ruby on Rails, .NET, WordPress, Docker and generic SMTP.

**Local access matters.** Both services listen only on loopback. The REST API has no separate token. Other local programs can read or change mail while it runs, even with SMTP authentication enabled. Turn off **Enable local REST API** if you only need SMTP.

[All Developer Tools](#other-tools) · [Run a sandbox from the command line](cli.md#inspect-local-test-email)

### Inspect a message {#inspect-a-message}

Search the inbox or filter by **Unread** or **Starred**. A **Repeated** marker helps identify duplicate sends. To compare two deliveries, choose **Select emails**, tick two messages and choose **Compare two messages**. On a narrow window, **Back to inbox** returns to the list.

Open a message and choose **Expand workspace** to compare widths without losing the selection. Comparing two widths shows the **same email** at two sizes. Comparing two messages checks **different deliveries**.

![An expanded Email Sandbox showing the same sample email at 1024 and 375 pixels](screenshots/email-sandbox.png)

| Reader tab | What to look for |
| --- | --- |
| HTML | Check the layout at desktop and mobile widths. Compare widths, change zoom or try the dark preview. Remote images and scripts stay blocked. Embedded images are optional. |
| Text | Check the plain-text alternative and whether the instructions make sense without pictures. |
| Source | Inspect the HTML markup behind the preview. |
| Headers | Compare the SMTP transaction with the message headers. A Bcc marker identifies a recipient found only in the transaction. Sender authentication shows what the headers claim. It cannot verify the sender. |
| Raw | Inspect the outline of message parts and the original message. Check the original if the outline is incomplete. |
| HTML checks | Compare the words in HTML and plain text. Look for missing anchors and embedded images. Links to other sites are never opened or tested. Choose a line number to see the source. The local [Can I email](https://www.caniemail.com/) data covers Apple Mail, Gmail, Outlook and Yahoo Mail. The preview approximates the layout. |
| Spam analysis | Review the local [SpamAssassin](https://spamassassin.apache.org/) rules that matched and their points. This estimate cannot predict delivery or verify sender authentication. |
| Dev tools | Copy a verification code with its leading zeros, inspect uncertain matches, find reset or activation links, or download the message as EML. |

Attachments appear below **HTML** and **Text**. Preview supported pictures, text, JSON, CSV and PDF pages. Use **Full width** or zoom to inspect details. HTML, SVG and archives are save-only. [Check size and preview limits](limits.md#email-sandbox).

**Links and network access.** Selecting an external link copies its destination. If the displayed address differs, check the warning before choosing **Copy target**. QuireHut never opens the destination or queries online blacklists. [Network and storage details](privacy.md#network-access)

### Test retries {#test-retries}

1. Open **Failure simulation**, choose **Preset: 451 retry once** and select **Save rules**. The warning banner shows when simulations are active.
2. Send a test message from your app. Check **Activity and storage** for the rejected attempt. Have your app retry and check **Inbox** for the accepted message. The sending app controls retries.
3. Choose **Disable all** in the banner to return to normal capture.

Rules run in order. Narrow a test by sender, recipient, subject or count where the SMTP stage allows it. Empty filters can affect every message in the project. Other tests include permanent rejection, rejected recipients or authentication, slow replies, dropped connections, size limits and rate limits.

### Projects and storage {#mail-projects}

In **Connection setup → Project settings**, open **Advanced settings, retention and projects**. Choose **Add project** for a separate inbox. Give simultaneously running projects different ports. You can set routing tags, change notifications and enable **Start automatically with QuireHut**. Notifications hide message details by default.

Use **Import EML files** to inspect saved messages without sending them. **Export MBOX snapshot** makes a mailbox copy. Treat both formats as private.

Review retention for age, message count, total bytes and attempt history. Check how many items will be removed and whether stars protect messages. In **Activity and storage**, **Clear messages** keeps attempt history and checkpoints. **Clear attempts** resets simulation counters. **Delete project** removes the project and its mail.

### If mail is missing {#mail-troubleshooting}

- **No sample arrives.** Check the selected project, clear inbox filters and choose **Test SMTP**. Check for an active simulation. If another program owns the port, choose a free port, save and copy the updated configuration.
- **The sample arrives but your app's mail does not.** Compare your app's host, port, authentication and encryption with the saved settings. Reload the test app's configuration. In Docker, `localhost` usually points to the container. See the Docker example for ways to reach host loopback.
- **Mail arrives but automation times out.** Check **Test API** and use the project's actual API address. Take a checkpoint before triggering the message, then wait for a newer message with the expected recipient or test header.
- **The mailbox is already in use.** Connect to the running API or start an isolated test with `quirehut-cli mail serve --temp`. The desktop app and terminal cannot own the same persistent mailbox at once. [See the command-line examples](cli.md#inspect-local-test-email).

[All Developer Tools](#other-tools)

## QR & Barcodes {#qr-barcodes}

Use **Create** for QR, EAN-13, Code 39 or Code 128. Choose **Check image** to read a saved picture, or **Batch** to check a list and export printable PDF labels.

### Create and save a code

1. Choose **Create → Link or text**. Enter `https://example.test/order/42`. You can also prepare a Wi-Fi connection, contact, email, phone number, text message or calendar event. QuireHut never opens a link, joins a network, calls or sends a message.
2. For a barcode, choose **EAN-13** and try `4006381333931`. Enter 12 digits to calculate the last digit. **Code 39** keeps leading zeros and accepts up to 40 uppercase letters, digits, spaces or `- . $ / + %`. Leave out the start and end marks. **Code 128** accepts up to 80 printable ASCII characters.
3. Choose **Save SVG…** for a scalable picture or **Save PNG…** for a bitmap. The print sizing guide estimates physical size. Changing the guide does not resize the saved picture. The separate text controls copy or save the code content or validation message.

**Keep Wi-Fi codes private.** The text preview hides the password, but the code and copied or saved payload can contain it. **Clear** in Create removes the fields for every code type.

![An EAN-13 example with a valid check digit, its barcode preview and separate picture and text actions](screenshots/developer-codes.png)

### Check a picture

Choose **Check image → Open image** and select the PNG you saved or another supported [PNG or JPEG](limits.md#developer-tools). QuireHut compares the decoded type and text with the current Create form when possible. Choose **Show decoded text** only when it is safe to display. Check the printed code at the intended size too.

### Print a batch of labels {#plan-a-batch}

For a list with different headings, choose **Map columns**. Pick the value to encode, the label and the number of copies from CSV headings or top-level JSON fields. Put long identifiers in quotes in JSON. Check repeated values before printing. A repeat can be intentional and still prints.

Choose **Batch**, pick a code type and choose **Open CSV or JSON…** or paste a list. Select the encoding beside Open for older files. Use one CSV line per record or a JSON array of records. For EAN-13, try the sample below.

```csv
payload,label,copies
4006381333931,Order A,2
5901234123457,Order B,1
```

1. Use strings for codes that start with zero. Each row needs a payload. A label prints below the code. Copies default to one. The example makes three labels.
2. Choose **A4**, **US Letter** or **Custom**. Set columns, rows, margin and gap in millimetres. To reuse a partly filled sheet, set **First slot**. With two columns and **Across first**, slot 3 starts the second row. **Down first** fills each column before moving right.
3. Review the numbered layout. Numbers refer to the source rows and do not print. Fix invalid entries or check **Export valid rows only** to accept the exclusion count. Split lists over 500 records first.
4. Choose **Export PDF…**. **Cancel export** stops work before the new PDF is put in place. If a code or caption will not fit, try fewer columns or a shorter label. The whole export stops if a row cannot be printed safely.
5. Print one page at actual size. Check the spacing on your paper and scan a sample. Codes and captions can contain private information.

For individual pictures, choose **SVG images in ZIP** or **PNG images in ZIP** instead of PDF. Check the list and choose **Export ZIP…**. Each copy has its own picture, named by the source row and copy number. Captions stay out of the pictures. **Cancel export** leaves the previous file in place.

![Eight valid labels on two sheets with two exclusions confirmed and a numbered layout of the first page](screenshots/developer-labels.png)

[All Developer Tools](#other-tools) · [Command line](cli.md) · [Technical limitations](limitations-reference.md)

## Design & Web Helpers {#design-web-helpers}

- **Color** accepts HEX, RGB and HSL. Inspect the converted values, including OKLCH, and send a shade to **WCAG Contrast**. Pick a backdrop for transparent colors. Review the ratio and suggested foreground before choosing **Apply**.
- **Gradient** previews linear, radial or conic backgrounds. Add a stop, change its position or opacity and copy the CSS.
- **CSS Units** uses your root, parent and viewport sizes. With a 16 px root and a 20 px parent, 24 px gives 1.5 rem and 1.2 em.
- **HTML Preview** — Choose **Load example** or paste a snippet. Try **Mobile**, **Tablet**, **Desktop** or a custom width. Turn on **Compare** for a second width. Adjust the zoom and try **Dark** or **Images**. Remote resources stay blocked.
- Use **Text**, **HTML Source**, **HTML Check** and **Tech Info** to inspect content and warnings. Separate CSS affects the preview only. **Copy** and **Save…** use the sanitized HTML. Open [Email Sandbox](#email-sandbox) to inspect a captured message. Email apps can display the same content differently.

![Gradient controls beside a preview and the generated CSS for three color stops](screenshots/developer-gradient.png)

[All Developer Tools](#other-tools)

## Dev Utilities {#dev-utilities}

Use the tabs above the input to move between these utilities and [Text & Encoding](#text-encoding). **Clear** affects the active utility. Selecting another tab keeps its draft.

- **Number bases** converts whole numbers between binary, octal, decimal and hexadecimal. Choose the input base first. Long numbers keep all their digits.
- In **Regex**, check named groups and add examples that should match or fail. Review the replacement before copying it. In **Cron**, use a sixth field at the start for seconds. When the clocks change, the preview explains skipped or repeated times. For a starting time, include the difference from UTC, such as `2026-10-25T01:30:00+01:00`.
- **Regex** — Try `order-(\d+)` with `order-42 order-73`. Select the second match to inspect `73`. Enter `id:$1` to preview a replacement before **Apply**. Read any [search limit](limits.md#developer-tools) notice before relying on the result.
- **UUID** — Choose random **v4** or time-ordered **v7**, set a count from 1 to 500 and choose **Generate**. Changing uppercase, hyphens or the output format keeps the same IDs. Copy one or save the list as text, CSV or JSON.
- **Unix Time** — Try `1735689600` in seconds or `1735689600000` in milliseconds. Both give midnight UTC on 1 January 2025. Choose a time zone to check the local date. **Batch** takes one value per line. Check warnings for skipped or repeated local times when the clocks change.
- **Cron** — Enter `0 9 * * 1-5` for weekday mornings at nine. Check the next runs in your chosen time zone. If you restrict both the day of the month and the weekday, either can match. The preview never schedules a job.

[All Developer Tools](#other-tools)

## API Studio {#api-studio}

**Connects when you ask.** Connecting is part of the job of API Studio. It says where before it connects.

Choose **Try an example** for a first answer: it opens three requests and a test server on this computer, ready for **Send**. Or choose **New project**, **Open project** or **Import**. The [command line](cli.md#run-a-local-api-project) can run a saved project against a local server with a row of data per run.

The bar at the left leads to **Requests**, **Environments**, **Mock server**, **Live**, **Sample data** and **History**. Right-click it to hide what you don’t use. Each one shows its list beside the bar, with a search and, where you can add something, a **+**. Drag the edge of the list to change its width, or close it with **Show list**.

Use **New request**, the **+** above the list, to choose a method and address, or paste a cURL command into the address. Set query fields, headers and a body. A number or dot marks a section that holds something. Open requests in tabs and organise them in folders. To move a request or folder without dragging, right-click it or press **Shift+F10** and choose **Move to folder**. A dot on a tab means that request isn’t saved yet. **Undo** brings a removed request back while the project is open.

A pasted command works as in a terminal, also as `curl.exe`. If it skips certificate checks with `-k`, QuireHut says so and still checks certificates.

For a variable named host, write <code v-pre>{{host}}</code>. Type two opening braces to choose from your variables. The ones a request uses stand below the address with their values. Press one to change it under **Environments**. A value can use other variables. If one leads back to itself, the request says so before **Send**. Mark credentials as secret before typing them. Keep them out of plain text.

**Save** stands beside **Send**, and at the top right in the other areas. It remembers the file you choose. When nothing has changed, it says that there is nothing to save. **File** holds **New project**, **Open project** and **Export project** as well. Saving checks for outside changes before replacing the file and offers a copy if the original changed. An older project opens without changing the source. The first save keeps a copy of the old file beside it. Checks that belong to no request are kept until you place or remove them under **Checks**. Secret fields reopen empty, including after recovering unfinished work. When a project can’t be opened, the message names the line or the request to look at.

### Read an answer

To compare later replies, open **Expected**, choose **Preview expected answer** and check the covered values before saving. QuireHut keeps the status and covered JSON for this request and environment until the project closes. To use a reply after a restart, choose **Keep reply on this computer** and check the preview. **Clear history** deletes kept replies. Choose **Ignore** on a difference to skip that field at that exact place. Expand **Ignored fields** to see what changed and which choices no longer apply. **Restore** includes a field again. The comparison accepts complete JSON up to 2 MiB and shows up to 100 differences. It cannot check covered values.

After a lost reply, use **Review remaining**. Check the server before choosing to repeat any write. Changing **Rows at once** or **Stop at the first failure** keeps the results. **Start over** clears them after confirmation and can repeat earlier writes.

The answer stands beside the request or, with **Response below**, under it. **Body** shows it with colours. **Raw** shows it unchanged, **Table** as rows and **Preview** draws a web page without running or loading anything in it. Search finds text. **Fold** opens a list where you can copy the path or the value of an entry. A path joins names with dots, such as `0.stock.shop`. A name with a dot, space or quote stands in brackets, such as `["a.b"]`. Checks and kept values read the same paths. **Compare** shows what changed since one of the last five answers, or against an example of your mock server. Only the answers you see are kept, until you choose another request.

### See what was sent

Choose **Console** on the last line to list the requests of this session, newest last. Each line shows the method, the address, the status, the time and the size, and says what went wrong. Requests of a folder run are there too. The list keeps the last 200 in memory, writes none of them to a file, and empties when you open another project. Secret values are covered. An address that is hard to check for secrets shows only its server.

### Choose a destination

The last line says where requests may go. **This computer only** is how you start. If the address leads elsewhere, the line names that server and says that it is not allowed. After you allow other servers, it shows where the next request goes.

Start with the local example below. To contact another server in the desktop app, open **Environments** and turn on **Allow requests to other servers**. Check the destination before **Send** or Ctrl+Enter. **Not encrypted** means others on the network may read the request. Prefer HTTPS. A custom proxy, certificate authority or client certificate applies to the session. Use PEM files.

Use **Sign-in** for an API key, Basic, Bearer or OAuth 2. A folder can supply sign-in settings. Client credentials use a token endpoint. Browser sign-in opens the provider in your system browser and waits for a local return with PKCE. The provider must allow the return address. Tokens and cookies stay in memory. Mark a sensitive environment as protected to review changes before sending.

A request to another server can follow up to ten redirects. Check the redirect list. A different host, port or scheme loses sign-in details, cookies and request headers. A redirect that would replay a write across this boundary can stop the request. The local HTTP client returns the redirect itself.

### Import and run

For a request that should ignore the cookie jar, choose **Headers → Omit session cookies**. This neither sends stored cookies nor changes them when the reply arrives. Cookies entered by hand still go out. The choice resets when you reopen the project.

After a run, choose attempts in the **Report** column and select **Review report**. Save Markdown, open it for editing or send the summary to Document Studio. It lists numbered attempts, times, statuses and outcomes without names, addresses or bodies. The other export formats still include the whole run.

1. **Import** a cURL request, Postman 2.1 or Insomnia collection, OpenAPI 3 JSON or YAML description, or HAR recording. Use **Compare with this project** to review matches, additions, conflicts and missing requests. **Add new requests** leaves your existing requests and checks alone. Recognised credentials become empty secret fields. Supported Postman assertions become checks. Other scripts are skipped and never run.
2. In **Checks**, test the status, time, a header, a field, a count or the shape of the answer. In **Before and after**, keep a returned field such as `id` for the next request in the row.
3. Choose **Run folder** and select a CSV or sample rows if needed. Check which values each request needs. Review every destination. Requests run in order within a row. Start with one row at a time for writes. Group the results by request, status or outcome. Check an uncertain write on the server before repeating it. **Review report** shows numbered attempts without addresses or private answers. Save Markdown or send it to a note or document. Save the table for all attempts. HTML and JUnit reports are also available.
4. Use **Open as table** to inspect records. For a large list of records or a CSV answer, choose **Send to → Spreadsheet Studio**. Your secret values and fields such as **password** are covered in both. A short value in an everyday column such as **code** or **state** stays readable, unless it is one of your secret values. Check the columns there and save a copy if you want to keep it. Field checks and combined answer tables need small text answers, up to 2 MiB. Large answers open in sections. Downloads can have known secret values masked, which can change binary files. Verify a download before using it.

For a nested answer, choose **List for table** first. **Send to → Spreadsheet Studio** opens small lists for editing. Large tables open for review. Use **Open in JSON Studio** to filter the records before making a spreadsheet. Check the covered copy before sharing. **Copy original** and **Download original** require a separate review.

**File → Export project** saves a copy of the project. In **API guide**, choose Markdown, HTML or PDF and tick the requests to include. OpenAPI, Postman and cURL exports always include every request. Check examples and names before sharing. **History** keeps summaries without addresses. Choose one to see its details, and save any answers you need separately.

Search **History** for `Request 2` to find attempts for the second request at the time of sending. **Send**, **Run** and **Schema** tell you what started it. Numbers can repeat across projects or change when you reorder requests. Earlier entries may have no number.

For **GraphQL**, choose it as the body type and press **Schema → Read fields from the server**. Search the fields and add one to your request. The server is asked only when you press the button. Some servers don’t answer this question.

### Test two linked tables

1. Open **Sample data → Create linked tables**. Choose **Generate rows** to make 50 customers and 80 orders. Check that the orders refer to customer numbers. Reuse the same starting number to repeat a sample. **Use API description** makes linked tables from the schemas of an OpenAPI 3 file.
2. In **Mock server**, choose **Add table routes** for customers. Choose **Start server**. A port of zero lets QuireHut find a free one.
3. In **Requests**, choose **GET → Use server address → Send request**. Check the status, time, size and response headers. For a field check, open **Checks** in the answer and enter `0.id` and the first customer’s number.
4. Choose **Open as table** for an array of records or **Open in JSON Studio** to explore the result. Return to **Mock server** to **Reset scenario** or **Stop server**.

Create mock routes from an OpenAPI import or a response. Add conditions on the path, query, headers or body. Put specific rules first because the first match wins. Other programs on this computer can contact a running mock server. Use made-up data. Changes to records last until you reset or stop it.

The mock server and Email Sandbox REST API require a matching loopback Host and reject browser and forwarding metadata, including same-origin browser requests. Use a local test client, not a website, proxy or Browser project session. These services have no separate client token. Mock routes cannot override the protected browser-policy response headers. SMTP captures local test mail and rejects HTTP traffic; it is not a webhook endpoint.

### Live connections

Choose **Live** in the desktop app to connect to a WebSocket, receive server events or listen to a GraphQL subscription. **Keep conversation** stores the address, the headers, the subscription with its variables, the checks and up to 100 messages in the project. Of a secret header only the name is stored. A sign-in token under an ordinary header name is refused, so mark that header as secret. **Connect and check** repeats it and compares the replies. Filter or save messages. Binary messages show their size.

For an incoming request, choose **Webhook inbox**, choose a response and start the listener. Copy its address, then choose **Copy token**. Set `X-QuireHut-Token` to that token in your local test client's request headers. Do not put it in the address or body. Every start creates a new token, so copy it again and update your client after restarting the listener. Old tokens no longer work.

The inbox accepts local test clients only. It requires a matching loopback Host and the current token, and rejects Origin, Referer and Sec-Fetch headers. It is not a public webhook URL or a browser endpoint. Unlike the mock server and Email Sandbox REST API, it has a per-start token; do not assume those services use this header. The token stays in memory and is masked in message capture and exports. Keep it out of shared examples and clipboard history.

Under **Signature and answers**, choose how deliveries are signed and what each one is answered. Open a delivery and choose **Make signature tests** to check how your own app treats valid, wrong, missing and old signatures. Preparing a replay creates a draft. Review it and supply any credentials before sending. Stop listeners when finished.
