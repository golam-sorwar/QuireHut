---
name: review-change
description: Reviews a finished change by reading it, before anything runs. Use before a commit that touches files people open or save, results of a calculation, PDF editing, recovery, privacy or the network, and before any pull request. Not for text, style or documents.
---

# Review a change

Someone who did not write the change does this: another agent or a new session. Give it the diff and one sentence about the purpose, not the conversation.

Read the diff, then only the callers it affects. Do not run anything yet. Ask of every changed path:

1. **Can a person lose something?** An original changed without Replace, a file overwritten, work gone after a crash, a cancel or a full disk.
2. **Can a result be wrong without a word?** Wrong cells, rows, pages or units, a dropped part without a warning, an old value shown as new.
3. **What does the input do at its edges?** Empty, one item, very large, damaged, hostile, other writing systems.
4. **What happens between two steps?** A second click, a closed tab, two windows, a result that arrives late.
5. **Does it hold on Windows, macOS and Linux?** Paths, locked files, line ends, names that differ only in case.
6. **Does it keep the promises** in `AGENTS.md` and the "Never" list in [specification notes](../../../docs/specification-notes.md)?

For a path that saves or changes a person's file, the program itself should read the result back and refuse a wrong one, as `checked()` in `crates/pdf/src/reflow.rs` does. When that is missing, propose it.

Report at most ten findings, the most harmful first: file and line, what a person does, what goes wrong. Leave out style and guesses. Say "nothing found" when that is so.

Fix the code first. Add a test only where the guide asks for one by its risk. Then use the changed part of the app once by hand, with a made-up file.
