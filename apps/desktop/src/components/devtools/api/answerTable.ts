import { isSecretEnvValue } from '@/lib/devtools';
import { compactJson, type JsonNode } from '@/lib/exact_json';
import { bytes, limit } from '@/lib/studio/document';
import { readReply, type Reply } from './checks';
import { sensitive } from './request';
import { asTable } from './response';
import type { RunResult } from './runner';
import { holdsSecret } from './variables';

// A separate in-memory view of ordinary JSON, never part of a run report.
// Accept the entire set in row order or offer only the report.
export function answerTable() {
  function safe(node: JsonNode, secrets: readonly string[]): boolean {
    const known = (text: string) => holdsSecret(text, secrets);
    if (node.kind === 'object')
      return node.entries.every(
        ([name, value]) => !sensitive(name) && !isSecretEnvValue(name) && !known(name) && safe(value, secrets),
      );
    if (node.kind === 'array') return node.items.every((item) => safe(item, secrets));
    if (node.kind === 'string') return !known(node.value) && !isSecretEnvValue(node.value);
    return !known(compactJson(node));
  }
  const records = new Map<RunResult, JsonNode>();
  let total = 0,
    available = true;
  /** `secrets` is every form of the secrets in the row of this answer. */
  function collect(row: RunResult, reply: Reply | undefined, secrets: readonly string[]) {
    if (!available) return;
    if (reply && !reply.more && !reply.binary && (total += bytes(reply.body)) <= limit) {
      const doc = readReply(reply);
      if (doc && !doc.repeated.length && doc.root.kind === 'object' && safe(doc.root, secrets)) {
        records.set(row, doc.root);
        return;
      }
    }
    available = false;
    records.clear();
  }
  function finish(rows: RunResult[]) {
    if (!available || !rows.length || rows.length !== records.size) return null;
    return asTable({ ok: true, repeated: [], tokens: [], root: { kind: 'array', items: rows.map((r) => records.get(r)!) } });
  }
  return { collect, finish };
}
