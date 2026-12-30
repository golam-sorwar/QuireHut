import type { ApiField } from '@/bindings/ApiField';
import type { ApiRequest } from '@/bindings/ApiRequest';
import { native } from '@/lib/bridge';
import { isSecretEnvValue, MASKED_SECRET } from '@/lib/devtools';
import { readJson } from '@/lib/exact_json';
import { coveredAnswer } from './cover';
import { jsonCredential, pasted } from './credentials';
import { addressCredential, blankRequest, methods } from './request';
import { holdsSecret } from './spelling';

export interface LiveMessage {
  id: number;
  kind: string;
  at: number;
  text: string;
  method?: string;
  path?: string;
}
export interface Snapshot {
  connected: boolean;
  port?: number | null;
  inboxToken?: string;
  latest?: number;
  messages: LiveMessage[];
  error?: string | null;
}
type Action =
  | {
      act: 'connect';
      protocol: 'ws' | 'sse';
      url: string;
      environment: string;
      operation: string;
      headers: ApiField[];
      secrets: string[];
      protected: boolean;
    }
  | { act: 'read'; operation: string; after: number }
  | { act: 'send'; operation: string; text: string }
  | { act: 'stop'; operation: string }
  | { act: 'inbox'; operation: string; port: number; status: number; body: string };

export async function live(ask: Action): Promise<Snapshot> {
  if (!native) throw Error('Live connections require the desktop app.');
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<Snapshot>('api_live', { ask });
}

export function knownSecret(text: string, secrets: string[]) {
  return secrets.some((s) => s && text.includes(s)) || holdsSecret(text, secrets);
}

export function privateMessage(text: string, secrets: string[]) {
  if (knownSecret(text, secrets) || isSecretEnvValue(text)) return true;
  if (text === '[binary message]') return false;
  const doc = /^\s*[{["]/.test(text) ? readJson(text) : null;
  // Use the answer rules to detect protected fields and columns, not to rewrite a replay.
  return coveredAnswer(text, doc, secrets).includes(MASKED_SECRET) || (doc?.ok ? jsonCredential(doc.root) : pasted(text));
}
function unsafePath(path: string) {
  return !path.startsWith('/') || path.startsWith('//') || /[\\\s#]/.test(path) || addressCredential(path);
}

export const hiddenMessage = 'Message hidden for privacy.';

/** Omit a whole sensitive message rather than guessing which fragments to keep. */
export function safeMessage(message: LiveMessage, secrets: string[]): LiveMessage {
  const { id, kind, at, method, path, text } = message;
  const item: LiveMessage = { id, kind: kind === 'sent' || kind === 'binary' ? kind : 'received', at, text };
  if (
    text.length > 1024 * 1024 ||
    text === '[private message]' ||
    text === hiddenMessage ||
    privateMessage(text, secrets) ||
    (path &&
      (unsafePath(path) || knownSecret(path, secrets) || path.split('/').some((segment) => privateMessage(segment, secrets))))
  ) {
    item.text = hiddenMessage;
    return item;
  }
  if (kind === 'binary') {
    if (!/^\d{1,7} binary bytes$/.test(text)) item.text = '[binary message]';
    return item;
  }
  if (method && methods.includes(method) && path) {
    item.method = method;
    item.path = path;
  }
  return item;
}

/** Never forward a webhook automatically or reuse its headers. */
export function replay(message: LiveMessage, secrets: string[] = []): ApiRequest | null {
  const { method, path, text } = safeMessage(message, secrets);
  // A remote message must never turn into a variable lookup in the editor.
  if (!method || !path || unsafePath(path) || path.includes('{{') || text.includes('{{')) return null;
  if (text === '*' || text === '[binary message]') return null;
  const request = blankRequest();
  request.name = 'Webhook · ' + method;
  request.address = 'http://127.0.0.1:8080' + path;
  request.method = method;
  request.body = ['GET', 'HEAD'].includes(method) ? '' : text;
  if (/^[{[]/.test(request.body.trim())) {
    try {
      JSON.parse(request.body);
      request.format = 'json';
    } catch {
      /* Keep unstructured messages as text. */
    }
  }
  return request;
}
