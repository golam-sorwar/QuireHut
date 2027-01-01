# Open checks

Every unfinished card of the working implementation plan, and what a release
still has to show on a real computer, with what already works, the one check
each still needs, and the system that check needs.

“Automatic” means a throw-away machine. It is not a computer that a person uses.

| Card | State | What works | Still to check | Needs |
| --- | --- | --- | --- | --- |
| REL-3 | blocked | The installers of 1.4.0 to 1.6.0 passed their automatic tests. | The changes and limits of 1.7.0 against its own installers | A private draft of 1.7.0 |
| REL-4 | partial | Automatic updates through 0.4.0 and 1.0.0 to 1.4.0 passed on Windows, Mac and Linux. On Linux, 1.3.2 and 1.4.0 open a copy of newer data. | Going back to an earlier version on Windows and Mac | A Windows computer and a Mac |
| TEST-5 | partial | On Linux, the installed 1.4.0 passed a damaged file, a locked folder, a stopped worker and a stopped app. | The damaged file and its retry with the 1.7.0 installers | A private draft of 1.7.0 |
| NAT-21 | partial | A missed reminder appears once after a pause, in tests with a moved clock. | A real computer that sleeps and wakes | A person at a computer |
| NAT-25 | partial | Quiet start is offered once, stays off until chosen and can be turned off. | A real sign-in with only the tray icon showing | A person at a computer |
| Browser | partial | Websites open on Linux and on throw-away Macs with Apple silicon. Tabs, profiles, private tabs, sign-in on a test site, upload, download and a restart were used there by hand. | Websites on Windows, an Intel Mac and macOS 14, signing in to everyday accounts, a screen reader, Ubuntu 24.04, and two weeks of daily use | A Windows computer, a Mac with Intel and several people |
| Computer Care | partial | On Linux, a check, one confirmation, a move, Undo, Trash, permanent deletion and Stop passed with made-up files. Automatic tests cover parts of it on Windows and Mac, but not finding a closed browser. | The same steps on real Windows and Mac computers, browsers from Snap and Flatpak, a full disk in the middle of a move or Undo, people who use it for the first time, and two weeks of daily use | A Windows computer, a Mac and several people |
| NET-25 | unscheduled | — | Needs a permission that only the owner can give | The owner |
| NET-26 | unscheduled | — | Needs a permission that only the owner can give | The owner |
| NET-27 | unscheduled | — | Needs a permission that only the owner can give | The owner |
| DOC-37 | unscheduled | — | Needs a permission that only the owner can give | The owner |
