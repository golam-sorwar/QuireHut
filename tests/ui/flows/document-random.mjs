import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { root } from '../app.mjs';

const ROUNDS = Number(process.env.FF_ROUNDS) || 500;
const LANES = 4;

/** Repeatable chance: a failed round can be run again with the same number. */
function chance(seed) {
  let a = seed >>> 0;
  const next = () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const upTo = (n) => Math.floor(next() * n);
  return { upTo, of: (list) => list[upTo(list.length)] };
}

const clean = (format = {}) =>
  Object.fromEntries(Object.entries(format ?? {}).filter(([, v]) => v !== undefined && v !== null).sort(([a], [b]) => (a < b ? -1 : 1)));

/**
 * Random writing with the real editor and the real writer: type, split, join, format, lists, paste, table, undo, save
 * and open again. The screen and the saved file have to agree, and a paragraph nobody touched has to keep every sign.
 */
export default async function documentRandom({ home, out, post }) {
  const desktop = join(root, 'apps/desktop');
  const { createServer } = await import(pathToFileURL(createRequire(join(desktop, 'package.json')).resolve('vite')).href);
  // The editor only needs the author's name from the store, and no window.
  const store = 'virtual:store';
  const vite = await createServer({
    root: desktop,
    configFile: false,
    logLevel: 'error',
    appType: 'custom',
    server: { middlewareMode: true, watch: null, hmr: false, ws: false },
    optimizeDeps: { noDiscovery: true },
    resolve: { alias: { '@/lib/store': store, '@/lib/shortcuts': store, '@': join(desktop, 'src') } },
    plugins: [
      {
        name: 'store',
        resolveId: (id) => (id === store ? id : undefined),
        load: (id) => (id === store ? "export const settings = { author: 'Random' }; export const label = (s) => s;" : undefined),
      },
    ],
  });
  // The keyboard now reads a DOM range, including for paragraphs with no formatting.
  const { Window } = await import(pathToFileURL(createRequire(join(desktop, 'package.json')).resolve('happy-dom')).href);
  const win = new Window();
  const had = { HTMLElement: globalThis.HTMLElement, NodeFilter: globalThis.NodeFilter, document: globalThis.document };
  try {
    const { wordEditor } = await vite.ssrLoadModule('/src/words/editor.ts');
    const { wordKeys } = await vite.ssrLoadModule('/src/words/keys.ts');
    const { paragraph, parts, tableBlock } = await vite.ssrLoadModule('/src/words/layout.ts');
    const { pieces } = await vite.ssrLoadModule('/src/words/runs.ts');
    const { copyReport } = await vite.ssrLoadModule('/src/words/copied.ts');

    const { place, selection } = await vite.ssrLoadModule('/src/words/selection.ts');
    // Set only now: Vue looks for a real window while it loads.
    Object.assign(globalThis, { HTMLElement: win.HTMLElement, NodeFilter: win.NodeFilter, document: win.document });

    /** One paragraph the way a reader sees it, whatever way it is kept. */
    const seen = (b) => {
      const words = [];
      for (const p of pieces(b)) {
        const one = { text: p.text, look: clean(parts(p.format)[1]), link: p.link ?? null, note: p.footnote ?? null };
        const tail = words.at(-1);
        if (!one.text && !one.note) continue;
        if (tail && !tail.note && JSON.stringify([tail.look, tail.link]) === JSON.stringify([one.look, one.link])) {
          tail.text += one.text;
          tail.note = one.note;
        } else words.push(one);
      }
      return {
        text: b.text,
        heading: b.heading ?? null,
        list: b.list ? [b.list.kind, b.list.level] : null,
        paragraph: clean(parts(b.format)[0]),
        words: b.table || b.contents ? [] : words,
        rows: b.table?.rows ?? null,
        contents: b.contents ?? null,
      };
    };

    const source = join(home, 'Random.docx');
    execFileSync('python3', [
      '-I',
      '-c',
      `import sys
from docx import Document
from docx.shared import Pt, RGBColor
d = Document()
d.add_heading('Garden plan', 1)
p = d.add_paragraph('Plant the ')
p.add_run('red').bold = True
r = p.add_run(' roses'); r.italic = True; r.font.color.rgb = RGBColor(200, 0, 0)
p.add_run(' first.')
p.paragraph_format.space_after = Pt(18)
d.add_paragraph('Water every day', style='List Bullet')
d.add_paragraph('Ångström, naïve, বাংলা, 日本語 👩‍🌾', style='List Bullet')
t = d.add_table(rows=2, cols=2); t.style = 'Table Grid'
for i, w in enumerate(['Bed', 'Plant', 'North', 'Fern']): t.cell(i // 2, i % 2).text = w
d.add_heading('Tools', 2)
r = d.add_paragraph().add_run('Spade & fork < rake'); r.font.strike = True; r.font.size = Pt(14)
d.add_paragraph('Last line stays')
d.save(sys.argv[1])`,
      source,
    ]);
    const [first] = await (async () => {
      await post('/shell', [source]);
      return post('/call', { do: 'pickFiles', many: false });
    })();
    assert.ok(first?.handle, JSON.stringify(first));
    const ask = async (body) => {
      const result = await post('/call', body);
      assert.ok(!result?.kind && !result?.code, JSON.stringify(result).slice(0, 400));
      return result;
    };
    const read = (handle) => ask({ do: 'runTool', kind: 'words.read', handles: [handle], params: {}, saveGrant: null });
    const original = await read(first.handle);
    const texts = ['a', ' ', 'Rain', 'é', '&<', 'বা', '👍', 'x y'];
    const jobs = [];

    // The answers to two file dialogs must not be exchanged between lanes.
    let dialogs = Promise.resolve();
    const dialog = (file, call) => (dialogs = dialogs.then(() => post('/shell', [file])).then(() => post('/call', call)));

    async function round(seed) {
      const r = chance(seed);
      const e = wordEditor({ page: () => undefined, review: () => {}, suggested: () => {} });
      e.loaded.value = original;
      e.blocks.value = original.blocks;
      e.saved.value = original.blocks;
      const keys = wordKeys(e, () => {});
      const area = win.document.createElement('div');
      area.setAttribute('contenteditable', 'true');
      win.document.body.append(area);
      const select = (from, to) => {
        place(area, from, to);
        e.span.value = selection(area, e.index.value);
        assert.deepEqual(e.span.value, { start: e.index.value, end: e.index.value, from, to });
      };
      const aim = () => {
        const b = e.selected.value;
        const n = b?.text.length ?? 0;
        // Stay between whole signs, as a browser does.
        const edge = (at) => (/[\uDC00-\uDFFF]/.test(b?.text[at] ?? '') ? at - 1 : at);
        const x = edge(r.upTo(n + 1)),
          y = r.upTo(3) ? x : edge(r.upTo(n + 1));
        area.dataset.at = String(e.index.value);
        area.textContent = b?.text ?? '';
        select(Math.min(x, y), Math.max(x, y));
      };
      const press = (key, more = {}) => {
        let handled = false;
        keys({ key, target: area, isComposing: false, preventDefault: () => (handled = true), stopPropagation() {}, ...more });
        if (key === 'Enter') assert.ok(handled, 'the editor must handle paragraph breaks');
      };
      const log = [];
      const steps = {
        type: () => {
          const { from, to } = e.span.value,
            word = r.of(texts),
            old = e.selected.value.text;
          e.input(old.slice(0, from) + word + old.slice(to));
          const at = from + word.length;
          e.span.value = { start: e.index.value, end: e.index.value, from: at, to: at };
        },
        split: () => press('Enter'),
        join: () => {
          select(0, 0);
          press('Backspace');
        },
        reach: () => {
          const i = e.index.value + 1;
          if (paragraph(e.blocks.value[i])) {
            const n = e.blocks.value[i].text.length;
            e.span.value = { start: i - 1, end: i, from: e.span.value.from, to: r.upTo(2) ? n : 0 };
            if (r.upTo(2)) press('Delete');
            else e.mark({ bold: true });
          }
        },
        mark: () =>
          e.mark(
            r.of([
              { bold: true },
              { italic: true },
              { underline: true },
              { strike: true },
              { strike: undefined },
              { position: 'superscript' },
              { color: 'C62828' },
              { highlight: 'yellow' },
              { size: 9 },
              { font: 'Georgia' },
              { align: 'center' },
              { spacing: 360 },
              { before: 120 },
              { after: 0 },
              { pageBreak: true },
              { link: 'https://example.com/a?b=1&c=2' },
            ]),
          ),
        list: () => e.listStyle(r.of(['bullet', 'number', 'deeper', 'less'])),
        indent: () => e.indent(r.of([1, -1])),
        clear: () => e.clear(),
        heading: () => e.format(r.upTo(4)),
        paste: () =>
          e.paste({
            target: area,
            preventDefault() {},
            clipboardData: { getData: (kind) => (kind === 'text/plain' ? r.of(['one', 'two\nlines', 'tab\tbed\n1\t2']) : '') },
          }),
        table: () => e.insertItems([tableBlock({ header: true, rows: [['Day', 'Work'], ['1', r.of(texts)]] })]),
        contents: () =>
          e.blocks.value.some((b) => b.contents) || e.insertItems([{ text: '', locked: false, contents: { title: 'Contents', levels: 2 } }]),
        undo: () => e.undo(),
        redo: () => e.undo(true),
      };
      const many = 4 + r.upTo(14);
      for (let n = 0; n < many; n++) {
        const places = e.blocks.value.map((b, i) => (paragraph(b) ? i : -1)).filter((i) => i >= 0);
        if (r.upTo(3) || !paragraph(e.selected.value)) e.index.value = r.of(places);
        aim();
        const name = r.of([...Object.keys(steps), 'type', 'type', 'type']);
        log.push(`${name}@${e.index.value}`);
        steps[name]();
      }
      area.remove();
      const what = `round ${seed}: ${log.join(' ')}`;
      // Every step can be taken back, down to the very same document.
      const kept = e.blocks.value;
      while (e.back.value.length) e.undo();
      assert.ok(e.blocks.value === original.blocks, `Undo returns to the start, ${what}`);
      while (e.blocks.value !== kept && e.forward.value.length) e.undo(true);
      assert.ok(e.blocks.value === kept, `Redo returns to where the writing ended, ${what}`);

      const file = join(out, `random-${seed}.docx`);
      const grant = await dialog(file, { do: 'pickSave', name: 'random.docx' });
      await ask({
        do: 'runTool',
        kind: 'words.save',
        handles: [first.handle],
        saveGrant: grant.grant,
        params: { format: 'docx', revision: original.revision, comments: original.comments, blocks: e.blocks.value },
      }).catch((error) => assert.fail(`${error.message}, ${what}`));
      const [again] = await dialog(file, { do: 'pickFiles', many: false });
      const saved = await read(again.handle);
      assert.deepEqual(saved.blocks.map(seen), e.blocks.value.map(seen), what);
      // A copy that is right must not be called incomplete. What the writing took out itself is named too.
      const left = copyReport(e.blocks.value, saved, original).left.filter((line) => !line.endsWith(' of the original'));
      assert.deepEqual(left, [], what);
      const same = e.blocks.value.map((b, i) => (b.source !== undefined && b === original.blocks[b.source] ? [b.source, i] : null));
      jobs.push([file, same.filter(Boolean), what]);
    }
    const start = Date.now(),
      only = Number(process.env.FF_SEED);
    // Every round runs, so one look shows all there is to mend.
    const wrong = [];
    const attempt = (seed) => round(seed).catch((error) => wrong.push([seed, error]));
    if (only) await attempt(only);
    else await Promise.all(Array.from({ length: LANES }, async (_, lane) => {
      for (let seed = lane + 1; seed <= ROUNDS; seed += LANES) await attempt(seed);
    }));
    if (wrong.length) {
      console.log(`${wrong.length} of ${ROUNDS} rounds went wrong: ${wrong.map(([seed]) => seed).join(' ')}`);
      for (const [, error] of wrong.slice(1, 6)) console.log(String(error.message).slice(0, 1200));
      throw wrong[0][1];
    }
    const list = join(home, 'random.json');
    writeFileSync(list, JSON.stringify([source, jobs]));
    const told = execFileSync('python3', [
      '-I',
      '-c',
      `import sys, json, zipfile, xml.etree.ElementTree as E
from functools import lru_cache
W = '{http://schemas.openxmlformats.org/wordprocessingml/2006/main}'
# The copies share large style and theme parts. Reuse a successful parse only for identical bytes.
@lru_cache(maxsize=32)
def valid_xml(data):
    E.fromstring(data)
def children(path):
    with zipfile.ZipFile(path) as z:
        assert z.testzip() is None
        for name in z.namelist():
            if name != 'word/document.xml' and name.endswith(('.xml', '.rels')): valid_xml(z.read(name))
        body = E.fromstring(z.read('word/document.xml')).find(W + 'body')
    skip = {W + 'sectPr', W + 'bookmarkStart', W + 'bookmarkEnd'}
    return [E.canonicalize(E.tostring(c)) for c in body if c.tag not in skip]
source, jobs = json.load(open(sys.argv[1]))
first = children(source)
from docx import Document
count = 0
for n, (path, same, what) in enumerate(jobs):
    now = children(path)
    for old, new in same:
        assert first[old] == now[new], (old, new, what)
        count += 1
    if n % 10 == 0: Document(path)
print(count)`,
      list,
    ]);
    console.log(`Random writing: ${jobs.length} documents, ${told.toString().trim()} untouched paragraphs, ${Date.now() - start} ms`);
  } finally {
    Object.assign(globalThis, had);
    await win.happyDOM.close();
    await vite.close();
  }
}
