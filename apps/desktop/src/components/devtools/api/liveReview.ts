import { bytes, limit, parse } from '@/lib/studio/document';
import { publicCheck } from './checks';
import { hiddenMessage, knownSecret, type LiveMessage } from './live';
import { atPath, checkField } from './response';

export const modes = { ws: 'WebSocket', sse: 'Event stream', graphql: 'GraphQL', inbox: 'Webhook inbox' } as const;
export const selectionLimit = 100;
export const messageChecks = {
  json: 'JSON with unique fields',
  exists: 'JSON field exists',
  equals: 'JSON field equals',
  contains: 'Text contains',
};
export type MessageCheck = keyof typeof messageChecks;

export function outcome(message: LiveMessage, check: MessageCheck, field: string, value: string) {
  const { text } = message;
  if (text === hiddenMessage || text === '[private message]' || text === '*') return 'Skipped: private';
  if (message.kind === 'binary' || text === '[binary message]') return 'Skipped: binary';
  if (check === 'contains') return text.includes(value) ? 'Passed' : 'Failed';
  try {
    const doc = parse(text);
    if (doc.repeated.length) return 'Failed: repeated field';
    if (check === 'json') return 'Passed';
    if (check === 'exists') return atPath(doc.root, field) ? 'Passed' : 'Failed: field missing';
    return checkField(doc.root, field, value) ? 'Passed' : 'Failed';
  } catch {
    return 'Failed: could not read JSON';
  }
}

/** Only fixed labels and desktop counters and times go into the report, never even the search or check arguments. */
export function reviewMessages(
  messages: readonly LiveMessage[],
  mode: keyof typeof modes,
  check: MessageCheck,
  field: string,
  value: string,
  secrets: string[],
) {
  if (!messages.length || messages.length > selectionLimit) return { problem: `Select 1 to ${selectionLimit} messages.` };
  if ((check === 'exists' || check === 'equals') && !field.trim()) return { problem: 'Enter a JSON field.' };
  if (check === 'contains' && !value) return { problem: 'Enter the text to find.' };
  if (!publicCheck(field, value, secrets) || knownSecret(field, secrets) || knownSecret(value, secrets))
    return { problem: 'Use short, non-secret check values.' };
  let remaining = limit;
  for (const message of messages) {
    remaining -= bytes(message.text);
    if (remaining < 0) return { problem: 'Select up to 2 MiB of message text to check.' };
  }
  let passed = 0,
    skipped = 0;
  const lines = messages.map((message) => {
    const result = outcome(message, check, field, value);
    if (result === 'Passed') passed++;
    if (result.startsWith('Skipped')) skipped++;
    const direction = message.kind === 'sent' ? 'Sent' : 'Received';
    return `- Message ${message.id} · ${direction} · ${new Date(message.at).toISOString()} · ${result}`;
  });
  const summary = `${passed} passed · ${messages.length - passed - skipped} failed · ${skipped} skipped`;
  const report = [
    `# ${modes[mode]} conversation`,
    '',
    `${messages.length} selected · ${messageChecks[check]}`,
    '',
    summary,
    '',
    'Message text, addresses and check values are omitted.',
    '',
    ...lines,
  ].join('\n');
  return { report };
}

/** Keep the existing JSONL fields and direction even for binary entries. Count escapes before joining the file. */
export function messageLines(messages: readonly LiveMessage[]) {
  let remaining = 8 * 1024 * 1024;
  const lines: string[] = [];
  for (const { id, kind, at, text, method, path, status, signature } of messages) {
    const line =
      JSON.stringify({ id, kind: kind === 'sent' ? 'sent' : 'received', at, text, method, path, status, signature }) + '\n';
    remaining -= bytes(line);
    if (remaining < 0) return;
    lines.push(line);
  }
  return lines.join('');
}
