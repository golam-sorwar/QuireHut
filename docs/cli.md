# Command line

Use sample files for the first run. Choose an output folder you can inspect. Run `quirehut-cli help` to see the commands in your installed version.

```sh
quirehut-cli compress --max 200KB scan.pdf -o out
quirehut-cli resize --width 600 --height 600 --mode cover photo.jpg -o out
quirehut-cli markdown README.md --contents -o out
quirehut-cli recognise scan.pdf -o out
quirehut-cli run --recipe recipe.json *.jpg -o out --dry-run
quirehut-cli help
```

## Compare and inspect files

Use synthetic files when testing. Review reports before sharing. Masking can leave identifying details, including IP addresses in some headers.

```sh
quirehut-cli compare old.docx new.docx
quirehut-cli har session.har         # print a masked local traffic report
quirehut-cli data --help            # compare two spreadsheets
quirehut-cli folders --help         # compare two folders
quirehut-cli rename --help          # rename many files, with a preview
```

For a visual review of the recording, use [HAR Inspector](developer-tools.md#har-jwt-inspector). The desktop preview lets you page through the requests before exporting the masked report.

## Export Markdown

```sh
quirehut-cli markdown README.md --with picture.png --contents -o out
quirehut-cli markdown README.md --to docx --template report -o out
```

## Copy, resume and synchronise

```sh
quirehut-cli copy /media/card --to ~/Pictures --report copied.csv
```

For a long batch, choose a new file for `--state`. After interruption, use `--retry-failed` with that file and the same inputs, settings and destination. Keep the progress file beside the state file until recovery finishes.

With `--retry-failed`, `--conflict replace` saves a numbered copy when the name is taken. This keeps earlier inputs and results intact.

For a list of files to transfer, choose a new output name. Choose a progress file separate from the list and the transferred files. Names differing only in letter case are reserved too.

Before a folder sync that deletes files, review the preview. Then supply `--max-deletes N` alongside both deletion confirmations.

When comparing spreadsheets with `--date`, use `--left-dates` and `--right-dates` to specify `dmy`, `mdy` or `ymd`.

## Run a local API project

```sh
quirehut-cli api project.json --environment Local
quirehut-cli api project.json --environment Local --data cases.csv --junit results.xml
quirehut-cli api project.json --environment Local --request 2,4
quirehut-cli api project.json --environment Local --request 2 --check 3
```

Request and check numbers start at one. Selected requests run once per data row in project order. Include any earlier request that supplies a needed value. Select a single request to run one of its checks.

Start the local server first. Set secret values through the environment of the process. A slot called `access-token` uses `QUIREHUT_SECRET_ACCESS_TOKEN`. Use a local API key, Basic or Bearer. Review protected writes before adding `--allow-writes`. A failed request or check returns a nonzero exit status. OAuth, desktop file selections and other servers are outside this command.

Use a CSV, TSV or XLSX file with unique column names in the first row. The names supply request variables. A saved variable or a secret can use other variables. Values from a table row or an answer are used as they are. Each row runs the project with fresh values. For a workbook, use `--sheet` to name the worksheet. Choose a new report name. The JUnit report identifies rows and requests by number and omits the request and response contents.

## Inspect local test email

[Start Email Sandbox](developer-tools.md#test-emails-locally) in QuireHut and keep it open, or run it in the foreground without the desktop window:

```sh
quirehut-cli mail serve --temp --smtp-port 0 --api-port 0 --json
```

Use `--temp` for an isolated mailbox that is removed when the process stops. For a persistent mailbox, QuireHut holds a lock so the desktop app and terminal never write to the same database at once. Capture stops when the server exits. Pass `--auth-password-env VAR` instead of putting passwords on the command line. Pass `--startup-timeout-ms <1-300000>` (default `10000`) to bound initialization and binding; on timeout it exits with code `1` (and prints `{"ready":false,"timeout":true,"error":"..."}` with `--json`).

Port `0` asks the system for an available port. Wait for `"ready": true` and point your test app at the reported `smtpAddress`. In a second terminal, set `MAIL_API` to the reported `apiAddress`. The example below uses the desktop default.

Take a checkpoint before triggering your app. Have your app send a test message with the same recipient and header as the wait command. Give each concurrent test its own header value.

```sh
MAIL_API=http://127.0.0.1:8025
AFTER_ID=$(quirehut-cli mail --api "$MAIL_API" checkpoint)
# Trigger your app's test email here.
quirehut-cli mail --api "$MAIL_API" wait --after-id "$AFTER_ID" --envelope-to user@example.test --header "X-Test-Run:run-1" --timeout-ms 10000 --json
quirehut-cli mail --api "$MAIL_API" list
quirehut-cli mail --help
```

Other subcommands include `show`, `raw`, `attachments`, `attachment` (pass `--replace` to overwrite an existing file; otherwise it refuses without changing it), `codes`, `delete`, `clear --yes`, `clear-attempts --yes`, `attempts`, `stats`, `simulations` and `disable-simulations`. When `wait` times out, it exits with code `1` (and prints `{"matched":false,"timeout":true,"error":"..."}` when `--json` is set). Use bracketed IPv6 URLs such as `http://[::1]:8025`. The mailbox can contain private text. Use made-up data.

[Troubleshoot missing messages](developer-tools.md#mail-troubleshooting) · [Test an app's retry behaviour](developer-tools.md#test-retries)

## Find the command

After installing the `.deb`, the command is ready to use. The AppImage and the setup archive for Linux do not add the command to your system. On Windows and macOS it stands beside the application:

| System | Path |
| --- | --- |
| Windows | `%LOCALAPPDATA%\QuireHut\quirehut-cli.exe` |
| Mac | `/Applications/QuireHut.app/Contents/MacOS/quirehut-cli` |

Results can be printed as JSON. Passwords are asked for, never taken as arguments.
