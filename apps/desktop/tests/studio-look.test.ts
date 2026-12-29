import { readdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const src = resolve(__dirname, '../src');
const folders = ['notes', 'words', 'spreadsheet', 'components/work', 'components/devtools/api'];
const views = ['NotesView', 'DocumentStudio', 'SpreadsheetStudio', 'QuickNoteWindow'].map((v) => `views/${v}.vue`);
const files = [
  ...views,
  ...folders.flatMap((f) =>
    (readdirSync(join(src, f), { recursive: true }) as string[]).filter((n) => n.endsWith('.vue')).map((n) => `${f}/${n}`),
  ),
  // The start picture is a drawing with places of its own.
].filter((f) => !f.endsWith('StudioScene.vue'));
const styles = files.map((f) => [f, readFileSync(join(src, f), 'utf8').match(/<style[^>]*>[\s\S]*$/)?.[0] ?? ''] as const);

/** One pixel and two are lines and corrections, not space. */
const steps = [0, 1, 2, 4, 8, 12, 16, 24, 32],
  sizes = [12, 13, 14, 16, 20, 28];
const others = (style: string, of: RegExp, allowed: number[], most = Infinity) =>
  [...style.matchAll(of)].flatMap((m) =>
    [...m[0].matchAll(/(?<![\d.])(\d+(?:\.\d+)?)px/g)].map((n) => Number(n[1])).filter((n) => n <= most && !allowed.includes(n)),
  );

describe('The four studios', () => {
  it('use the same few text sizes', () => {
    const odd = styles.flatMap(([file, style]) => others(style, /font-size:[^;]*;/g, sizes).map((n) => `${file}: ${n}`));
    expect(odd).toEqual([]);
  });
  it('use the same few spaces', () => {
    const space = /^\s*(?:(?:row-|column-)?gap|margin[a-z-]*|padding[a-z-]*):[^;]*;/gm;
    const odd = styles.flatMap(([file, style]) => others(style, space, steps, 32).map((n) => `${file}: ${n}`));
    expect(odd).toEqual([]);
  });
});
