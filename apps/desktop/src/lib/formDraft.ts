/** The fields laid out for a form as text that can be kept, and back. */
import type { Area } from '@/bindings/Area';
import type { FieldKind } from '@/bindings/FieldKind';
import type { FieldRule } from '@/bindings/FieldRule';
import type { FormField } from '@/bindings/FormField';
import type { NewField } from '@/bindings/NewField';
import { flag, list, maybe, number, one, record, shape, some, text, whole } from './recovery';

export interface Item extends Required<Omit<NewField, 'rule'>> {
  key: number;
  /** The field of the document this stands for. */
  was: FormField | null;
  rule: FieldRule;
  /** Every place an existing radio button stands. */
  spots: Area[];
  /** New choices added to an existing radio group, leaving its export values alone. */
  extra: string[];
  /** The answer a new field starts with. */
  initial: string;
}
export interface Layout {
  items: Item[];
  gone: string[];
}
/** A field of the document is only named, because the document still holds the rest of it. */
interface Changed {
  was: string;
  name: string;
  required: boolean;
  tooltip: string;
  rule: FieldRule;
  extra: string[];
}
type Added = Required<Omit<NewField, 'rule'>> & { rule: FieldRule; initial: string };

const MOST = 20_000,
  rule = some({
    reckon: maybe(one('sum', 'product', 'average', 'least', 'greatest')),
    from: maybe(list(text(), MOST)),
    decimals: maybe(whole(0, 1000)),
    least: maybe(number(-Number.MAX_VALUE, Number.MAX_VALUE)),
    most: maybe(number(-Number.MAX_VALUE, Number.MAX_VALUE)),
    date: maybe(text()),
    longest: maybe(whole(0, Number.MAX_SAFE_INTEGER)),
  }),
  changed = shape({ was: text(), name: text(), required: flag, tooltip: text(), rule, extra: list(text(), MOST) }),
  added = shape({
    page: whole(0, 1_000_000),
    area: shape({ x: number(-1e5, 1e5), y: number(-1e5, 1e5), w: number(0, 1e5), h: number(0, 1e5) }),
    kind: one('text', 'multiline', 'checkbox', 'dropdown', 'radio', 'list', 'date', 'signature'),
    name: text(),
    options: list(text(), MOST),
    required: flag,
    tooltip: text(),
    rule,
    initial: text(),
  }),
  valid = shape({ fields: list((v) => changed(v) || added(v), MOST), gone: list(text(), MOST) });

/** Nothing when the layout could not be read back. */
export function packForm({ items, gone }: Layout): string | null {
  const fields = items.map((i): Changed | Added =>
    i.was
      ? { was: i.was.name, name: i.name, required: i.required, tooltip: i.tooltip, rule: i.rule, extra: i.extra }
      : {
          page: i.page,
          area: i.area,
          kind: i.kind,
          name: i.name,
          options: i.options,
          required: i.required,
          tooltip: i.tooltip,
          rule: i.rule,
          initial: i.initial,
        },
  );
  const data = JSON.stringify({ fields, gone });
  return valid(JSON.parse(data)) ? data : null;
}
/**
 * The layout again, over the fields just `read` from the document. Nothing when any part is not what this version
 * writes, or when a field of the document is missing, named twice or on no page.
 */
export function unpackForm(data: string, read: Item[], pages: number): Layout | null {
  let raw: unknown;
  try {
    raw = JSON.parse(data);
  } catch {
    return null;
  }
  if (!record(raw) || !valid(raw)) return null;
  const { fields, gone } = raw as unknown as { fields: (Changed | Added)[]; gone: string[] };
  const left = new Map(read.map((i) => [i.was?.name ?? '', i]));
  let key = Math.max(-1, ...read.map((i) => i.key));
  const items: Item[] = [];
  for (const f of fields) {
    if ('was' in f) {
      const { was, ...now } = f,
        i = left.get(was);
      if (!i || (f.extra.length && i.kind !== 'radio')) return null;
      left.delete(was);
      items.push({ ...i, ...now });
      continue;
    }
    if (f.page >= pages) return null;
    items.push({ ...f, kind: f.kind as FieldKind, key: ++key, was: null, spots: [], extra: [] });
  }
  for (const name of gone) if (!left.delete(name)) return null;
  return left.size ? null : { items, gone };
}
