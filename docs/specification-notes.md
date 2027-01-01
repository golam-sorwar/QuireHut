# Specification notes

The owner's implementation brief 1.0 is the master specification. This page keeps the rules that must hold in every change.

## Never

- Accounts, activation, quotas, adverts, telemetry or remote calls except for the Browser exception below and GitHub release checks and downloads the user requests or enables.
- Changing an original, unless the person chose Replace after a clear warning. Signed originals are never replaced. Redacted, protected and repaired results are always new files.
- Silently flattening, dropping pages, lowering resolution, substituting fonts, removing transparency or discarding animation.
- Adding the author's name, the application's name, a logo, a hidden identifier or the system user name to any output, including metadata, sidecars, archives, reports and print titles. The default comment author is "Reviewer".
- Removing matching names that were already in a person's document.
- Passwords or document text in logs, recipes, command lines or the environment.
- Claims of universal compatibility, or performance numbers that were not measured.

## Always

- Work offline. Parse files in restricted worker processes.
- Save through a private file that is read back, then moved into place.
- Keep the source stem in names: `photo-600x600.jpg`, `invoice (2).pdf`. New documents are `Untitled.pdf`.
- Say what a conversion could not keep. Mark partial support as partial.
- Show the personal credit “© Golam Sorwar” linking to https://golamsorwar.com/ only in the sidebar footer. Preserve required legal notices. Never put personal or application branding in user output.

## Needs the owner's approval

Publishing a version, buying or using signing certificates, registering accounts, changing the Apache-2.0 licence, and changing a requirement above.

## Performance targets

Home within 2 s warm and 200 MiB; idle processor use below 1%; first page within 1.5 s; a 12 MP photo to 1920 px within 3 s; normal work below 512 MiB; cancellation acknowledged within 150 ms and finished within 2 s; no growth after 30 openings. Measured values are in [performance.md](performance.md).

## Browser exception approved by the owner on 28 December 2026

Only the separate Browser may contact websites and search engines when the person explicitly navigates or submits a search. Typing, opening a blank window, loading the included examples and closing Browser must not send requests. Keep site content away from desktop commands, private services, file handles and other profiles. Use a restricted mode or the system browser when those boundaries cannot be enforced. Show the destination before handing it off. Never transfer sign-in state.

The owner also requested connected AI for an explicit Rephrase or Regenerate inside Browser. Restrict this to a reviewed selection and an explicitly chosen model on the local Ollama loopback endpoint. Show the destination before generating. Never discover services, send other page content, retry silently or fall back to a hosted provider. Only a user action can replace text.

This exception does not authorise remote writing services, online component installation, telemetry or any new network access in the main window, file broker or workers. The other rules above remain in force.

### Live browsing approved by the owner on 1 January 2027

- Enter opens a public website at once, and so does a link on a page. The review stays for handing an address to another program, for local projects and for words that look like a secret.
- Kept profiles hold sign-ins, cookies and site data after closing. **Personal** is there from the start, and a person can add others. Private keeps nothing.
- A site may ask for location or notifications. The person answers for each site, and No is the default. Camera and microphone stay refused until calls are proven.
- Browser adds `QuireHut/<version>` to the engine’s identity for every public site. It never changes its name for one website.
- History starts off in each profile. Recording for this session does not allow writing to disk. Keeping history on this device requires a separate opt-in.
- Live browsing is a Preview with one maintainer. It is offered only on a system where rule A1 was shown on a release build of the published commit, and a later version can turn it off.

### A1. Isolate private services

Public pages must never connect to this computer or a private network, even through redirects, changes in name resolution, embedded requests or sockets. A public page cannot enter Local mode. Only a person who types and approves a permitted local project address can start a separate temporary session for that one origin. Never let page content reach QuireHut services or Ollama. Protect the services independently of the browser engine. If isolation cannot be enforced, leave the affected mode unavailable.

### A8. Separate opening, keeping and sharing

Permission to open an address does not grant permission to save or transfer it. For every address the app keeps, sends to another tool or hands off, use only reviewed public HTTPS destinations. Remove credentials, risky paths, opaque identifiers, fragments, form data and sign-in return addresses. Keep a query value only for a reviewed site, parameter and value. When uncertain, keep only a safe site root or nothing. Use the site name instead of a sensitive title. No bookmark confirmation can override a recognised secret. Keep raw addresses and page content out of diagnostic logs.

For a sign-in handoff, offer only the last ordinary public site in the same tab and profile. If it is unknown, open nothing. Show the cleaned destination and require confirmation every time.

Only kept profiles may retain engine data such as cookies and site storage between sessions. Isolate each profile's data and permissions. Private and Local sessions are temporary and must not inherit or leave sign-ins, history or saved addresses. Browsing history stays in memory unless the owner separately approves disk history and the person opts in.
