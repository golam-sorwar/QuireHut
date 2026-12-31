import type { ApiCheck } from '@/bindings/ApiCheck';
import type { ApiConversation } from '@/bindings/ApiConversation';
import type { ApiConversationKind } from '@/bindings/ApiConversationKind';
import type { ApiField } from '@/bindings/ApiField';
import type { ApiProject } from '@/bindings/ApiProject';
import { bytes, defaults } from '@/lib/studio/document';
import { compare } from '@/lib/studio/transform';
import { hiddenMessage, type LiveMessage } from './live';
import { messageChecks, outcome, type MessageCheck } from './liveReview';
import { blankProject, namesSecret, secretProblem } from './request';

/** A saved conversation is part of the project file, which has a limit of its own. */
export const mostMessages = 100,
  mostConversations = 50;
const mostText = 256 * 1024;

type Opening = { address: string; headers: ApiField[]; query: string; variables: string };

/** Whether a message can be written to a file. */
export const keepable = ({ kind, text }: LiveMessage) =>
  kind !== 'binary' && !['[binary message]', '[private message]', hiddenMessage, '*'].includes(text) && !namesSecret(text);

/** What a project keeps of a conversation. `left` counts the messages that can't be part of a file. */
export function savedConversation(
  name: string,
  kind: ApiConversationKind,
  { address, headers, query, variables }: Opening,
  all: readonly LiveMessage[],
  checks: readonly ApiCheck[],
) {
  // Only a WebSocket is talked to. The subscription itself is kept as the query.
  const wanted = all.filter((m) => kind === 'ws' || m.kind !== 'sent');
  const messages: ApiConversation['messages'] = [];
  let room = mostText;
  for (const message of wanted) {
    if (!keepable(message) || messages.length >= mostMessages) continue;
    const size = bytes(message.text);
    // The order must stay whole, so nothing after a message that is too long is kept either.
    if (size > room) break;
    room -= size;
    messages.push({ sent: message.kind === 'sent', text: message.text });
  }
  const conversation: ApiConversation = {
    name,
    kind,
    address,
    // A secret field has only its name.
    headers: headers.map((field) => (field.kind === 'secret' ? { kind: 'secret', name: field.name } : { ...field })),
    ...(kind === 'graphql' ? { query, variables } : {}),
    messages,
    checks: checks.map((check) => ({ ...check })),
  };
  return { conversation, left: wanted.length - messages.length };
}

/** Why a conversation can't be kept, or nothing. */
export function conversationProblem(project: ApiProject, conversation: ApiConversation, known: readonly string[]) {
  const found = secretProblem({ ...blankProject(), environments: project.environments, conversations: [conversation] }, known);
  return found && (found.place.startsWith('conversation') ? 'Remove secret values before saving this conversation.' : found.text);
}

export type Finding = { state: 'same' | 'different' | 'missing' | 'passed' | 'failed'; label: string };

function same(before: string, after: string) {
  if (before === after) return true;
  try {
    return !compare(before, after, defaults).diffs.length;
  } catch {
    return false;
  }
}
/** Compares the replies in their order with the saved ones. A check passes when one of the replies fits it. */
export function reviewConversation(saved: ApiConversation, all: readonly LiveMessage[]): Finding[] {
  // A private or binary reply was not saved, so it has no place in this order either.
  const received = all.filter((m) => m.kind !== 'sent' && keepable(m));
  const replies = saved.messages
    .filter((m) => !m.sent)
    .map(({ text }, i): Finding => {
      const reply = received[i];
      const state = !reply ? 'missing' : same(text, reply.text) ? 'same' : 'different';
      return { state, label: 'Reply ' + (i + 1) };
    });
  const checks = saved.checks.map(({ kind, field, value }, i): Finding => {
    const known = Object.hasOwn(messageChecks, kind);
    const passed = known && received.some((m) => outcome(m, kind as MessageCheck, field, value) === 'Passed');
    return {
      state: passed ? 'passed' : 'failed',
      label: `Check ${i + 1} · ${known ? messageChecks[kind as MessageCheck] : 'Unknown check'}`,
    };
  });
  return [...replies, ...checks];
}
export const findingWords: Record<Finding['state'], string> = {
  same: 'Same as saved',
  different: 'Different from saved',
  missing: 'Did not arrive',
  passed: 'Passed',
  failed: 'Failed',
};
