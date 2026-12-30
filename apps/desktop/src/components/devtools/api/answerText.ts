import { compactJson, type JsonNode } from '@/lib/exact_json';
import type { readReply, Reply } from './checks';
import { coveredAnswer, coverNode } from './cover';

/** Longer answers go to a sheet or a file. A note is read by a person. */
const most = 100_000;
export const fitsNote = (reply: Reply | null | undefined) =>
  !!reply && !reply.more && !reply.binary && !!reply.body.trim() && reply.body.length <= most;

function write(node: JsonNode, room: string): string {
  const inner = room + '  ';
  const list = (open: string, items: string[], close: string) =>
    items.length ? open + '\n' + items.map((i) => inner + i).join(',\n') + '\n' + room + close : open + close;
  if (node.kind === 'object')
    return list(
      '{',
      node.entries.map(([name, value]) => JSON.stringify(name) + ': ' + write(value, inner)),
      '}',
    );
  if (node.kind === 'array')
    return list(
      '[',
      node.items.map((item) => write(item, inner)),
      ']',
    );
  return compactJson(node);
}
/**
 * An answer as text for a note or a document. These are plain files, so a value that is a secret here, or looks like
 * one, is covered.
 */
export function answerText(reply: Reply, doc: ReturnType<typeof readReply>, secrets: Iterable<string>) {
  const known = [...secrets];
  const text = doc?.ok ? write(coverNode(doc.root, known), '') : coveredAnswer(reply.body, doc, known).trimEnd();
  // The fence is longer than any inside, so nothing in the answer can end it and be read as a part of the note.
  const longest = Math.max(2, ...[...text.matchAll(/`+/g)].map((m) => m[0].length));
  const fence = '`'.repeat(longest + 1);
  return fence + (doc?.ok ? 'json' : '') + '\n' + text + '\n' + fence;
}
