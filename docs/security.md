# Security model

[Report a suspected vulnerability privately](https://github.com/golam-sorwar/QuireHut/security/advisories/new). For storage choices and update preferences, see [Privacy](privacy.md).

These safeguards depend on the platform and cannot guarantee safe handling of every file. Work on a copy and verify sensitive results independently.

## What the application protects against

| Risk | Measure |
| --- | --- |
| Folder mirroring | The preview checks source readability. Copies run before deletions. A file returning on the source side blocks removal of its counterpart. Cleanup on same-plan resume checks a private receipt, file identity and matching bytes before removing a partial copy. |
| Screen captures | New captures use the private working folder when recovery is off. Previously retained captures remain local until discarded. The macOS screenshot picker stages files inside the working folder. A second instance checks the recording owner’s workspace lock before allowing recovery or removal. |
| Sharing a traffic recording | The HAR preview hides sensitive headers, query fields, webhook and reset links, credentials under unexpected names and bodies by default. Copy and Save mask them even after a reveal. Paths, unusual custom fields and ordinary data may still identify someone. |
| Unrelated attachments | A Markdown bundle uses parsed references among permitted files. A plain mention of a filename grants no access. |
| Reusing a saved result | The queue records the file identity at save time. The broker checks that identity before opening the result as an input. An existing file skipped during saving cannot become an input through that result. |
| Replacing a copy | The desktop checks the reviewed destination before it starts a replacement and checks its contents again before committing. Retrying or restarting a transfer does not renew approval. A progress file cannot be a payload name. |
| Interrupted writes | The command line uses private staging receipts for cleanup. A path in the progress list alone cannot authorise deletion. AppImage updates check the signed bytes, executable and filesystem extent, then read back the staged file before renaming it on the same volume. |
| Interrupted Mac terminal upgrade | The installer stages and verifies the bundle on the destination volume. It checks the previous directory identity before swapping the two bundles atomically. First installation refuses an occupied destination. |
| Table recovery | Local recovery can include pasted rows and transform parameters. The page checks for likely credentials in headers, rows, formulas, steps and decision notes. This check is incomplete. Disable recovery before working with sensitive data. The broker rejects missing or password-protected source handles for transform drafts. |
| A modified update | The desktop app accepts versioned packages from the QuireHut GitHub release path. Tauri verifies the signature and signed version against the bundled public key. Update checks and downloads require a user request or opt-in. GitHub receives normal request metadata, including the IP address. Documents and settings stay local. |
| A malicious PDF, image or Office file | Worker processes handle document parsing. Resource and network restrictions vary by platform as described below. |
| Scripts in documents | PDF scripts, launch actions, Office macros, linked files and XML external entities are never run or loaded. |
| A compromised page | The page has a strict content policy and can only send typed commands. It holds random handles, never file paths, and has no file, shell or network permission. |
| Damage to originals | Results are written beside the destination, read back, compared and then moved into place. An input that changed since it was opened stops the save. Signed originals are never replaced. |
| Active content in Markdown | Documents are read in the worker. The preview is built from the tree, element by element; written HTML passes a list of allowed elements twice, in the worker and in the page. Scripts, frames, styles from the document and addresses on the internet are never used. |
| Sharing logs and environment settings | [Logs & .env Compare](developer-tools.md#logs-env-compare) masks recognised secrets by default. Since version 1.0.0, temporary reveal changes only the displayed result. Ordinary copies and saved reports still mask recognised values, including matches from other sections. The reader stops if the file changes between reads. Older builds can include revealed values. Review paths, identifiers and custom fields before sharing. |
| Active content in Developer Tools HTML preview | [HTML Preview](developer-tools.md#design-web-helpers) removes scripts, event handlers, active tags and remote URLs. The sandboxed frame blocks scripts, forms and network requests. |
| Unintended API traffic | The desktop gate starts with remote access off. It checks the destination, warns about unencrypted HTTP, asks before protected changes and reviews run hosts. HTTPS certificate verification stays on. Requests crossing an origin boundary lose credentials, cookies and the body. The command line only contacts loopback. |
| Imported API secrets or scripts | The worker turns recognised credentials into empty slots and converts supported assertions into data. Scripts never run. Check unfamiliar names and ordinary content manually before sharing. |
| Captured test email in Email Sandbox | The SMTP server listens only on loopback, never forwards or delivers messages, and stores raw messages and attachments in a local SQLite file. The local REST API validates one loopback Host, rejects browser origins and fetch metadata and never forwards requests. On Unix the private mailbox directory uses 0700 and the database and journals use 0600. As before, it has no separate token, so local programs that can reach loopback are trusted. Captured HTML is sanitized and shown in a sandboxed frame with scripts and remote images blocked unless embedded images are chosen locally. The frame can run nothing; the page only reads where its links are so they can be copied explicitly. Links never open externally, attachments never open automatically, and no DNS or blacklist lookups leave the computer. Captured passwords and tokens may appear in message content, so ordinary logs omit message contents and users should be careful when sharing captured EML files. |
| Files beside a Markdown document | Pictures and linked documents are read only from files and folders a person allowed. A screenshot is written to `assets` beside the document only after a question, and never over another file. |
| Screen, microphone and computer sound | Used only after a button press; the system asks what to share (on Linux the app lets WebKit pass the request to it). Nothing is sent anywhere. |
| Leaked secrets | Passwords reach workers through a pipe. They are never logged, saved, put in recipes or placed on a command line. |
| Weak redaction | Normally, only marked pages become pictures. QuireHut checks the copy for removed text. Other pages usually keep their text, so check them for private information before sharing. |
| Hidden text in a PDF | Check reports invisible, white, tiny, clipped, covered and transparent text, and marks text-recognition layers apart. A finding calls for review; it is not a guarantee that every covered or malformed word was found. |

## Differences between systems

- **Linux:** workers cannot open network sockets (seccomp), cannot gain privileges, and have an address space limit. Not run on this macOS host.
- **macOS:** workers deny networking themselves under a sandbox profile, and the parent also starts them under a denying profile. A subprocess test on this Apple silicon Mac confirmed IPv4, IPv6 and UDP network access fail while local files still open.
- **Windows:** workers have a memory limit through a job object. **Their network access is not blocked by the system**, only unused by the code. An AppContainer is the planned remedy. This has not yet been verified on Windows.

Because isolation is not verified on every system, importing from a web address is deliberately not offered.

LibreOffice, Tesseract and veraPDF run only from fixed install locations, inside the worker's limits, with a clean environment and a private folder.

## Dependency checks

The Linux desktop uses `zbus` 5.19.2 to handle unknown D-Bus headers safely (RUSTSEC-2026-0724). Check the locked tree with `cargo audit` and the desktop with `pnpm audit` in `apps/desktop`. Regenerate the notices and software bill of materials with `node scripts/notices.mjs` after changing dependencies.

## Accepted risks

- RSA signing uses a pure Rust implementation. Timing attacks on it need precise local measurement, and keys are used only on this computer for a moment. See the [architecture](architecture.md).
- `ttf-parser`, `rustybuzz`, `paste` and the `zbus` family are marked unmaintained in the RustSec database. Review current advisories against the locked versions before each release.

## Browser and writing boundary

The private-service and address rules (A1 and A8 in the repository’s specification notes) apply before any new mode can be enabled. Public content must make no connections to private destinations, including through frames, forms, workers, redirects, sockets or changed DNS answers. Blocking access to a reply is insufficient. Keep the mode off if the engine cannot enforce this. Local requires a separately typed and approved project origin, temporary storage and no access to QuireHut services or Ollama. The trusted writing action is separate.

Check opening independently from retention and transfer. Apply the same address rules to bookmarks, recents, restore records, source links, download metadata and external handoffs. Never log raw addresses or page content. For a sign-in, use only the last ordinary public HTTPS site root in that tab and profile, or refuse. No query values are approved for retention.

Kept profiles hold separate engine stores across sessions: **Personal** and those a person adds. Cookies, cache, site storage and permissions must not cross profiles. Private sessions are temporary. Each profile records history only on request. Saving it to disk requires a separate choice. Browser refuses to replace malformed or externally changed lists.

A blank tab and typing are local. Enter opens a public website at once, and so does a link on a page. Handing an address to the default browser still shows it first and asks.

**Where websites open.** `packaging/browser.json` says `live` for Linux and macOS and `reader` for Windows. A `live` build turns on the `project-preview` feature. Before the first website, Browser checks the system. On Linux it needs the system's WebKitGTK 4.1, both sandbox helpers, and one real start of `bwrap`. On macOS it needs version 14 and every switch that the next paragraphs name. If a check fails, websites stay off, with the reason, and the default browser is offered. Windows code exists but has never run on a real system.

**The guard.** `browser/public_proxy.rs` listens on IPv4 loopback, one listener for each profile. It needs a random password of 32 bytes. The engine may reach the network only through it. The guard refuses names without a dot, local suffixes, addresses made of numbers and every port that is not encrypted. It resolves a name itself, refuses it if any answer is private, loopback, link-local, shared, mapped or otherwise reserved, and connects to one of the checked answers. The engine therefore has no second lookup that could change. The guard never sees what is inside an encrypted connection, and WebKit checks the certificate.

On Linux the engine uses SOCKS 5 to reach the guard. An HTTP proxy is not safe there: libsoup repeated the guard's password to websites and could be made to drop it by an address with a name and a password. Do not go back to it. On macOS the password is set on the proxy configuration before the data store is first used. Answering a challenge in the navigation delegate brings up a window of the system.

**Ways around a proxy.** On macOS, WebRTC, WebTransport and early hints are switched off, and a compiled rule list blocks local names and addresses for pages and workers. If macOS lacks one of these switches, websites stay off. On Linux, WebRTC is off in WebKitGTK, and the sandbox gives the web process no network of its own, unless the screen itself is reached over a network with X11. Without the sandbox, websites stay off there.

**The test.** A public page asks fourteen local hosts and names for everything a page can ask: pictures, frames, forms, sockets, workers, service workers, media lists, redirects and names that change their address. A listener waits on a port that was never used before, and a packet log runs beside it. A release passes only with no connection and no packet to a local address, on a release build of its own commit. With the guard stopped, no website may load.

**Questions.** A page's dialogs, passwords, location, notifications and "leave this page" appear in the toolbar with the name of the site. On Linux, "leave this page" is a window of its own. They are shown as plain text. A page in the background gets No. From the third question on, **Stop asking** answers the rest with No. Camera, microphone, screen capture and script access to the clipboard are refused.

**The address bar.** It names the site whose page is in view. A page that a site made itself, such as `blob:`, has the name of that site. Any other page without an address shows `about:blank`. On Linux that includes an empty pop-up, because every page that knows it can fill it. On a Mac, an empty pop-up shows the address of the page that filled it.

**Windows and links.** A window that follows a click becomes a tab and shares the store of its opener, because many sign-ins need that. Others are blocked. Links for another program, such as mail and telephone links, do not open.

**Downloads.** A file goes to the Downloads folder under an unfinished name and gets its final name without replacing anything. Linux reads the file back and records the origin. macOS adds the quarantine mark. Names with control characters, reserved names and link files are changed. These checks cannot detect malicious content.

**Files for a website.** The system's file window opens after a click on a file control, names the site and closes when the page changes or is no longer in front. On Linux, pages with frames are asked for under the name of the page in the address bar.

A project session accepts one reviewed HTTP origin pinned to IPv4 loopback. The server must opt in on HTML, assets and the WebSocket handshake. The first GET precedes header verification. The content policy blocks other origins, frames and workers. File selection stays off. Use a project you control. Close the tab before reusing its port. The header does not authenticate the server or prevent a project from forwarding requests.

Bookmarks and opt-in history omit queries and fragments. Filtering cannot detect every secret. A page with a refused address is kept as the start page of its site. Review the destination before handing it to the external browser. Handoff opens only the reviewed safe candidate, which may be shortened to a site root. Without a candidate it is unavailable; the original rejected address is never a fallback. Its sign-ins stay separate.

Only the trusted writing popup can request generation. Explicit Local Ollama requests send a reviewed selection, instruction and model settings to the fixed loopback endpoint. They exclude the surrounding draft and site address. A local listener can forward data, so use a service you trust. Field screening cannot identify every sensitive value. Check the selection before generating. No site receives a desktop bridge, the model endpoint or the right to submit text automatically.

With **Keep unfinished work** on, one non-private Browser draft is retained in the private Browser data folder. A separate writer lock, revision checks and read-back before replacement protect the record. Turning recovery off stops new reads and writes but does not erase an earlier Browser draft. A conflicting saved copy pauses recovery until the user chooses replacement. Disabling Browser or resetting feature settings does not erase its profiles, library, saved addresses, preferences or retained draft; a separate explicit discard can remove the verified draft revision. Downloads remain at the chosen destinations.

Sending a draft to Markdown Studio carries a transfer identifier and revision. Browser removes its matching recovery record only after the broker confirms durable receipt for that exact text. Newer edits are not acknowledged by an older receipt. A successful open without recovery is not durable receipt; save the document yourself. Website fields and sign-in state are not included. A page is sent from the text that the engine holds, without a second request.

Native Quit, main-window close, disable and feature reset ask the Browser helper to prepare closing. Keep open, Send to Studio or a failed acknowledgement cancels the action. Send to Studio keeps Browser open and requires another decision after review. Repeated Quit and silence are not consent to discard. Explicitly forcing an unresponsive helper to close cancels the original action. An unapproved shutdown preserves retained broker recovery when enabled, but cannot recover edits that never reached a checkpoint.

Debug trials cannot install updates. The packaged updater requires the helper to exit and takes its lifetime lock before installation. It rechecks unsaved work before replacement. If a helper or new work blocks installation, the download remains ready for this session.

### Maintaining the Browser runtime boundary

QuireHut has one maintainer. Live browsing is therefore called a Preview, and a later version can turn it off for a system by setting `reader` in `packaging/browser.json`. Before enabling a platform, record the evidence for it in the private release record. On weekdays, check the engine vendor’s advisories and the security notices for supported systems. For urgent reports, assess exposure within 24 hours. Record the affected engine versions, platforms, Browser modes, decision and next check privately. A compatibility minimum alone does not show that a runtime has current security fixes.

1. Reproduce the version decision in a disposable trial. Test an unknown version, the last refused version and the first accepted version. Change the native minimum and the matching installer check together. Recheck stored settings, local services, recovery and external handoff. Never fetch a replacement engine automatically.
2. If there is no safe version or no way to verify it, keep the affected platform off in `packaging/browser.json`. Check the extracted executable with `--browser-build-info`, then test a fresh profile and an existing one. Neither should start a helper or open saved Browser data. Verify offline writing separately.
3. For a regression, revert the affected change through a reviewed pull request and repeat the checks on the resulting commit. Preserve saved data, including newer records the older code cannot read. Warn users of affected installations and request approval for a new fixed version. Do not replace a published installer. An offline installation cannot be switched off remotely.

Repeat the platform checks after engine updates. Review privacy and performance quarterly, including startup, idle activity, cleanup after exit and installer growth. Keep a platform restricted if required evidence is missing or out of date.

## Local test endpoints

Email Sandbox REST and API Studio's mock server require a matching loopback Host and reject browser and forwarding metadata, including same-origin browser requests. They have no separate client authentication. Mock routes cannot override protected response-policy headers. SMTP rejects HTTP traffic. These are local test-client services, not Browser project servers or public endpoints.

The webhook inbox separately requires its current `X-QuireHut-Token` header. Start it explicitly, choose **Copy token** and configure a local test client. Every start creates a new token. It rejects Origin, Referer and Sec-Fetch metadata as well as mismatched Host values. The token stays in memory and is masked in captured messages and exports. A local program that obtains the token can use it. None of these services should be exposed through a public proxy; use synthetic data and stop listeners when finished.
