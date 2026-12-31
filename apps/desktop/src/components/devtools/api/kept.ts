import { computed, ref } from 'vue';
import type { ApiAnswer } from '@/bindings/ApiAnswer';
import { MASKED_SECRET } from '@/lib/devtools';
import { compactJson, readJson } from '@/lib/exact_json';
import { clearedHistory } from '@/lib/store';
import type { Reply } from './checks';
import { coveredAnswer, privateValue } from './cover';
import { addressCredential, sensitive } from './request';
import { holdsSecret } from './spelling';

const cleared = ref(0);
/** Changes when the kept replies were deleted, in API Studio or with the whole history. */
export const deletions = computed(() => cleared.value + clearedHistory.value);
export const answersCleared = () => cleared.value++;

/** The text of a reply as the server wrote it, unless something in it has to be covered. */
export function keptBody(body: string, secrets: readonly string[]): string | undefined {
  const doc = /^\s*(?:[{["\d-]|true|false|null)/.test(body) ? readJson(body) : null;
  const covered = coveredAnswer(body, doc, secrets);
  // A text that can't be read in parts is covered as a whole, and that is not worth keeping.
  if (covered === MASKED_SECRET) return;
  const plain = doc?.ok ? compactJson(doc.root) : body.replace(/\r\n?/g, '\n');
  return covered === plain ? body : covered;
}

export function keptReply(
  reply: Reply,
  names: Pick<ApiAnswer, 'project' | 'request' | 'environment' | 'method'>,
  ignored: Iterable<string>,
  secrets: readonly string[],
): ApiAnswer | undefined {
  if (reply.more || reply.binary) return;
  const body = keptBody(reply.body, secrets);
  if (body === undefined) return;
  const open = ([name, value]: [string, string]) =>
    !sensitive(name) && !privateValue(value) && !addressCredential(value) && !holdsSecret(name + ' ' + value, secrets);
  return { ...names, status: reply.status, headers: reply.headers.filter(open), body, ignored: [...ignored] };
}
