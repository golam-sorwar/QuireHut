import { shallowRef } from 'vue';
import { asError, call } from '@/lib/bridge';
import { explain } from '@/lib/format';
import { fields, numberFormats, sides } from './edges';
import { directToLook, tableBlock, type Appearance, type Picture } from './layout';
import { exact, stylingOf, toAppearance } from './restyle';
import type { styleLooks } from './looks';
import type { Block, Edge, Edges, Line, Look, Paper, Review } from './review';
import type { Piece } from './runs';

/** A whole document to begin with, or a passage to insert, that a person saved for later. */
export interface Kept {
  id: string;
  name: string;
  kind: 'template' | 'text';
  blocks: Block[];
}
export const shelf = shallowRef<Kept[]>([]);
/** Why the shelf could not be read. It is never shown as empty then. */
export const shelfProblem = shallowRef('');

async function ask(params: Record<string, unknown>) {
  const items = await call('runTool', { kind: 'words.draft', handles: [], params });
  shelf.value = Array.isArray(items) ? (items as Kept[]) : [];
  shelfProblem.value = '';
}
export async function readShelf() {
  try {
    await ask({ act: 'shelf' });
  } catch (e) {
    const problem = explain(asError(e));
    shelfProblem.value = problem.title + ' ' + problem.next;
  }
}
export const keep = (name: string, kind: Kept['kind'], blocks: Block[], replace: boolean) =>
  ask({ act: 'keep', name, kind, blocks, replace });
export const forget = (id: string) => ask({ act: 'forget', id });
/** New blocks each time, so that two documents never share one. */
export const fresh = (item: Kept) => JSON.parse(JSON.stringify(item.blocks)) as Block[];

/** The most new pictures and the largest new table a Word copy can hold. */
const PICTURES = 8,
  COLUMNS = 16,
  ROWS = 100,
  CELLS = 1000;

const some = (n: number, one: string, many: string) => (n === 1 ? 'One ' + one : n + ' ' + many);

/** What is different in `now`. Only that has to be written beside the style. */
function beyond(now: Look | undefined, base: Look | undefined): Appearance {
  const from = toAppearance(base);
  return Object.fromEntries(Object.entries(toAppearance(now)).filter(([key, value]) => from[key as keyof Appearance] !== value));
}

/** The blocks without anything that belongs to the file they come from, and in plain words what could not go along. */
export function portable(
  blocks: readonly Block[],
  kind: Kept['kind'],
  loaded: Review | undefined,
  looks: Pick<ReturnType<typeof styleLooks>, 'of'>,
  fromFile: boolean,
): { blocks: Block[]; left: string[] } {
  const lost = { hidden: 0, parts: 0, words: 0, tables: 0, small: 0, pictures: 0, edges: 0, review: 0 };
  let pictures = 0;
  const plain = new Map<number, Look | undefined>();
  const base = (level: number) => {
    if (!plain.has(level)) plain.set(level, looks.of({ text: 'x', locked: false, heading: level || undefined } as Block)?.para);
    return plain.get(level);
  };
  function picture(p: Picture): Picture | undefined {
    if (++pictures > PICTURES || !p.data) {
      lost.pictures++;
      return;
    }
    if (p.original) lost.small++;
    const { data, description, width, wrap, align, vertical } = p;
    const next: Picture = { data, description, width: Math.min(600, Math.max(48, width)) };
    if (wrap && wrap !== 'kept') next.wrap = wrap;
    if (align && align !== 'kept') next.align = align;
    if (next.wrap && vertical && vertical !== 'kept') next.vertical = vertical;
    return next;
  }
  function edge(e: Edge): Edge | undefined {
    if (e.kept) {
      lost.edges++;
      return;
    }
    const zone = (pieces: Piece[]) =>
      pieces.flatMap((p): Piece[] => {
        const next: Piece = { text: p.text, ...(p.format ? { format: p.format } : {}) };
        if (!p.field) return [next];
        if (p.field in fields) return [{ ...next, field: p.field }];
        const own = p.field === 'picture' && p.origin === undefined && p.picture;
        const copy = own && picture(own);
        if (copy) return [{ ...next, field: p.field, picture: copy }];
        if (!own) lost.edges++;
        return [];
      });
    const lines = e.lines.map((l) => Object.fromEntries(sides.map((s) => [s, zone(l[s])])) as unknown as Line);
    return { lines, rule: e.rule, kept: false, ...(e.watermark ? { watermark: e.watermark } : {}) };
  }
  const edges = (all: Edges): Edges =>
    Object.fromEntries(
      Object.entries(all)
        .flatMap(([k, e]) => (e ? [[k, edge(e)]] : []))
        .filter(([, e]) => e),
    );
  function paper(p: Paper): Paper {
    const { origin: _, border, vertical, numberFormat, start, ...rest } = p;
    const next: Paper = { ...rest, headers: edges(p.headers), footers: edges(p.footers) };
    if (border && ['single', 'double', 'dotted', 'dashed'].includes(border.style)) next.border = border;
    if (vertical && ['center', 'bottom', 'both'].includes(vertical)) next.vertical = vertical;
    if (numberFormats.some(([id]) => id === numberFormat)) next.numberFormat = numberFormat;
    if (start && ['continuous', 'evenPage', 'oddPage', 'nextColumn'].includes(start)) next.start = start;
    return next;
  }
  function body(b: Block): Block | undefined {
    if (b.hidden) {
      lost.hidden++;
      return;
    }
    if (b.before !== undefined || b.comment) lost.review++;
    if (b.contents) return { text: '', locked: false, contents: { ...b.contents } };
    if (b.picture) {
      const copy = picture(b.picture);
      return copy && { text: '', locked: false, picture: copy };
    }
    if (b.table) {
      const { rows, header, spans, widths, design, original } = b.table,
        columns = rows[0]?.length ?? 0;
      if (!columns || columns > COLUMNS || rows.length > ROWS || columns * rows.length > CELLS) {
        lost.parts++;
        return;
      }
      if (original || b.locked) lost.tables++;
      return tableBlock({
        rows: rows.map((r) => [...r]),
        header,
        ...(spans?.length ? { spans: spans.map((r) => [...r]) } : {}),
        ...(widths?.length ? { widths: [...widths] } : {}),
        ...(design && !original ? { design } : {}),
      });
    }
    if (b.locked && !b.text) {
      lost.parts++;
      return;
    }
    if (b.locked) lost.words++;
    const next: Block = { text: b.text, locked: false },
      level = b.heading ?? 0,
      look = looks.of(b);
    if (level) next.heading = level;
    if (b.list) next.list = { kind: b.list.kind, level: b.list.level };
    const format: Appearance = { ...beyond(look?.para, base(level)), ...given(b.format) };
    // A list has the indents of its level.
    if (b.list) for (const key of ['indent', 'first'] as const) delete format[key];
    if (!b.runs?.length) {
      const own = b.origin === undefined ? undefined : look?.runs?.[b.origin];
      next.format = own
        ? { ...format, ...beyond(own, { ...base(level), ...directToLook(format) }), ...given(exact(b.format, own)) }
        : format;
      return next;
    }
    next.format = format;
    next.runs = b.runs.map((r) => {
      const own = r.origin === undefined ? undefined : look?.runs?.[r.origin];
      const words = { ...(own ? beyond(own, { ...base(level), ...look?.para }) : {}), ...given(exact(r.format, own)) };
      return {
        text: r.text,
        format: words,
        ...(r.link ? { link: r.link } : {}),
        ...(r.footnote ? { footnote: r.footnote } : {}),
        ...(r.endnote ? { endnote: r.endnote } : {}),
      };
    });
    return next;
  }
  const whole = kind === 'template',
    result: Block[] = [];
  for (const b of blocks) {
    const next = body(b),
      ends = whole ? b.ends : undefined;
    // The end of a section stays, also when what stood there does not.
    if (next || ends) result.push({ ...(next ?? { text: '', locked: false }), ...(ends ? { ends: paper(ends) } : {}) });
  }
  if (whole && result.length) {
    const first = blocks[0]!,
      setup = first.paper ?? loaded?.setup,
      book = first.book ?? loaded?.book;
    result[0] = { ...result[0]!, ...(setup ? { paper: paper(setup) } : {}), ...(book ? { book } : {}) };
    const styling = { ...(fromFile ? stylingOf(loaded?.styles) : {}) };
    for (const [level, look] of Object.entries(first.styling ?? {})) styling[+level] = { ...styling[+level], ...look };
    if (Object.keys(styling).length) result[0].styling = styling;
  }
  const left = [
    lost.hidden && some(lost.hidden, 'hidden paragraph is left out.', 'hidden paragraphs are left out.'),
    lost.parts && some(lost.parts, 'protected part is left out.', 'protected parts are left out.'),
    lost.words && some(lost.words, 'protected paragraph keeps only its words.', 'protected paragraphs keep only their words.'),
    lost.tables && some(lost.tables, 'table of the file loses its own design.', 'tables of the file lose their own design.'),
    lost.small && some(lost.small, 'picture of the file is a smaller copy.', 'pictures of the file are smaller copies.'),
    lost.pictures && some(lost.pictures, 'picture is left out.', 'pictures are left out.') + ` ${PICTURES} is the most.`,
    lost.edges && some(lost.edges, 'part of a header or footer is left out.', 'parts of headers and footers are left out.'),
    lost.review && 'Comments are left out. Suggestions are taken as accepted.',
  ].filter((s): s is string => !!s);
  return { blocks: result, left };
}
/** Only what is said. The reader sends null for the rest. */
function given(format: Appearance = {}): Appearance {
  return Object.fromEntries(Object.entries(format).filter(([, v]) => v != null));
}
