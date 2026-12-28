import type { Block } from './review';
import type { Piece } from './runs';

export function allowedLink(raw: string): boolean {
  if (!raw || raw.length > 2048 || /[\\\s"<>\u0000-\u001f\u007f]/u.test(raw)) return false;
  try {
    const url = new URL(raw);
    if (url.username || url.password) return false;
    if (/^mailto:[^?#%@]+@[^?#%@]+$/.test(raw)) return true;
    const host = /^https?:\/\/([^/?#]+)/.exec(raw)?.[1];
    return !!host && !/[@%]/.test(host);
  } catch {
    return false;
  }
}
type Look = Pick<Piece, 'format' | 'link'>;
const inlineTags = new Set(
  'html body main section article aside div p blockquote pre h1 h2 h3 h4 h5 h6 ul ol li span font b strong i em u a s del big small code sub sup o:p'.split(
    ' ',
  ),
);
function appearance(parent: Look, element: Element, css: string): Look {
  const tag = element.localName;
  const format = { ...parent.format };
  let link = parent.link;
  if (tag === 'b' || tag === 'strong') format.bold = true;
  if (tag === 'i' || tag === 'em') format.italic = true;
  if (tag === 'u') format.underline = true;
  if (tag === 'a') {
    const address = element.getAttribute('href')?.trim() ?? '';
    link = allowedLink(address) ? address : undefined;
  }
  // Inspect three literal declarations only. CSS is never applied to a document.
  for (const entry of css.split(';')) {
    const i = entry.indexOf(':');
    if (i < 0) continue;
    const key = entry.slice(0, i).trim(),
      value = entry.slice(i + 1).trim();
    if (key === 'font-weight') {
      if (/^(bold|bolder|[6-9]00)$/.test(value)) format.bold = true;
      if (/^(normal|[1-5]00)$/.test(value)) delete format.bold;
    }
    if (key === 'font-style') {
      if (value === 'italic' || value === 'oblique') format.italic = true;
      if (value === 'normal') delete format.italic;
    }
    if (key === 'text-decoration' || key === 'text-decoration-line') {
      if (value.split(/\s+/).includes('underline')) format.underline = true;
      if (value === 'none') delete format.underline;
    }
  }
  const look: Look = {};
  if (Object.keys(format).length) look.format = format;
  if (link) look.link = link;
  return look;
}

/** Never insert clipboard nodes or use HTML as a second source of words. Match
 * styles to the plain clipboard text, including its original paragraph breaks. */
export function clipboardLooks(rows: Block[], html: string): Block[] {
  if (!html || html.length > 512 * 1024 || (html.match(/</g)?.length ?? 0) > 10000) return rows;
  const begin = '<!--StartFragment-->',
    end = '<!--EndFragment-->';
  const from = html.indexOf(begin),
    to = html.lastIndexOf(end);
  if (from >= 0 && to > from) html = html.slice(from + begin.length, to);
  // Template contents belong to an inert document. No resource URL, active
  // element, stylesheet, script or handler is adopted by the editor.
  const template = document.implementation.createHTMLDocument('').createElement('template');
  const spans: { through: number; look: Look }[] = [];
  let letters = '',
    budget = 10000;
  function walk(node: Node, look: Look, depth: number): boolean {
    if (--budget < 0 || depth > 48) return false;
    if (node.nodeType === Node.TEXT_NODE) {
      const text = (node.textContent ?? '').replace(/\s/g, '');
      if (text) {
        letters += text;
        spans.push({ through: letters.length, look });
      }
    } else if (node.nodeType === Node.ELEMENT_NODE) {
      const el = node as Element;
      if (!inlineTags.has(el.localName) || el.hasAttribute('hidden') || el.getAttribute('aria-hidden') === 'true') return true;
      const css = (el.getAttribute('style') ?? '').toLowerCase();
      if (/(?:display\s*:\s*none|visibility\s*:\s*hidden|mso-hide\s*:\s*all)/.test(css)) return true;
      const next = appearance(look, el, css);
      for (const child of el.childNodes) if (!walk(child, next, depth + 1)) return false;
    }
    return true;
  }
  try {
    template.innerHTML = html;
    for (const node of template.content.childNodes) if (!walk(node, {}, 0)) return rows;
  } catch {
    return rows;
  }
  if (!spans.some((s) => s.look.format || s.look.link) || letters !== rows.map((row) => row.text.replace(/\s/g, '')).join(''))
    return rows;

  const result: Block[] = [];
  let at = 0,
    index = 0,
    count = 0,
    links = 0;
  for (const row of rows) {
    const runs: Piece[] = [];
    const text = row.text;
    let pos = 0;
    while (pos < text.length) {
      const start = pos;
      while (pos < text.length && /\s/.test(text[pos]!)) pos++;
      if (pos > start) runs.push({ text: text.slice(start, pos) });
      if (pos === text.length) break;
      const span = spans[index];
      if (!span) return rows;
      const begin = pos;
      while (pos < text.length && at < span.through) {
        if (!/\s/.test(text[pos]!)) at++;
        pos++;
      }
      runs.push({ ...span.look, text: text.slice(begin, pos) });
      if (at === span.through) index++;
      links += span.look.link?.length ?? 0;
      if (++count > 4096 || links > 256 * 1024) return rows;
    }
    result.push(runs.some((r) => r.format || r.link) ? { ...row, runs } : row);
  }
  return result;
}
