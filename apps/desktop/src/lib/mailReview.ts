import type { MailHeader } from '@/bindings/MailHeader';
import type { MailMessageDetail } from '@/bindings/MailMessageDetail';
import { MAX_EMAIL_HTML_SOURCE, normalizeContentId } from './emailSandbox';
import { mailTags } from './mailSupport';
import { entities } from './spam/html';
import { decode, toBytes } from './spam/message';
import { wordDiff, type DiffPart } from './writing';

/** Authentication-Results is supplied by the message, not by a trusted verifier. Keep conflicting reports. */
export function senderReports(headers: MailHeader[]) {
  const reports = new Map<string, Set<string>>();
  let signature = false;
  for (const { name, value } of headers) {
    const key = name.toLowerCase();
    if (key === 'dkim-signature') signature = true;
    if (key !== 'authentication-results' && key !== 'received-spf') continue;
    const fields = key === 'received-spf' ? [`spf=${value}`] : value.split(';').slice(1);
    for (const field of fields) {
      const result = /^\s*(spf|dkim|dmarc)\s*=\s*(pass|fail|softfail|neutral|none|policy|temperror|permerror)(?=\s|\(|$)/i.exec(
        field,
      );
      if (!result) continue;
      const method = result[1]!.toUpperCase();
      if (!reports.has(method)) reports.set(method, new Set());
      reports.get(method)!.add(result[2]!.toLowerCase());
    }
  }
  return [
    { method: 'SPF', about: 'Was the sending server allowed to send for the envelope domain?' },
    { method: 'DKIM', about: 'Did the signed parts match the domain’s signature?' },
    { method: 'DMARC', about: 'Did a passing SPF or DKIM domain align with the From address?' },
  ].map(({ method, about }) => ({
    method,
    about,
    result: [...(reports.get(method) ?? [])].join(', ') || (method === 'DKIM' && signature ? 'signature only' : 'not reported'),
  }));
}

function readEntities(text: string) {
  return text.includes('&') ? (decode(entities(toBytes(text)), 'utf-8') ?? text) : text;
}

/** Keep long matching introductions and footers out of the word comparison budget. */
function changedWords(plain: string, body: string): DiffPart[] {
  const left = plain.split(' ');
  const right = body.split(' ');
  let start = 0;
  while (left[start] !== undefined && left[start] === right[start]) start++;
  let end = 0;
  while (end < Math.min(left.length, right.length) - start && left.at(-end - 1) === right.at(-end - 1)) end++;
  // A word of context on each side also keeps both inputs non-empty for a pure insertion or deletion.
  start = Math.max(0, start - 1);
  end = Math.max(0, end - 1);
  const middle = (words: string[]) => words.slice(start, words.length - end).join(' ');
  const parts = wordDiff(middle(left), middle(right));
  if (start) parts.unshift({ kind: 'same', text: left.slice(0, start).join(' ') + ' ' });
  if (end) parts.push({ kind: 'same', text: ' ' + left.slice(-end).join(' ') });
  return parts;
}

interface Reference {
  line: number;
  image: boolean;
  address: string;
  incomplete: boolean;
}

function issue(ref: Reference, anchors: Set<string>, inside: Map<string, string>) {
  const { image, address, incomplete } = ref;
  if (incomplete) return image ? 'Image tag is incomplete' : 'Link tag is incomplete';
  if (!address) return image ? 'Missing image source' : 'Missing link address';
  if (!image && address.startsWith('#')) {
    try {
      if (address.length > 1 && anchors.has(decodeURIComponent(address.slice(1)))) return '';
    } catch {
      return 'Malformed anchor';
    }
    return 'Missing anchor';
  }
  if (/^cid:/i.test(address)) {
    const type = inside.get(normalizeContentId(address));
    if (!type) return image ? 'Missing embedded image' : 'Missing embedded file';
    return image && !/^image\//i.test(type) ? 'Embedded part is not labelled as an image' : '';
  }
  if (image && /^data:image\/[^,]+,.+/i.test(address)) return '';
  if (!image && /^(?:mailto|tel):\S/i.test(address)) return '';
  if (/^https?:\/\/[^/?#]/i.test(address) && !/[\s\\]/.test(address)) {
    try {
      if (new URL(address).hostname) return '';
    } catch {
      return 'Malformed web address';
    }
  }
  return image ? 'Relative, invalid or unsupported image source' : 'Relative, invalid or unsupported link';
}

/** Audit source text only. Keep forward references until all the in-message targets are known. */
export function reviewMail(detail: Pick<MailMessageDetail, 'html' | 'text' | 'validation' | 'attachments'>) {
  const html = detail.html.slice(0, MAX_EMAIL_HTML_SOURCE);
  const partial = html.length !== detail.html.length;
  const inside = new Map(
    detail.attachments.filter((a) => a.contentId).map((a) => [normalizeContentId(a.contentId), a.contentType]),
  );
  const anchors = new Set<string>();
  const refs: Reference[] = [];
  let line = 1,
    from = 0,
    links = 0,
    images = 0,
    incomplete = false;
  let openAnchor = false;
  const words: string[] = [];
  for (const tag of mailTags(html)) {
    const { name, at, end, given } = tag;
    words.push(readEntities(html.slice(from, at)));
    if (/^\/?(?:p|div|br|hr|li|t[hdr]|h[1-6]|section|blockquote|pre)$/.test(name)) words.push(' ');
    for (; from < at; from++) if (html[from] === '\n') line++;
    incomplete ||= tag.incomplete || (name === 'a' && openAnchor);
    if (name === 'a' || name === '/a') openAnchor = name === 'a';
    if (given.get('id')) anchors.add(readEntities(given.get('id')!));
    if (name === 'a' && given.get('name')) anchors.add(readEntities(given.get('name')!));
    const image = name === 'img';
    const anchorOnly = name === 'a' && !given.has('href') && (given.get('id') || given.get('name'));
    if (image || (name === 'a' && !anchorOnly) || name === 'area') {
      if (image) images++;
      else links++;
      if (refs.length < 500) {
        const address = readEntities(given.get(image ? 'src' : 'href') ?? '').trim();
        refs.push({ line, image, address, incomplete: tag.incomplete });
      }
    }
    for (; from < end; from++) if (html[from] === '\n') line++;
  }
  words.push(readEntities(html.slice(from)));
  const issues = refs.flatMap((ref) => {
    const reason = issue(ref, anchors, inside);
    return reason ? [{ line: ref.line, reason, address: ref.address.slice(0, 160) }] : [];
  });
  const normal = (s: string) => s.replace(/\s+/g, ' ').trim();
  const plain = normal(detail.text.slice(0, MAX_EMAIL_HTML_SOURCE));
  const body = normal(words.join(''));
  let summary = '';
  if (detail.validation.some((v) => v.code === 'missing-plain-text')) summary = 'No plain-text alternative to compare.';
  else if (partial || detail.text.length > MAX_EMAIL_HTML_SOURCE) summary = 'Too long to compare. See Text and Source.';
  else if (!html.trim()) summary = 'No HTML part to compare.';
  else if (!plain) summary = 'No plain-text alternative to compare.';
  else if (!body) summary = 'No words found in the HTML.';
  else if (plain === body) summary = 'The extracted words match.';
  return {
    summary,
    diff: summary ? [] : changedWords(plain, body),
    partial,
    incomplete: incomplete || openAnchor,
    links,
    images,
    limited: links + images > refs.length,
    issues,
  };
}
