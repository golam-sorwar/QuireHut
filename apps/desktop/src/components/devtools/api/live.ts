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
  /** What the inbox answered to a delivery, and what the signature of the delivery was worth. */
  status?: number;
  signature?: Verdict;
}
export const verdicts = {
  valid: 'Signature valid',
  wrong: 'Signature wrong',
  missing: 'No signature',
  old: 'Signature too old',
} as const;
export type Verdict = keyof typeof verdicts;
export const schemes = {
  hex: 'Code of the body',
  prefixed: 'sha256= and the code',
  timed: 't=time,v1=code',
} as const;
/** The secret stays in this view. It never reaches the project. */
export interface Signature {
  scheme: keyof typeof schemes;
  header: string;
  secret: string;
}
export interface InboxReply {
  status: number;
  body: string;
  /** Milliseconds to wait before the answer. */
  delay: number;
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
      protocol: 'ws' | 'sse' | 'graphql';
      url: string;
      environment: string;
      operation: string;
      headers: ApiField[];
      secrets: string[];
      protected: boolean;
      query?: string;
      variables?: string;
    }
  | { act: 'read'; operation: string; after: number }
  | { act: 'send'; operation: string; text: string }
  | { act: 'stop'; operation: string }
  | {
      act: 'inbox';
      operation: string;
      port: number;
      status: number;
      body: string;
      signature?: Signature;
      /** The answers after the first one. */
      replies?: InboxReply[];
    };

async function desktop<T>(ask: object): Promise<T> {
  if (!native) throw Error('Live connections require the desktop app.');
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<T>('api_live', { ask });
}
export const live = (ask: Action) => desktop<Snapshot>(ask);
/** The desktop signs with the same code that the inbox checks with. */
export const sign = async (signature: Signature, body: string, age = 0) =>
  (await desktop<{ value: string }>({ act: 'sign', signature, body, age })).value;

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
  if (message.status) item.status = message.status;
  if (message.signature && Object.hasOwn(verdicts, message.signature)) item.signature = message.signature;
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

const ownApp = 'http://127.0.0.1:8080';
/** Never forward a webhook automatically or reuse its headers. */
export function replay(message: LiveMessage, secrets: string[] = [], app = ownApp): ApiRequest | null {
  const { method, path, text } = safeMessage(message, secrets);
  // A remote message must never turn into a variable lookup in the editor.
  if (!method || !path || unsafePath(path) || path.includes('{{') || text.includes('{{')) return null;
  if (text === '*' || text === '[binary message]') return null;
  const request = blankRequest();
  request.name = 'Webhook · ' + method;
  request.address = app.trim().replace(/\/+$/, '') + path;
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

/** A request with the signature that a person's own program should accept or refuse. */
export interface WebhookTest {
  request: ApiRequest;
  /** The secret field of the request that holds the signature, and its value for this session. */
  header?: ApiField;
  value?: string;
}
/** One request for each thing that can be right or wrong with a signature. Nothing is sent. */
export async function webhookTests(
  message: LiveMessage,
  secrets: string[],
  app: string,
  signature: Signature,
  accepted: number,
  refused: number,
): Promise<WebhookTest[] | null> {
  const base = replay(message, secrets, app);
  if (!base) return null;
  const tests: WebhookTest[] = [];
  const add = (verdict: Verdict, value?: string) => {
    const expected = String(verdict === 'valid' ? accepted : refused);
    const request: ApiRequest = {
      ...base,
      name: 'Webhook · ' + verdicts[verdict],
      headers: [],
      checks: [{ kind: 'status', field: '', value: expected }],
    };
    if (value === undefined) return tests.push({ request });
    const header: ApiField = { kind: 'secret', name: signature.header.trim() };
    request.headers.push(header);
    return tests.push({ request, header, value });
  };
  add('valid', await sign(signature, base.body));
  // The code of another text looks right, but does not belong to this one.
  add('wrong', await sign(signature, base.body + ' '));
  add('missing');
  if (signature.scheme === 'timed') add('old', await sign(signature, base.body, 3600));
  return tests;
}
