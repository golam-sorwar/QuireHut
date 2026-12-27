import { isSecretEnvValue } from '@/lib/devtools';
import { compactJson, type JsonNode } from '@/lib/exact_json';
import { bytes, limit } from '@/lib/studio/document';
import { readReply, type Reply } from './checks';
import { sensitive, type Secrets } from './request';
import { asTable } from './response';
import type { RunResult } from './runner';

// A separate in-memory view of ordinary JSON, never part of a run report.
// Accept the entire set in row order or offer only the report.
export function answerTable(secrets: Secrets) {
  const values = [...secrets.values()].filter(Boolean);
  const known = (s: string) => values.some((v) => s === v || (v.length >= 4 && s.includes(v)));
  function safe(node: JsonNode): boolean {
    if (node.kind === 'object')
      return node.entries.every(([name, value]) => !sensitive(name) && !isSecretEnvValue(name) && !known(name) && safe(value));
    if (node.kind === 'array') return node.items.every(safe);
    if (node.kind === 'string') return !known(node.value) && !isSecretEnvValue(node.value);
    return !known(compactJson(node));
  }
  const records = new Map<RunResult, JsonNode>();
  let total = 0,
    available = true;
  function collect(row: RunResult, reply?: Reply) {
    if (!available) return;
    if (reply && !reply.more && !reply.binary && (total += bytes(reply.body)) <= limit) {
      const doc = readReply(reply);
      if (doc && !doc.repeated.length && doc.root.kind === 'object' && safe(doc.root)) {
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
