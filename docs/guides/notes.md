# Notes & Reminders

[Features](../tools.md) / **Notes & Reminders** · Windows, macOS & Linux · 100% offline

Keep private Markdown notes in a folder you choose, manage checklists and repeating reminders across Today, Board and Calendar views, link notes directly to PDF pages or spreadsheet cells and import existing notes offline.

![A garden plan with ticked tasks and a table beside the list of notes](../screenshots/notes.webp)

## Keep local Markdown notes {#local-notes}

- **Tool:** **All tools → Notes & Reminders** (or press **Ctrl+K** / **⌘K** and type **New note**)
- **Storage & formats:** Ordinary Markdown files + local pictures in your chosen notebook folder. Exports to PDF, Word (`.docx`), HTML or Markdown.

1. Choose a notebook folder on your computer the first time you open **Notes & Reminders**.
2. Start typing in the finished view; type `/` at the start of a line to insert headings, tables, checklists or files, and `[[` to link another note.
3. Drop pictures or documents onto a note to embed or link them; click a picture and choose **Read the text in this picture** for offline text recognition.
4. For a reminder, choose **Remind me**, then **Pick a date** and **Save reminder**. The reminder opens your note.
5. Deleted notes stay recoverable under **Deleted**, and earlier edits remain accessible from version history.

Look in **To sort** for unfiled notes. Selecting a parent tag includes notes under its child tags. Save a search to use it again. Inside a note, use the heading outline to jump between sections. Review replacements before applying them. In version history, restore one paragraph or make a new note from an earlier version to keep both.

Backlinks show where other notes refer to this one. Mentions are suggestions, not links. When renaming a note, review the proposed link changes. A changed note or an ambiguous match needs your attention. In a template, use <code v-pre>{{date}}</code>, <code v-pre>{{time}}</code> or <code v-pre>{{title}}</code> to fill in details when making a new note.

Use **F6** to move from a picture to its tools. If the pictures touch, check which one is selected before editing. With **Keep unfinished work** on, reopen **Quick note** after an interruption to review the last saved draft. The most recent keystrokes may be missing.

**A letter with a date to remember:** open it in [Document Studio](documents.md), look for the date, then choose **New note** on **Home** and write the date down. Then set the reminder as above.

## Tasks, reminders & importing notes {#tasks-and-imports}

Keep the `@id:` on a task when moving it. Leave that part out when copying a task. If two lines have the same marker, check them before completing the reminder. **End reminder only** leaves the checklist alone. Review upcoming dates and the time zone when setting a repeat.

- **Checklists & reminders:** Tick tasks with **Ctrl+Enter** (**⌘Enter** on Mac) and set one-off or repeating reminders with **Remind me**. Reminders alert while QuireHut is running, and **Open when due** jumps straight back to a linked PDF page or spreadsheet cell.
- **Import existing notebooks:** Import Word, Excel, PowerPoint, PDF, HTML, plain text, Markdown, Evernote (`.enex`), Google Keep JSON and Notion Markdown ZIP exports, plus `.ics` calendar tasks.

[Complete Notes & Reminders manual](../help.md#notes-and-reminders)

---

**Related guides:** [Markdown Studio](markdown.md) · [Document Studio](documents.md) · [Spreadsheet Studio](spreadsheets.md) · [Privacy & storage](../privacy.md)
