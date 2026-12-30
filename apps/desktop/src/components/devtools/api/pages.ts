import type { JsonNode, JsonRead } from '@/lib/exact_json';
import { readReply, type Reply } from './checks';
import { tableColumns } from './response';

/** How many pages one collection may follow, so a long list cannot run for ever. */
export const pageCap = 50;
/** The rows one collected table may hold, in the order of the answer table itself. */
export const rowCap = 100000;

/** A next-page address a person could have chosen: a plain http or https address, without a sign-in. */
function safe(link: string): string | null {
  if (!/^https?:\/\//i.test(link) || link.length > 2048 || /[\s\\{}]/.test(link)) return null;
  try {
    const url = new URL(link);
    return url.username || url.password ? null : link;
  } catch {
    return null;
  }
}

/** RFC 8288: the part of a Link header whose rel is next. */
function linked(header: string): string | null {
  for (const part of header.split(',')) {
    const piece = part.trim();
    if (!piece.startsWith('<')) continue;
    const at = piece.indexOf('>');
    if (at < 2) continue;
    if (/(?:^|[;\s])rel\s*=\s*(?:"next"|'next'|next(?![\w-]))/i.test(piece.slice(at + 1))) return piece.slice(1, at);
  }
  return null;
}

/** The address of the next page that a reply links to, from its Link header or its own next field. */
export function nextPage(reply: Reply): string | null {
  const header = reply.headers?.find(([name]) => name.toLowerCase() === 'link')?.[1];
  if (header) {
    const link = linked(header);
    if (link) return safe(link);
  }
  // Some servers name the next page in the body instead. Only an entire address counts.
  const doc = readReply(reply);
  const at =
    doc?.ok && !doc.repeated.length && doc.root.kind === 'object'
      ? doc.root.entries.find(([name]) => name.toLowerCase() === 'next')?.[1]
      : undefined;
  return at?.kind === 'string' ? safe(at.value) : null;
}

/** The rows of every page as one JSON list, or null when they are too many for one table. */
export function combinedPages(items: JsonNode[]): JsonRead | null {
  if (!items.length) return null;
  const whole: JsonRead = { ok: true, root: { kind: 'array', items }, tokens: [], repeated: [] };
  return tableColumns(whole) ? whole : null;
}
