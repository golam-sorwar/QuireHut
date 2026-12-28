import type { NoteFile } from '@/bindings/NoteFile';
import { nameOf } from '../notebook';

const plain = (s: string) => s.trim().toLowerCase();
/**
 * The note a link means. Its header says which one as soon as it was found once, so it stays the same one after
 * another note takes the old title. Otherwise the title decides, when only one note has it.
 */
export function linkedNote(name: string, from: NoteFile, notes: readonly NoteFile[]): NoteFile | undefined {
  const want = plain(name.split('#')[0]!);
  for (const raw of from.links) {
    try {
      const r = JSON.parse(raw);
      if (r?.version !== 1 || typeof r.alias !== 'string' || typeof r.note !== 'string') continue;
      if (plain(r.alias.split('|')[0].split('#')[0]) !== want) continue;
      const own = notes.find((n) => n.id === r.note);
      if (own) return own;
    } catch {
      // Some other kind of link.
    }
  }
  const same = notes.filter((n) => n.id !== from.id && plain(nameOf(n)) === want);
  return same.length === 1 ? same[0] : undefined;
}
