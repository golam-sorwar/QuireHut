import { isSecretEnvValue, maskLogLine, MASKED_SECRET } from '@/lib/devtools';
import type { JsonNode } from '@/lib/exact_json';
import type { readReply, Reply } from './checks';
import { sensitive } from './request';

/** Longer answers go to a sheet or a file. A note is read by a person. */
const most = 100_000;
export const fitsNote = (reply: Reply | null | undefined) =>
  !!reply && !reply.more && !reply.binary && !!reply.body.trim() && reply.body.length <= most;

/**
 * An answer as text for a note or a document. These are plain files, so a value that is a secret here, or looks like
 * one, is covered.
 */
export function answerText(reply: Reply, doc: ReturnType<typeof readReply>, secrets: Iterable<string>) {
  const known = [...secrets].filter((s) => s.length > 3).sort((a, b) => b.length - a.length);
  const covered = (text: string) => known.reduce((all, s) => all.split(s).join(MASKED_SECRET), text);
  const string = (text: string) => JSON.stringify(isSecretEnvValue(text) ? MASKED_SECRET : covered(text));
  function write(node: JsonNode, room: string): string {
    const inner = room + '  ';
    const list = (open: string, items: string[], close: string) =>
      items.length ? open + '\n' + items.map((i) => inner + i).join(',\n') + '\n' + room + close : open + close;
    if (node.kind === 'object')
      return list(
        '{',
        node.entries.map(
          ([name, value]) =>
            JSON.stringify(covered(name)) +
            ': ' +
            (sensitive(name) && value.kind !== 'null' ? JSON.stringify(MASKED_SECRET) : write(value, inner)),
        ),
        '}',
      );
    if (node.kind === 'array')
      return list(
        '[',
        node.items.map((item) => write(item, inner)),
        ']',
      );
    if (node.kind === 'string') return string(node.value);
    if (node.kind === 'number') return known.includes(node.text) ? JSON.stringify(MASKED_SECRET) : node.text;
    return node.kind === 'null' ? 'null' : String(node.value);
  }
  const text = doc?.ok
    ? write(doc.root, '')
    : reply.body
        .split(/\r\n?|\n/)
        .map((line) => covered(maskLogLine(line)))
        .join('\n')
        .trimEnd();
  // The fence is longer than any inside, so nothing in the answer can end it and be read as a part of the note.
  const longest = Math.max(2, ...[...text.matchAll(/`+/g)].map((m) => m[0].length));
  const fence = '`'.repeat(longest + 1);
  return fence + (doc?.ok ? 'json' : '') + '\n' + text + '\n' + fence;
}
