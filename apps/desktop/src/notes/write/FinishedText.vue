<script setup lang="ts">
/**
 * The note as it is read, to write in.
 *
 * The source stays the truth: every key becomes one change of it, and the page is drawn from what it says then. The
 * browser itself never changes the page, apart from words an input method is still putting together. Of a long note only
 * the lines around the visible ones are there.
 */
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, useTemplateRef, watch } from 'vue';
import type { MdChange } from '@/bindings/MdChange';
import type { Desk } from '@/lib/markdown/desk';
import type { Leaf, Look } from '@/lib/markdown/inline';
import type { Span, Touched } from '@/lib/markdown/text';
import { combo, mac, pressed } from '@/lib/shortcuts';
import { isGap, nodeAt, placeOf, plan, type Plan, type Unit } from './draw';
import * as edits from './edits';
import { step } from './move';
import { tickTasks } from './ticks';
import { boxAt, noteText, regionAt, shapeOf, tableAt, type Text as Note } from './shapes';

const props = defineProps<{ desk: Desk; picture: (box: HTMLElement, address: string, alt: string) => void }>();
const emit = defineEmits<{ pasted: [ClipboardEvent]; key: [KeyboardEvent]; follow: [leaf: Leaf]; full: [] }>();
const d = props.desk,
  l = d.lines;
/** Lines that are drawn before and behind the visible ones, and how many are drawn without looking. */
const AROUND = 120,
  SMALL = 600;
const root = useTemplateRef<HTMLElement>('root'),
  body = useTemplateRef<HTMLElement>('body'),
  above = useTemplateRef<HTMLElement>('above'),
  below = useTemplateRef<HTMLElement>('below');
/** What scrolls: the field itself, or the page of the note around it. */
let scroller: HTMLElement;

// ---- the text as it is read ----
let read: { version: number; text: Note } | undefined;
function text(): Note {
  const version = d.version.value;
  if (read?.version !== version) read = { version, text: noteText(l, d.state.value.lineEnd, d.moods) };
  return read.text;
}

// ---- what is drawn ----
let from = 0,
  to = 0,
  units: Unit[] = [],
  /** An empty line that is only drawn as one because the cursor is in it. */
  forced = -1;
const shows = { picture: (box: HTMLElement, address: string, alt: string) => props.picture(box, address, alt) };
const caretLine = () => (d.selection.value.start === d.selection.value.end ? l.line(d.selection.value.end) : -1);
/** Draws what differs. Lines that only moved keep their elements, and with them the cursor of the browser. */
function draw(moved = false) {
  const t = text();
  const own = caretLine();
  forced = own >= 0 && isGap(t, own) ? own : -1;
  // A table is drawn whole or not at all.
  const [a, z] = [tableAt(t, from), to > from ? tableAt(t, to - 1) : null];
  if (a) from = a.from;
  if (z) to = z.to + 1;
  const now = plan(t, from, to, forced, shows),
    old = units,
    next: Unit[] = [];
  const keep = (p: Plan, u: Unit) => {
    [u.from, u.to] = [p.from, p.to];
    return u;
  };
  if (moved) {
    const known = new Map(old.map((u) => [u.from, u]));
    for (const p of now) {
      const u = known.get(p.from);
      next.push(u && u.sign === p.sign ? keep(p, u) : made(p));
    }
  } else {
    const most = Math.min(now.length, old.length);
    let head = 0,
      tail = 0;
    while (head < most && now[head]!.sign === old[head]!.sign) head++;
    while (tail < most - head && now[now.length - 1 - tail]!.sign === old[old.length - 1 - tail]!.sign) tail++;
    now.forEach((p, i) => {
      const u = i < head ? old[i]! : i >= now.length - tail ? old[old.length - now.length + i]! : null;
      next.push(u ? keep(p, u) : made(p));
    });
  }
  units = next;
  const host = body.value!,
    stays = new Set<Node>(next.map((u) => u.el));
  for (const n of [...host.childNodes]) if (!stays.has(n)) n.remove();
  let at = host.firstChild;
  for (const u of next) {
    if (at === u.el) at = at.nextSibling;
    else host.insertBefore(u.el, at);
  }
}
const made = (p: Plan): Unit => {
  const u = p.make();
  u.sign = p.sign;
  return u;
};
function unitOf(line: number): Unit | undefined {
  let a = 0,
    z = units.length - 1;
  while (a < z) {
    const m = (a + z + 1) >> 1;
    if (units[m]!.from <= line) a = m;
    else z = m - 1;
  }
  const u = units[a];
  return u && line >= u.from && line <= u.to ? u : undefined;
}

// ---- heights, only guessed for lines that were never drawn ----
let heights: number[] = [],
  row = 26,
  across = 80;
const guess = (line: number) => {
  const n = l.text[line]!.length;
  return n ? row * Math.ceil(n / across) : row / 2;
};
function measure() {
  const w = root.value!.clientWidth;
  row = parseFloat(getComputedStyle(root.value!).lineHeight) || 26;
  across = Math.max(20, Math.floor((w || 660) / 7.6));
  heights = l.text.map((_, i) => guess(i));
}
function sum(a: number, z: number) {
  let n = 0;
  for (let i = a; i < z; i++) n += heights[i]!;
  return n;
}
const whole = () => l.count <= SMALL && l.length <= 100_000;
/** Notes the heights of drawn lines before others take their place. */
function note() {
  if (whole()) return;
  for (const u of units) {
    const h = u.el.offsetHeight;
    if (!h || u.to >= heights.length) continue;
    heights[u.from] = h;
    for (let i = u.from + 1; i <= u.to; i++) heights[i] = 0;
  }
}
function space() {
  above.value!.style.height = from ? sum(0, from) + 'px' : '0';
  below.value!.style.height = to < l.count ? sum(to, l.count) + 'px' : '0';
}
/** Moves the window so that some lines are in it. */
function show(a: number, z: number, moved = false) {
  note();
  [from, to] = whole() ? [0, l.count] : [Math.max(0, a - AROUND), Math.min(l.count, z + AROUND)];
  draw(moved);
  space();
  select();
}
/** The line at a height, counted from the first one. */
function lineAtY(y: number): number {
  const top = above.value!.offsetHeight,
    size = body.value!.offsetHeight;
  if (y >= top && y < top + size && units.length) {
    let a = 0,
      z = units.length - 1;
    while (a < z) {
      const m = (a + z + 1) >> 1;
      if (units[m]!.el.offsetTop - body.value!.offsetTop <= y - top) a = m;
      else z = m - 1;
    }
    return units[a]!.from;
  }
  let i = y < top ? 0 : to,
    n = y < top ? 0 : top + size;
  for (; i < l.count - 1; i++) {
    n += heights[i]!;
    if (n > y) return i;
  }
  return Math.max(0, l.count - 1);
}
function view(): [number, number] {
  const top = above.value!.getBoundingClientRect().top,
    r = scroller.getBoundingClientRect();
  return [lineAtY(r.top - top), lineAtY(r.bottom - top)];
}
/** Keeps the lines on screen drawn while the note is scrolled. */
function follow() {
  place();
  if (composing || (whole() && !from && to === l.count)) return;
  const [a, z] = view();
  if ((a >= from + 20 || !from) && (z < to - 20 || to === l.count)) return;
  const top = () => unitOf(a)?.el.getBoundingClientRect().top;
  const was = top();
  show(a, z, true);
  // Guessed heights became real ones, so what was on top stays there.
  const now = top();
  if (was !== undefined && now !== undefined && Math.abs(now - was) > 0.5) scroller.scrollTop += now - was;
}

// ---- the selection ----
let backward = false,
  /** What the page shows of the selection. When it still does, the selection may reach further than the page. */
  shown: [Node, number, Node, number] | null = null,
  /** A change of the selection that comes from here. */
  mine = false;
const pending = shallowRef<edits.Pending>();
function nodeOf(offset: number): [Node, number] {
  const [line, column] = l.place(offset);
  const u = unitOf(line);
  if (u) return nodeAt(u, line, column);
  const edge = line < from ? units[0] : units.at(-1);
  if (!edge) return [body.value!, 0];
  return line < from ? nodeAt(edge, edge.from, 0) : nodeAt(edge, edge.to, Infinity);
}
const focused = () => !!root.value && document.activeElement === root.value;
function select() {
  if (!focused()) return;
  const s = d.selection.value,
    sel = document.getSelection();
  if (!sel || !units.length) return;
  const a = nodeOf(backward ? s.end : s.start),
    z = s.start === s.end ? a : nodeOf(backward ? s.start : s.end);
  if (sel.anchorNode !== a[0] || sel.anchorOffset !== a[1] || sel.focusNode !== z[0] || sel.focusOffset !== z[1])
    sel.setBaseAndExtent(...a, ...z);
  shown = [sel.anchorNode!, sel.anchorOffset, sel.focusNode!, sel.focusOffset];
}
/** Where a place on the screen is in the source. */
function offsetOf(node: Node, offset: number, was = -1): number | null {
  if (!body.value!.contains(node)) {
    // Beside the lines: before the first or behind the last one.
    const r = document.createRange();
    r.setStart(node, offset);
    return units.length ? (r.comparePoint(body.value!, 0) >= 0 ? l.start(units[0]!.from) : endOf(units.at(-1)!.to)) : null;
  }
  let u: Unit | undefined;
  if (node === body.value) {
    if (offset >= units.length) return units.length ? endOf(units.at(-1)!.to) : null;
    u = units[offset]!;
    [node, offset] = [u.el, 0];
  } else u = units.find((x) => x.el.contains(node));
  if (!u) return null;
  const column = was >= 0 ? was - l.start(u.from) : -1;
  const [line, at] = placeOf(u, node, offset, column);
  return l.offset(line, at);
}
const endOf = (line: number) => l.start(line) + l.text[line]!.length;
/** Takes over what a person selected on the page. */
function selected() {
  if (!focused() || composing) return;
  const sel = document.getSelection();
  if (!sel?.anchorNode || !sel.focusNode || !root.value!.contains(sel.anchorNode)) return;
  const [a, n, z, m] = [sel.anchorNode, sel.anchorOffset, sel.focusNode, sel.focusOffset];
  if (shown && shown[0] === a && shown[1] === n && shown[2] === z && shown[3] === m) return;
  const s = d.selection.value,
    [oldAnchor, oldFocus] = backward ? [s.end, s.start] : [s.start, s.end];
  const still = shown && shown[0] === a && shown[1] === n;
  const focus = offsetOf(z, m, oldFocus),
    anchor = still ? oldAnchor : a === z && n === m ? focus : offsetOf(a, n, oldAnchor);
  if (focus === null || anchor === null) return;
  const line = l.line(focus);
  if (focus === anchor && line !== forced && isGap(text(), line)) {
    // The room between two paragraphs is no line to write in, so the cursor goes on to the next words.
    const t = text(),
      next = focus > oldFocus ? regionAt(t, l.start(line + 1)) : regionAt(t, endOf(line - 1)),
      to = l.start(next.line) + (focus > oldFocus ? next.from : next.to);
    backward = false;
    choose({ start: to, end: to });
    select();
    return;
  }
  backward = focus < anchor;
  shown = [a, n, z, m];
  choose({ start: Math.min(anchor, focus), end: Math.max(anchor, focus) });
}
/** Selects a part of the source and shows it. */
function choose(s: Span) {
  const old = d.selection.value;
  if (old.start !== s.start || old.end !== s.end) {
    mine = true;
    d.selection.value = s;
    d.extras.value = [];
    mine = false;
    d.pause();
    pending.value = undefined;
  }
  tidy();
  later();
}
/** An empty line becomes a real one while the cursor is in it, and the page shows exactly what is selected. */
function tidy() {
  const own = caretLine(),
    line = own >= 0 && isGap(text(), own) ? own : -1;
  if (line !== forced) draw();
  const s = d.selection.value,
    sel = document.getSelection();
  if (s.start !== s.end || !sel?.focusNode) return line >= 0 ? select() : undefined;
  const at = nodeOf(s.end);
  if (at[0] !== sel.focusNode || at[1] !== sel.focusOffset) {
    // The browser may stand at the end of the words before while the cursor belongs to the next ones.
    if (offsetOf(sel.focusNode, sel.focusOffset) !== s.end || !(sel.focusNode instanceof Text)) select();
  }
}

// ---- changes ----
let composing = false;
type Done = edits.Result | Span | { pending: edits.Pending } | null | undefined;
/** Makes a change, selects something else, or only notes what the next letter looks like. */
function apply(r: Done, kind: 'typed' | 'whole' = 'whole'): boolean {
  if (!r) return false;
  if ('change' in r) {
    backward = false;
    const done = d.edit(r.change, kind);
    pending.value = done ? r.pending : undefined;
    return done;
  }
  if ('pending' in r) {
    pending.value = r.pending;
    return true;
  }
  backward = false;
  choose({ start: r.start, end: r.end });
  select();
  reveal();
  return true;
}
function changed(touched: Touched[] | null) {
  if (composing) {
    // Drawn as soon as the input method is done.
    stale = true;
    return;
  }
  if (!touched) {
    measure();
    show(0, 40);
    return later();
  }
  if (!whole()) {
    let size = heights.length;
    for (const t of touched) {
      const fresh = Array.from({ length: t.came }, (_, i) => (t.from + i < l.count ? guess(t.from + i) : row));
      if (t.came < 5000) heights.splice(t.from, t.gone, ...fresh);
      else heights = l.text.map((_, i) => guess(i));
    }
    if (heights.length !== l.count) heights = l.text.map((_, i) => guess(i));
    size = l.count - size;
    if (touched[0]!.from < from) from = Math.max(0, from + size);
    to = Math.min(l.count, Math.max(from + 1, to + size));
    if (to - from > 6 * AROUND || !units.length || (from === 0 && to < AROUND)) return show(...view());
  } else [from, to] = [0, l.count];
  draw();
  space();
}
let stale = false;
const locked = () => d.locked;
/** While a word is put together by an input method, the page is left alone. */
function compose(on: boolean, e?: CompositionEvent) {
  if (on) {
    selected();
    composing = true;
    return;
  }
  composing = false;
  const words = e?.data ?? '';
  // What the input method left on the page goes away. It comes back as a change of the source.
  units = [];
  body.value!.replaceChildren();
  shown = null;
  if (stale) {
    stale = false;
    measure();
  }
  if (words && !locked()) put(words, 'typed');
  if (!units.length) {
    draw();
    space();
  }
  select();
  later();
}
function put(words: string, kind: 'typed' | 'whole' = 'whole'): boolean {
  const r = edits.typeText(text(), d.selection.value, words, pending.value);
  if (!r.change.edits.length) return false;
  return apply(r, d.selection.value.start === d.selection.value.end ? kind : 'whole');
}
/** The selection an input event is about, which spelling corrections choose themselves. */
function ranged(e: InputEvent): Span | null {
  const r = e.getTargetRanges?.()[0];
  if (!r) return null;
  const [a, z] = [offsetOf(r.startContainer, r.startOffset), offsetOf(r.endContainer, r.endOffset)];
  return a === null || z === null ? null : { start: Math.min(a, z), end: Math.max(a, z) };
}
function beforeInput(e: InputEvent) {
  if (composing || e.inputType === 'insertCompositionText') return;
  e.preventDefault();
  if (locked()) return;
  selected();
  const t = text(),
    s = d.selection.value,
    kind = e.inputType;
  const reach = kind.includes('Word') ? 'word' : /Line/.test(kind) ? 'line' : 'letter';
  if (kind === 'historyUndo') void d.undo();
  else if (kind === 'historyRedo') void d.redo();
  else if (kind === 'insertReplacementText') {
    const words = e.data ?? e.dataTransfer?.getData('text/plain'),
      own = ranged(e);
    if (words && own) apply(edits.typeText(t, own, words));
  } else if (kind === 'insertText' || kind === 'insertFromYank') {
    if (e.data) put(e.data, 'typed');
  } else if (kind === 'insertParagraph') apply(edits.enter(t, s));
  else if (kind === 'insertLineBreak') apply(edits.enter(t, s, true));
  else if (/^delete.*Backward$/.test(kind) || kind === 'deleteContent')
    apply(edits.back(t, s, reach), s.start === s.end ? 'typed' : 'whole');
  else if (/^delete.*Forward$/.test(kind)) apply(edits.forward(t, s, reach), s.start === s.end ? 'typed' : 'whole');
  else if (kind === 'deleteByCut' || kind === 'deleteEntireSoftLine')
    apply(s.end > s.start ? edits.typeText(t, s, '') : edits.back(t, s, 'line'));
  else if (kind === 'formatBold') look('strong');
  else if (kind === 'formatItalic') look('em');
  else if (kind === 'formatUnderline') look('under');
  else if (kind === 'formatStrikeThrough') look('strike');
}
/** Something changed the page that was not asked. It is drawn anew from the source. */
function unexpected() {
  if (composing) return;
  units = [];
  body.value!.replaceChildren();
  shown = null;
  draw();
  space();
  select();
}
function look(what: Look, target?: string): boolean {
  if (locked()) return false;
  const done = apply(edits.format(text(), d.selection.value, what, pending.value, target));
  later();
  return done;
}
const looks = computed(() => {
  void d.version.value;
  return edits.looksAt(text(), d.selection.value, pending.value);
});

// ---- keys ----
let leave = false;
const plainArrow = /^(Shift\+)?Arrow(Left|Right)$/;
function key(e: KeyboardEvent) {
  // The browser tells of a moved cursor a little later, which quick typing can overtake.
  selected();
  emit('key', e);
  if (e.defaultPrevented || e.isComposing || e.keyCode === 229) return;
  const p = pressed(e),
    s = d.selection.value;
  if (p === combo('undo') || p === combo('redo') || (p === 'Mod+Shift+Z' && combo('redo') === 'Mod+Y')) {
    e.preventDefault();
    void (p === combo('undo') ? d.undo() : d.redo());
    return;
  }
  if (/^Mod\+(Shift\+)?(Home|End)$/.test(p) || p === 'Mod+A') {
    e.preventDefault();
    const at = e.key === 'Home' ? 0 : l.length,
      anchor = p === 'Mod+A' ? 0 : e.shiftKey ? (backward ? s.end : s.start) : at;
    backward = at < anchor;
    choose({ start: Math.min(anchor, at), end: Math.max(anchor, at) });
    if (p !== 'Mod+A') reveal();
    select();
    return;
  }
  const quick = (
    {
      'Mod+B': 'strong',
      'Mod+I': 'em',
      'Mod+U': 'under',
      'Mod+Shift+X': 'strike',
      'Mod+Shift+H': 'mark',
      'Mod+E': 'code',
    } as Record<string, Look>
  )[p];
  if (quick) {
    e.preventDefault();
    look(quick);
    return;
  }
  // The cursor may have been scrolled away. It is brought back before it is used.
  if (!/^(Control|Alt|Shift|Meta|PageUp|PageDown|F\d+)$/.test(e.key) && !(mac ? e.metaKey : e.ctrlKey) && !unitOf(l.line(at())))
    reveal();
  if (plainArrow.test(p) && over(e.key === 'ArrowLeft' ? -1 : 1, e.shiftKey)) return e.preventDefault();
  if (locked()) return;
  if (/^(Shift\+)?Tab$/.test(p)) {
    // After Escape the key leaves the field, as it does everywhere else.
    if (leave) return;
    e.preventDefault();
    apply(edits.tab(text(), s, e.shiftKey ? -1 : 1));
  } else if (/^Alt\+Arrow(Up|Down)$/.test(p)) {
    e.preventDefault();
    apply(step(text(), s.start, e.key === 'ArrowUp' ? -1 : 1));
  }
  leave = p === 'Escape';
}
const at = () => (backward ? d.selection.value.start : d.selection.value.end);
/** Goes over something that is one letter for the cursor: a picture, a note or a letter behind a backslash. */
function over(by: 1 | -1, more: boolean): boolean {
  const s = d.selection.value;
  if (s.start !== s.end && !more) return false;
  const t = text(),
    n = at(),
    r = regionAt(t, n);
  if (r.plain) return false;
  const leaf = edits.beside(t, n, by);
  if (!leaf || leaf.kind === 'text') return false;
  const next = by > 0 ? leaf.end : leaf.start,
    anchor = more ? (backward ? s.end : s.start) : next;
  backward = next < anchor;
  choose({ start: Math.min(anchor, next), end: Math.max(anchor, next) });
  select();
  reveal();
  return true;
}
function copy(e: ClipboardEvent, cut: boolean) {
  selected();
  const s = d.selection.value;
  e.preventDefault();
  if (s.start === s.end) return;
  e.clipboardData?.setData('text/plain', edits.copied(text(), s));
  if (cut && !locked()) apply(edits.typeText(text(), s, ''));
}

// ---- the mouse ----
function down(e: PointerEvent) {
  leave = false;
  const target = e.target as HTMLElement;
  if (target instanceof HTMLInputElement) return;
  // Below the last line there is always room to go on writing, also behind a table or a picture.
  const last = body.value!.getBoundingClientRect().bottom;
  if (e.button || e.clientY <= last || to < l.count || locked()) return;
  e.preventDefault();
  root.value!.focus({ preventScroll: true });
  const line = l.count - 1,
    x = shapeOf(text(), line);
  const end = l.length;
  if (l.text[line]!.trim() && (boxAt(text(), line) || x.kind === 'rule' || x.kind === 'under' || x.kind === 'head')) {
    const br = d.state.value.lineEnd;
    apply({
      change: {
        edits: [{ range: { start: end, end }, text: br + br }],
        selection: { start: end + 2 * br.length, end: end + 2 * br.length },
      },
    });
  } else {
    choose({ start: end, end });
    select();
  }
}
function press(e: MouseEvent) {
  if (e.target instanceof HTMLInputElement) return e.preventDefault();
  const pic = (e.target as HTMLElement).closest<HTMLElement>('.pic');
  if (pic && !e.button) {
    // A click takes the picture as a whole, and what can be done with it appears.
    e.preventDefault();
    const start = offsetOf(pic.previousSibling!, 0);
    if (start === null) return;
    root.value!.focus({ preventScroll: true });
    backward = false;
    choose({ start, end: start });
    select();
    later();
    if (e.detail === 2) emit('full');
    return;
  }
  if (e.detail !== 3 || e.button) return;
  // Three clicks take the words of a line, not the start of the next one.
  e.preventDefault();
  const r = regionAt(text(), at());
  backward = false;
  choose({ start: l.start(r.line) + r.from, end: l.start(r.line) + r.to });
  select();
}
function click(e: MouseEvent) {
  const target = e.target as HTMLElement;
  if (target instanceof HTMLInputElement) {
    const u = units.find((x) => x.el.contains(target));
    const start = u ? l.start(u.from) : 0,
      c = u && !locked() ? tickTasks(l, start) : null;
    e.preventDefault();
    if (!c) return;
    const s = d.selection.value;
    d.edit({ ...c, selection: s });
    return;
  }
  if (!(mac ? e.metaKey : e.ctrlKey) || !target.closest('.wiki, .to')) return;
  e.preventDefault();
  const leaf = edits.leafAt(text(), at());
  if (leaf) emit('follow', leaf);
}

// ---- places on the screen ----
function box(offset: number): DOMRect | undefined {
  if (!unitOf(l.line(offset))) return;
  const [node, n] = nodeOf(offset);
  if (node instanceof Text) {
    const r = document.createRange();
    r.setStart(node, n);
    const b = r.getClientRects?.()[0];
    if (b) return b;
  }
  const el = node instanceof HTMLElement ? node : node.parentElement!,
    b = el.getBoundingClientRect();
  return new DOMRect(b.left, b.top, 0, Math.min(b.height, row));
}
/** Brings the cursor into view. */
function reveal(centre = false) {
  if (!scroller) return;
  const line = l.line(at());
  if (!unitOf(line)) {
    show(line, line + 40);
    const u = unitOf(line);
    if (u)
      scroller.scrollTop += u.el.getBoundingClientRect().top - scroller.getBoundingClientRect().top - scroller.clientHeight / 2;
  }
  const b = box(at());
  if (!b) return;
  const v = scroller.getBoundingClientRect(),
    edge = Math.min(3 * row, v.height / 4),
    y = b.top - v.top;
  if (centre) scroller.scrollTop += y - v.height * 0.4;
  else if (y < 8) scroller.scrollTop += y - edge;
  else if (y + b.height > v.height - 8) scroller.scrollTop += y + b.height - v.height + edge;
}
/** Where the selection is on the screen, for what is shown beside it. */
const spot = shallowRef<DOMRect>(),
  here = ref(false);
function place() {
  const s = d.selection.value;
  here.value = focused();
  const [a, z] = [box(s.start), box(s.end)];
  const [p, q] = [a ?? z, z ?? a];
  spot.value =
    p && q
      ? new DOMRect(Math.min(p.left, q.left), p.top, Math.abs(q.left - p.left), Math.max(p.height, q.bottom - p.top))
      : undefined;
}
let frame = 0;
function later() {
  if (frame) return;
  frame = requestAnimationFrame(() => {
    frame = 0;
    if (root.value) place();
  });
}

let resizer: ResizeObserver | undefined,
  wide = 0;
onMounted(() => {
  scroller = root.value!.closest<HTMLElement>('[data-scroll]') ?? root.value!;
  measure();
  show(0, 40);
  d.heard.add(changed);
  document.addEventListener('selectionchange', selected);
  scroller.addEventListener('scroll', follow, { passive: true });
  if (typeof ResizeObserver !== 'undefined') {
    resizer = new ResizeObserver(() => {
      const w = root.value?.clientWidth ?? 0;
      if (!w || w === wide) return;
      wide = w;
      if (!whole()) {
        measure();
        note();
        space();
      }
      follow();
    });
    resizer.observe(root.value!);
  }
  // A place that was found or left in the other view stays in view.
  if (d.selection.value.end) requestAnimationFrame(() => root.value && reveal(true));
});
onBeforeUnmount(() => {
  d.heard.delete(changed);
  document.removeEventListener('selectionchange', selected);
  scroller?.removeEventListener('scroll', follow);
  resizer?.disconnect();
  cancelAnimationFrame(frame);
});
watch(
  d.selection,
  () => {
    if (mine || composing) return;
    if (pending.value && pending.value.at !== d.selection.value.end) pending.value = undefined;
    const own = caretLine();
    if ((own >= 0 && isGap(text(), own) ? own : -1) !== forced && read) draw();
    select();
    if (focused()) reveal();
    later();
  },
  { flush: 'sync' },
);
function focus() {
  const el = root.value;
  if (!el) return;
  el.focus({ preventScroll: true });
  shown = null;
  select();
  reveal();
}
/** The box of the picture that starts at a place in the source. */
function pictureBox(start: number): HTMLElement | undefined {
  if (start < 0) return;
  const line = l.line(start),
    u = unitOf(line),
    at = start - l.start(line);
  for (const h of u?.holders ?? []) {
    if (u!.from + h.row !== line) continue;
    for (const b of h.bits) {
      const next = b.node.nextSibling;
      if (b.at === at && b.whole && next instanceof HTMLElement && next.classList.contains('pic')) return next;
    }
  }
}
/** The unit under a height on the screen, for moving it with the mouse. */
const unitAt = (y: number) =>
  units.find((u) => {
    const b = u.el.getBoundingClientRect();
    return y >= b.top && y < b.bottom;
  });
defineExpose({
  focus,
  ends: (s: string) => s.replace(/\r\n|\r|\n/g, d.state.value.lineEnd),
  make: (c: MdChange) => d.edit(c),
  put,
  apply,
  look,
  looks,
  text,
  spot,
  here,
  caret: () => box(d.selection.value.end),
  unitAt,
  pictureBox,
  bounds: () => body.value?.getBoundingClientRect(),
  scroller: () => scroller,
  reveal,
});
</script>
<template>
  <div
    ref="root"
    class="finished selectable"
    :contenteditable="desk.locked ? 'false' : 'true'"
    :tabindex="0"
    role="textbox"
    aria-multiline="true"
    aria-label="Note text"
    spellcheck="true"
    autocapitalize="sentences"
    data-placeholder="Write, or press / to insert something"
    :class="{ empty: !desk.lines.length && desk.version.value >= 0 }"
    @beforeinput="beforeInput($event as InputEvent)"
    @input="unexpected"
    @compositionstart="compose(true)"
    @compositionend="compose(false, $event)"
    @keydown="key"
    @pointerdown="down"
    @mousedown="press"
    @click="click"
    @copy="copy($event, false)"
    @cut="copy($event, true)"
    @paste.prevent="emit('pasted', $event)"
    @dragstart.prevent
    @focus="later"
    @blur="later"
  >
    <div ref="above" class="room" contenteditable="false" />
    <div ref="body" class="sheet" />
    <div ref="below" class="room" contenteditable="false" />
  </div>
</template>
<style scoped>
.finished {
  position: relative;
  color: var(--ink);
  outline: none;
  overflow-anchor: none;
  white-space: break-spaces;
  overflow-wrap: anywhere;
  tab-size: 4;
  cursor: text;
}
.sheet {
  position: relative;
}
.finished.empty::before {
  content: attr(data-placeholder);
  position: absolute;
  color: var(--muted);
  pointer-events: none;
}
.sheet :deep(.ln) {
  position: relative;
  min-height: 1lh;
  padding-left: calc(var(--in, 0) * 0.8em);
}
.sheet :deep(.gap) {
  height: 0.6lh;
  min-height: 0;
}
.sheet :deep(.under) {
  height: 0;
  min-height: 0;
}
.sheet :deep(.quoted) {
  --step: 18px;
  padding-left: calc(var(--quotes) * var(--step) + var(--in, 0) * 0.8em);
  color: var(--muted);
}
.sheet :deep(.quoted)::after {
  content: '';
  position: absolute;
  inset: 0 auto 0 0;
  width: calc(var(--quotes) * var(--step));
  background: repeating-linear-gradient(90deg, var(--line-strong) 0 3px, transparent 3px var(--step));
  pointer-events: none;
}
.sheet :deep(.head) {
  font-family: var(--display);
  font-weight: 650;
  line-height: 1.3;
  letter-spacing: -0.012em;
}
.sheet :deep(.h1) {
  font-size: 1.7em;
}
.sheet :deep(.h2) {
  font-size: 1.35em;
}
.sheet :deep(.h3) {
  font-size: 1.15em;
}
.sheet :deep(.item[data-sign])::before {
  content: attr(data-sign);
  position: absolute;
  margin-left: -1.25em;
  color: var(--muted);
}
.sheet :deep(.item.number[data-sign])::before {
  margin-left: -4em;
  width: 3.6em;
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.sheet :deep(.item) {
  margin-block: 0.15em;
}
.sheet :deep(.task > input) {
  position: absolute;
  width: 1.1em;
  height: 1.1em;
  margin: 0.25em 0 0 -1.6em;
  accent-color: var(--action);
  cursor: pointer;
}
.sheet :deep(.done) {
  color: var(--muted);
  text-decoration: line-through;
}
.sheet :deep(:is(.code, .fence, .maths, .meta, .comment)) {
  font-family: ui-monospace, 'Cascadia Mono', 'SF Mono', Menlo, Consolas, 'Noto Sans Mono', 'Liberation Mono', monospace;
  font-size: 0.88em;
  background: var(--sunken);
  padding-inline: 12px;
}
.sheet :deep(:is(.fence, .meta, .comment)) {
  color: var(--muted);
}
.sheet :deep(.fence) {
  min-height: 1lh;
}
.sheet :deep(.top) {
  border-radius: 8px 8px 0 0;
}
.sheet :deep(.end) {
  border-radius: 0 0 8px 8px;
}
.sheet :deep(.top.end) {
  border-radius: 8px;
}
.sheet :deep(hr) {
  margin: 0;
  position: absolute;
  inset: 50% 0 auto;
  border: 0;
  border-top: 1px solid var(--line-strong);
}
.sheet :deep(code) {
  font-family: ui-monospace, 'Cascadia Mono', 'SF Mono', Menlo, Consolas, 'Noto Sans Mono', 'Liberation Mono', monospace;
  font-size: 0.9em;
  background: var(--sunken);
  border-radius: 4px;
  padding: 0.1em 0.3em;
}
.sheet :deep(mark) {
  background: color-mix(in srgb, var(--qh-amber) 34%, transparent);
  color: inherit;
  border-radius: 3px;
}
.sheet :deep(strong) {
  font-weight: 650;
}
.sheet :deep(:is(.to, .wiki)) {
  color: var(--action);
  text-decoration: underline;
  text-decoration-thickness: 1px;
  text-underline-offset: 0.18em;
}
.sheet :deep(.wiki) {
  text-decoration-style: dotted;
}
.sheet :deep(.tabled) {
  overflow-x: auto;
  padding-block: 4px;
}
.sheet :deep(table) {
  border-collapse: collapse;
  min-width: min(100%, 240px);
  font-size: 0.95em;
}
.sheet :deep(:is(th, td)) {
  border: 1px solid var(--line-strong);
  padding: 4px 12px;
  min-width: 56px;
  text-align: left;
  vertical-align: top;
  overflow-wrap: break-word;
}
.sheet :deep(th) {
  background: var(--sunken);
  font-weight: 600;
}
.sheet :deep(.pic) {
  display: inline-block;
  max-width: 100%;
  vertical-align: bottom;
  color: var(--muted);
  font-size: 0.9em;
}
.sheet :deep(.pic img) {
  display: block;
  max-width: 100%;
  max-height: 480px;
  border-radius: 8px;
}
.sheet :deep(.pic[style] img) {
  width: 100%;
  max-height: none;
}
.sheet :deep(.captioned) {
  text-align: center;
}
.sheet :deep(.captioned > :is(span, small)) {
  display: block;
}
.sheet :deep(.captioned > small) {
  padding-top: 4px;
}
.sheet :deep(.pic:not(:has(img))) {
  border: 1px dashed var(--line-strong);
  border-radius: 8px;
  padding: 8px 12px;
}
@media print {
  .finished {
    cursor: auto;
  }
}
</style>
