import { computed, ref, watch, type ComputedRef } from 'vue';
import { settings } from '@/lib/store';
import {
  blank,
  insertPiece,
  kindsOf,
  numberFormats,
  numbersIn,
  numberWord,
  owner,
  putEdge,
  removeNumbers,
  closedTo,
  setNumbers,
  unusedEven,
  setWatermark,
  stylePieces,
  watermarkOf,
  withPaper,
  type Field,
  type Numbers,
  type Part,
  type Side,
} from './edges';
import type { WordEditor } from './editor';
import type { Appearance, Picture } from './layout';
import { edgeOf, emptyEdge, emptyLine, papersOf, plainPaper, sectionAt, setPaper, type Scope } from './paper';
import type { Block, Book, Edge, EdgeKind, Edges, Paper } from './review';

interface Open {
  part: Part;
  section: number;
  kind: EdgeKind;
}
/** Everything about the pages of a document: their settings, headers, footers and sections. */
export function pagesOf(editor: WordEditor, name: ComputedRef<string>) {
  const { blocks, loaded, index, message, change, focus } = editor;
  const setup = computed(() => loaded.value?.setup ?? plainPaper());
  const book = computed<Book>(() => blocks.value[0]?.book ?? loaded.value?.book ?? { mirrored: false, evenPages: false });
  const papers = computed(() => papersOf(blocks.value, setup.value));
  /** The section that begins with this block, counted from one. */
  const begins = computed(() => {
    const found = new Map<number, number>();
    blocks.value.forEach((b, i) => b.ends && found.set(i + 1, found.size + 2));
    return found;
  });
  const here = computed(() => sectionAt(blocks.value, index.value));

  // ---- header and footer ----
  const open = ref<Open>();
  const at = ref<{ line: number; side: Side; from: number; to: number }>({ line: 0, side: 'left', from: 0, to: 0 });
  /** The page whose header or footer is open, counted from zero. */
  const place = ref<number>();
  /** What the header or footer of a page shows. */
  function view(part: Part, page: { at: number; section: number; kind: EdgeKind }) {
    const now = isOpen(part, page.at) ? open.value : undefined;
    const section = now?.section ?? page.section,
      kind = now?.kind ?? page.kind;
    const paper = papers.value[section]!;
    const kinds = kindsOf(paper, book.value);
    return {
      edge: edgeOf(papers.value, section, part, kind),
      kinds,
      kind,
      section: section + 1,
      follows: section > 0 && !paper[part][kind],
    };
  }
  const isOpen = (part: Part, page: number) => open.value?.part === part && place.value === page;
  function start(part: Part, section?: number, kind?: EdgeKind, page = place.value) {
    if (!loaded.value || editor.busy.value) return;
    const n = section ?? Math.min(here.value, papers.value.length - 1);
    const kinds = kindsOf(papers.value[n]!, book.value);
    open.value = { part, section: n, kind: kind && kinds.includes(kind) ? kind : part === 'headers' ? kinds[0]! : 'usual' };
    place.value = page;
    at.value = { line: 0, side: 'left', from: 0, to: 0 };
  }
  function done() {
    if (!open.value) return;
    open.value = undefined;
    focus(index.value);
  }
  let last = { time: 0, place: '' };
  function put(edge: Edge | undefined, typed = false) {
    const o = open.value;
    if (!o) return;
    const place = JSON.stringify([o, at.value.line, at.value.side]),
      time = Date.now();
    // Letters typed in one go are taken back in one go.
    const join = typed && place === last.place && time - last.time < 1000;
    last = typed ? { time, place } : { time: 0, place: '' };
    const section = owner(papers.value, o.section, o.part, o.kind);
    const kept = edge && (section || o.kind !== 'usual' || !blank(edge)) ? edge : undefined;
    change(putEdge(blocks.value, setup.value, section, o.part, o.kind, kept), join);
  }
  const edge = computed(() => open.value && edgeOf(papers.value, open.value.section, open.value.part, open.value.kind));
  const zone = computed(() => edge.value?.lines[at.value.line]?.[at.value.side] ?? []);
  function putZone(pieces: typeof zone.value) {
    const now = edge.value ?? emptyEdge(),
      lines = now.lines.length ? now.lines.slice() : [emptyLine()];
    const line = Math.min(at.value.line, lines.length - 1);
    lines[line] = { ...lines[line]!, [at.value.side]: pieces };
    put({ ...now, lines });
  }
  function insert(field: Field) {
    if (!open.value || edge.value?.kept) return;
    const text = field === 'page' || field === 'pages' ? '1' : (sample(field) ?? '');
    // An empty field could not be seen, so it says what it is.
    putZone(insertPiece(zone.value, at.value.to, { text: text || '–', field }));
  }
  function addPicture(picture: Picture) {
    if (!open.value || edge.value?.kept) return;
    // A logo is small. It can get another size with the options.
    const piece = { text: 'Picture', field: 'picture', picture: { ...picture, width: Math.min(picture.width, 128) } };
    putZone(insertPiece(zone.value, at.value.to, piece));
  }
  /** The tools for text work on the header while it is open. */
  const look = computed<(Block & { format: Appearance }) | undefined>(() => {
    if (!open.value) return;
    let pos = 0;
    const piece = zone.value.find((p) => (pos += p.text.length) > at.value.from) ?? zone.value.at(-1);
    return { text: piece?.text ?? '', locked: false, format: { ...piece?.format, align: undefined } };
  });
  function mark(style: Appearance) {
    if (edge.value?.kept || !zone.value.length) return;
    const { align: _, ...rest } = style;
    if (Object.keys(rest).length) putZone(stylePieces(zone.value, at.value.from, at.value.to, rest));
  }
  function choice(what: 'firstPage' | 'evenPages' | 'follows', on: boolean) {
    const o = open.value;
    if (!o) return;
    const all = papers.value;
    if (what === 'follows') {
      const seen = edge.value ?? emptyEdge();
      change(putEdge(blocks.value, setup.value, o.section, o.part, o.kind, on ? undefined : seen));
      return;
    }
    const kind = what === 'firstPage' ? 'first' : 'even';
    // A new kind begins with what these pages have shown until now, so that nothing is gone from them.
    const filled = (p: Paper, i: number): Paper => {
      if (!on || i > 0) return p;
      const own = (part: Part): Edges => ({ ...p[part], [kind]: p[part][kind] ?? edgeOf(all, i, part, 'usual') ?? emptyEdge() });
      return { ...p, headers: own('headers'), footers: own('footers') };
    };
    let next: Block[];
    if (what === 'firstPage') {
      next = withPaper(blocks.value, setup.value, o.section, (p) => {
        const result = { ...p, firstPage: on };
        if (!on) return result;
        const own = (part: Part): Edges => ({
          ...p[part],
          first: p[part].first ?? edgeOf(all, o.section, part, 'usual') ?? emptyEdge(),
        });
        return { ...result, headers: own('headers'), footers: own('footers') };
      });
    } else {
      next = withPaper(blocks.value, setup.value, 0, (p) => filled(p, 0));
      next[0] = { ...next[0]!, book: { ...book.value, evenPages: on } };
    }
    change(next);
    open.value = { ...o, kind: on ? kind : 'usual' };
  }
  function remove() {
    const o = open.value;
    if (!o) return;
    const section = owner(papers.value, o.section, o.part, o.kind);
    const seen = edge.value;
    // The words behind the text live in the header too. They are not what the person removes here.
    const rest = seen?.watermark ? { ...emptyEdge(), watermark: seen.watermark } : undefined;
    change(
      putEdge(
        blocks.value,
        setup.value,
        section,
        o.part,
        o.kind,
        rest ?? (section || o.kind !== 'usual' ? emptyEdge() : undefined),
      ),
    );
    message.value = (o.part === 'headers' ? 'Header' : 'Footer') + ' removed.';
    done();
  }
  /** What a field says, on the page with this number. */
  function sample(field: string, page?: { number: number; section: number; count: number }): string | undefined {
    if (field === 'title' || field === 'file') return name.value.replace(/\.docx$/i, '') + (field === 'file' ? '.docx' : '');
    if (field === 'author') return settings.author || undefined;
    if (field === 'date') return new Date().toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' });
    if (field === 'pages') return page && String(page.count);
    if (field !== 'page') return;
    const section = page?.section ?? open.value?.section ?? here.value,
      format = papers.value[section]?.numberFormat;
    const from = page?.number ?? papers.value[section]?.numberFrom ?? 1;
    return format && !numberFormats.some(([id]) => id === format) ? undefined : numberWord(Math.max(1, from), format);
  }
  watch(papers, (all) => {
    const o = open.value;
    if (!o) return;
    // Undo can take away the section or the kind of page that is open.
    if (o.section >= all.length) open.value = undefined;
    else if (!kindsOf(all[o.section]!, book.value).includes(o.kind)) open.value = { ...o, kind: 'usual' };
  });

  // ---- numbers ----
  const numbers = computed(() => numbersIn(papers.value, book.value));
  function number(to: Numbers) {
    const next = setNumbers(blocks.value, setup.value, to, book.value),
      all = papersOf(next, setup.value),
      made = numbersIn(all, next[0]?.book ?? book.value);
    const place = to.part === 'headers' ? 'header' : 'footer';
    if (made?.part !== to.part) {
      message.value = `No page numbers were added. The ${place} is full or has something that can’t be changed here. Use the other end of the page, or remove the ${place} first.`;
      return;
    }
    const said = ['Page numbers added.'];
    if (closedTo(all, to.part, next[0]?.book ?? book.value))
      said.push(`Pages with a ${place} that can’t be changed here have none.`);
    if (all.some((p) => p.numberFormat !== all[0]!.numberFormat))
      said.push('Sections that count their pages in another way still do.');
    const own = to.side === 'outside' ? unusedEven(blocks.value, setup.value, book.value) : [];
    if (own.length) {
      const names = own.map((part) => (part === 'headers' ? 'header' : 'footer')).join(' and ');
      said.push(`Even pages now show their own ${names}, which the file already had. Check an even page.`);
    }
    change(next);
    message.value = said.join(' ');
  }
  function noNumbers() {
    change(removeNumbers(blocks.value, setup.value));
    message.value = 'Page numbers removed.';
  }

  // ---- settings of the pages ----
  const watermark = computed(() => watermarkOf(papers.value, here.value));
  /** What the file has here is no paragraph, so no section can end in it. */
  const apart = (b: Block) => !!editor.looks.of(b)?.apart;
  const LINE = ' An empty line was added, because a section can only end in a paragraph.';
  /** Whether a new section can start at the cursor. */
  const divides = computed(() => index.value > 0 && !blocks.value[index.value - 1]?.ends);
  function apply(to: Paper, nextBook: Book, mark: string, scope: Scope) {
    const before = blocks.value,
      cut = scope === 'here' && divides.value,
      section = here.value + (cut ? 1 : 0);
    let next = setPaper(before, setup.value, index.value, scope, to, apart);
    if (JSON.stringify(nextBook) !== JSON.stringify(book.value)) next[0] = { ...next[0]!, book: nextBook };
    if (mark !== watermark.value) {
      const meant = (i: number) => scope === 'all' || (scope === 'section' ? i === section : i >= section);
      next = setWatermark(next, setup.value, meant, mark, nextBook);
    }
    change(next);
    const grown = next.length > before.length;
    if (grown) focus(index.value + 1);
    message.value = 'Page setup applied.' + (grown ? LINE : '');
  }
  /** One margin of the section at the cursor. */
  function margin(side: 'left' | 'right', to: number) {
    change(setPaper(blocks.value, setup.value, index.value, 'section', { ...papers.value[here.value]!, [side]: to }));
  }
  /** Begins a new section at the cursor. Its pages look like those before it until someone changes them. */
  function divide() {
    if (!divides.value) {
      message.value = 'Put the cursor in the paragraph where the new section begins.';
      return;
    }
    const before = blocks.value.length;
    change(setPaper(blocks.value, setup.value, index.value, 'here', papers.value[here.value]!, apart));
    const grown = blocks.value.length - before;
    focus(index.value + grown);
    message.value = 'New section. Page setup, header and footer can be its own.' + (grown ? LINE : '');
  }
  /** Takes away the end of the section before this block. Its text then has the pages of the section that follows. */
  function unite(i: number) {
    const next = blocks.value.slice(),
      b = { ...next[i - 1]! };
    delete b.ends;
    next[i - 1] = b;
    change(next);
  }
  return {
    setup,
    book,
    papers,
    begins,
    here,
    open,
    isOpen,
    place,
    at,
    view,
    start,
    done,
    put,
    insert,
    addPicture,
    look,
    mark,
    choice,
    remove,
    sample,
    numbers,
    number,
    noNumbers,
    watermark,
    divides,
    apply,
    margin,
    divide,
    unite,
  };
}
