import { computed, ref, watch } from 'vue';
import type { NoteFile } from '@/bindings/NoteFile';
import type { Desk } from '@/lib/markdown/desk';
import { put } from '@/lib/markdown/text';
import { nameOf } from '../notebook';
import { links as wikiLinks } from '../code';
import { front } from '../write/shapes';

export interface LinkedNote {
  note: NoteFile;
  notes?: NoteFile[];
  desk?: Desk;
  save: () => Promise<boolean>;
}
interface Reference {
  version: 1;
  note: string;
  alias: string;
}
export function reference(raw: string): Reference | undefined {
  if (typeof raw !== 'string' || raw.length > 2048) return;
  try {
    const r = JSON.parse(raw);
    if (
      r?.version === 1 &&
      typeof r.note === 'string' &&
      /^[a-f0-9]{32}$/i.test(r.note) &&
      typeof r.alias === 'string' &&
      r.alias.length <= 240 &&
      r.alias.trim()
    )
      return r;
  } catch {
    /* Unrecognised links belong to the author. Leave them in the header. */
  }
}
const normalize = (s: string) => s.trim().toLowerCase();
/** The title in a link, without the heading or the other words it can have. */
const titleIn = (link: string) => link.split(/[|#]/)[0]!.trim();
function complete(desk?: Desk) {
  if (!desk || desk.extras.value.length) return;
  const { start, end } = desk.selection.value;
  if (start !== end) return;
  // Limit completion to the current title, even when the note itself is large.
  const text = desk.lines.slice(Math.max(0, start - 242), start);
  const open = /\[\[([^\[\]\r\n]{0,240})$/u.exec(text);
  if (!open) return;
  const suffix = desk.lines.slice(end, Math.min(end + 2, desk.lines.length));
  return {
    start: start - open[0].length,
    end: end + (suffix.startsWith(']]') ? 2 : suffix.startsWith(']') ? 1 : 0),
    query: normalize(open[1]!),
  };
}

export function useWiki(props: LinkedNote, update: (links: string[]) => void, focus: () => void) {
  const selected = ref(0),
    dismissed = ref(false);
  const notes = computed(() => props.notes ?? []);
  const byId = computed(() => new Map(notes.value.map((n) => [n.id, n])));
  const references = computed(() => props.note.links.map(reference).filter((r) => !!r));
  const targets = computed(() =>
    [...new Set(references.value.map((r) => r.note))].map((id) => byId.value.get(id)).filter((n) => !!n),
  );
  const sources = computed(() =>
    props.note.id ? notes.value.filter((n) => n.links.some((raw) => reference(raw)?.note === props.note.id)) : [],
  );
  const prompt = computed(() => {
    const desk = props.desk;
    if (!desk) return;
    void desk.version.value;
    return complete(desk);
  });
  watch(prompt, () => {
    selected.value = 0;
    dismissed.value = false;
  });
  const matches = computed(() => {
    const p = prompt.value;
    if (!p || dismissed.value) return [];
    const found: NoteFile[] = [];
    for (const item of notes.value) {
      if (item.id === props.note.id || /[\[\]\r\n]/.test(nameOf(item))) continue;
      if (normalize(nameOf(item)).includes(p.query)) found.push(item);
      if (found.length === 6) break;
    }
    return found;
  });
  let picked: NoteFile | undefined;
  // A typed alias is resolved once. The ID survives a rename, including when a different note takes the old title.
  function sync(desk: Desk) {
    const aliases = new Map<string, string>();
    const header = front(desk.lines);
    for (const hit of wikiLinks(desk.lines.text)) {
      if (hit.line <= header) continue;
      const name = titleIn(hit.words);
      if (name) aliases.set(normalize(name), name);
      if (aliases.size === 100) break;
    }
    const links = props.note.links.filter((raw) => {
      const r = reference(raw);
      if (!r) return true;
      return aliases.delete(normalize(titleIn(r.alias)));
    });
    if (aliases.size) {
      const named = new Map<string, NoteFile | null>();
      for (const item of notes.value) {
        const name = normalize(nameOf(item));
        if (aliases.has(name)) named.set(name, named.has(name) || item.id === props.note.id ? null : item);
      }
      if (picked) named.set(normalize(nameOf(picked)), picked);
      for (const [name, alias] of aliases) {
        const item = named.get(name);
        if (item && links.length < 100) links.push(JSON.stringify({ version: 1, note: item.id, alias }));
      }
    }
    picked = undefined;
    if (links.length !== props.note.links.length || links.some((v, i) => v !== props.note.links[i])) update(links);
  }
  watch(
    [() => props.desk, () => props.desk?.version.value, () => !!prompt.value],
    ([desk, version, typing], [old, last, wasTyping]) => {
      if (!desk || desk !== old || typing || (version === last && !wasTyping)) return;
      if (!references.value.length && !desk.lines.text.some((line) => line.includes(']]'))) return;
      sync(desk);
    },
  );
  function select(item: NoteFile) {
    const p = prompt.value;
    if (!p || !props.desk) return;
    if (props.desk.edit(put(p.start, p.end, '[[' + nameOf(item) + ']]'))) {
      picked = item;
      focus();
    }
  }
  function key(e: KeyboardEvent) {
    const count = matches.value.length;
    if (!count || e.defaultPrevented || e.isComposing || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    if (e.key === 'Escape') dismissed.value = true;
    else if (e.key === 'Enter') select(matches.value[selected.value] ?? matches.value[0]!);
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp')
      selected.value = (selected.value + (e.key === 'ArrowDown' ? 1 : -1) + count) % count;
    else return;
    e.preventDefault();
  }
  return { targets, sources, matches, selected, select, key, pick: (item: NoteFile) => (picked = item) };
}
