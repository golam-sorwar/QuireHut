import type { NoteFile } from '@/bindings/NoteFile';
import type { MdEdit } from '@/bindings/MdEdit';
import { expression } from '@/lib/markdown/find';
import { parse } from '@/lib/markdown/inline';
import { Lines } from '@/lib/markdown/text';
import { Fence } from '../code';
import { notebook, type NoteList } from '../notebook';
import { front } from '../write/shapes';
import { reference } from './wiki';

export const plain = (s: string) => s.trim().toLowerCase();
const title = (s: string) => plain(s.split(/[|#]/)[0]!);
/** A notebook is flat. Decode once, never resolve a path or choose another file by its title. */
export function relative(to: string) {
  const raw = to.split('#')[0]!.replace(/^\.\//, '');
  try {
    const name = decodeURIComponent(raw);
    if (/^[^/\\:?\x00-\x1f]+\.md$/i.test(name) && !name.startsWith('.')) return { raw, name };
  } catch {
    // An incomplete escape isn't a file name.
  }
}

export function byFile(list: NoteList, name: string) {
  const same = list.notes.filter((n) => list.fileNames?.[n.id]?.toLowerCase() === name.toLowerCase());
  return same.length === 1 && list.fileNames?.[same[0]!.id] === name ? same[0] : undefined;
}

/** Source spans only. Brackets, headings, labels, titles and line endings stay exactly as written. */
export function* references(lines: Lines, mention?: string) {
  const fence = new Fence();
  const words = mention && expression({ find: mention, word: true, matchCase: false, pattern: false });
  for (let i = front(lines) + 1; i < lines.count; i++) {
    const line = lines.text[i]!;
    if (fence.code(line) || line.length > 20_000 || (!words && !line.includes(']'))) continue;
    const leaves = parse(line);
    const base = lines.start(i);
    for (const [k, leaf] of leaves.entries()) {
      const link = leaf.marks.find((m) => m.look === 'link');
      if (link) {
        if (!link.to || leaves[k + 1]?.marks.includes(link)) continue;
        const file = relative(link.to);
        if (!file) continue;
        const after =
          leaf.at + leaf.src.length + leaf.marks.slice(leaf.marks.indexOf(link) + 1).reduce((n, m) => n + m.close.length, 0);
        if (!line.startsWith(link.close, after)) continue;
        const start = base + after + link.close.indexOf(link.to) + (link.to.startsWith('./') ? 2 : 0);
        yield { kind: 'file' as const, name: file.name, range: { start, end: start + file.raw.length } };
      } else if (leaf.kind === 'note' && leaf.to) {
        const name = leaf.to.split('#')[0]!.trim();
        if (!name) continue;
        const start = base + leaf.at + 2 + leaf.to.indexOf(name);
        yield { kind: 'wiki' as const, name, range: { start, end: start + name.length } };
      } else if (words && leaf.kind === 'text' && !leaf.address && !leaf.marks.some((m) => m.look === 'code')) {
        for (const hit of leaf.src.matchAll(words)) {
          const start = base + leaf.at + hit.index;
          yield { kind: 'mention' as const, name: hit[0], range: { start, end: start + hit[0].length } };
        }
      }
    }
  }
}

/** Narrow the read with the notebook index. Never scan every full note on each keystroke. */
export async function sources(query: string, extra: string[] = []) {
  const ids = new Set(extra);
  for (const term of [query, '](']) {
    const found = await notebook<NoteList>({ act: 'search', query: term });
    for (const n of found.notes) ids.add(n.id);
  }
  const notes = ids.size ? await notebook<NoteFile[]>({ act: 'readMany', ids: [...ids].slice(0, 200) }) : [];
  return { notes, partial: notes.length < ids.size };
}

export type Rename = { id: string; from: string; to: string; oldName?: string };
export function repairs(n: NoteFile, list: NoteList, { id, from, to, oldName }: Rename) {
  const lines = new Lines(n.text),
    edits: MdEdit[] = [];
  const file = list.fileNames?.[id];
  const others = list.notes.filter((item) => item.id !== id);
  const files = !!(
    file &&
    oldName &&
    file !== oldName &&
    byFile(list, file)?.id === id &&
    !others.some((item) => list.fileNames?.[item.id]?.toLowerCase() === oldName.toLowerCase())
  );
  const refs = n.links.map(reference);
  const bound = refs.filter((r) => r && title(r.alias) === plain(from));
  const wiki =
    !/[\[\]|#\r\n]/.test(to) &&
    !others.some((item) => plain(item.title) === plain(to)) &&
    (bound.length ? bound.every((r) => r?.note === id) : !others.some((item) => plain(item.title) === plain(from))) &&
    !refs.some((r) => r && title(r.alias) === plain(to) && r.note !== id);
  let skipped = false,
    renamed = false;
  for (const hit of references(lines)) {
    if (hit.kind === 'file' && hit.name === oldName) {
      if (files && file)
        edits.push({ range: hit.range, text: encodeURIComponent(file).replaceAll('(', '%28').replaceAll(')', '%29') });
      else if (oldName !== file) skipped = true;
    } else if (hit.kind === 'wiki' && plain(hit.name) === plain(from)) {
      if (wiki) {
        edits.push({ range: hit.range, text: to });
        renamed = true;
      } else skipped = true;
    }
    if (edits.length > 500) return { edits: [], skipped: true, links: n.links };
  }
  const links = n.links.map((raw, i) => {
    const r = refs[i];
    if (!renamed || !r || r.note !== id || title(r.alias) !== plain(from)) return raw;
    return JSON.stringify({ ...r, alias: to + r.alias.slice(r.alias.split(/[|#]/)[0]!.length) });
  });
  return { edits, links, skipped };
}
