import type { NoteFile } from '@/bindings/NoteFile';
import { nameOf } from '../notebook';
import { plain } from './references';
import { reference } from './wiki';
/**
 * The note a link means. Its header says which one as soon as it was found once, so it stays the same one after
 * another note takes the old title. Otherwise the title decides, when only one note has it.
 */
export function linkedNote(name: string, from: NoteFile, notes: readonly NoteFile[]): NoteFile | undefined {
  const want = plain(name.split('#')[0]!);
  const ids = new Set<string>();
  for (const raw of from.links) {
    const r = reference(raw);
    if (r && plain(r.alias.split(/[|#]/)[0]!) === want) ids.add(r.note);
  }
  if (ids.size) return ids.size === 1 ? notes.find((n) => ids.has(n.id)) : undefined;
  const same = notes.filter((n) => plain(nameOf(n)) === want);
  return same.length === 1 ? same[0] : undefined;
}
