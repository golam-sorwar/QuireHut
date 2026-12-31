import type { NoteFile } from '@/bindings/NoteFile';
import { decodeLink } from '@/notes/links/place';
import { ready } from '@/notes/links/target';
import { idNow, notebook, saveNote, touched } from '@/notes/notebook';
import { alerts, end } from '@/notes/reminders/schedule';

/** Takes back what was added to a note, and only that. Words that were written there since stay as they are. */
export async function takeFromNote(
  saved: NoteFile,
  key: string | undefined,
  created: boolean,
  added: string,
  /** The links of the notes before, when they are known. A link that was there already is not taken away. */
  before: readonly string[] | undefined,
) {
  if (!created) {
    if (!before || (key && before.some((raw) => decodeLink(raw)?.key === key)))
      return 'The note had this link before. Remove what you no longer need there.';
    // Tasks can stand in place of the words, and they carry the key of the link.
    if ((added && !saved.text.endsWith(added)) || (key && saved.text.includes(key.toLowerCase())))
      return 'Tasks were added to the note. Remove them there.';
  }
  if (!(await ready())) return 'Save the changes in Notes first.';
  const note = await notebook<NoteFile>({ act: 'read', id: idNow(saved.id) });
  const mine = alerts.value.filter((r) => r.state !== 'done' && !!key && r.place === key);
  if (created) {
    if (note.title !== saved.title || note.text !== saved.text || note.links.join('\n') !== saved.links.join('\n'))
      return 'This note was changed since. Delete it in Notes when you no longer need it.';
    mine.push(...alerts.value.filter((r) => r.state !== 'done' && r.note === note.id && !mine.includes(r)));
    await notebook({ act: 'delete', id: note.id, revision: note.revision });
  } else {
    const links = key ? note.links.filter((raw) => decodeLink(raw)?.key !== key) : note.links;
    let text = note.text;
    if (added) {
      if (text === added) text = '';
      else if (text.endsWith('\n\n' + added)) text = text.slice(0, -added.length - 2);
      else return 'The note was changed since. Remove the added words there.';
    }
    await saveNote({ ...note, text, links });
  }
  for (const reminder of mine) await end(reminder);
  touched.value++;
  return undefined;
}
