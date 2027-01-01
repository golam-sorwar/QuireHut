import type { ApiField } from '@/bindings/ApiField';
import type { ApiRequest } from '@/bindings/ApiRequest';
import { readJson, type JsonNode } from '@/lib/exact_json';
import { privateFields, sensitive } from './cover';

export { sensitive };

export const template = /^\s*(?:(?:Bearer|Basic|Token|Api-?Key)\s+)?\{\{[^{}\r\n]+\}\}\s*$/i;
export const auth = /^(?:bearer|basic|token|api-?key|digest|negotiate|hmac|oauth)\s+\S/i;

/**
 * Whether a text holds a value in the form of a sign-in token: a signed one with its parts between dots, or any that
 * follows `bearer` and a comma, as a list of WebSocket protocols has it. The storage check has the same rule.
 */
export function holdsToken(text: string): boolean {
  // An encrypted token can have an empty second part and always has five.
  if (/(?:^|[^\w-])eyJ[\w-]{8,}\.(?:[\w-]+\.|\.[\w-]*\.[\w-]*\.)/.test(text)) return true;
  const opaque = (word: string) => /^[\w.~+/=-]{16,}$/.test(word) && /\d/.test(word) && /[a-z]/i.test(word);
  for (const [, list] of text.matchAll(/(?:^|[^\w-])bearer\s*,([^\r\n]*)/gi))
    if (list!.split(',').some((word) => opaque(word.trim()))) return true;
  return false;
}

// Forms and queries often repeat a name. Keep only the last name for this scan, never its value.
function repeatedNames() {
  let previous: string | undefined;
  let hidden = false;
  return (name: string) => {
    if (name !== previous) {
      previous = name;
      hidden = sensitive(name);
    }
    return hidden;
  };
}

function isLiteral(name: string, value: string, check: typeof sensitive) {
  return !!value && !template.test(value) && (check(name) || auth.test(value.trim()));
}
export function literal(name: string, value: string) {
  return isLiteral(name, value, sensitive);
}

// Keep every occurrence of a key. JSON.parse alone discards earlier duplicates.
export function jsonCredential(node: JsonNode, hidden = false): boolean {
  switch (node.kind) {
    case 'object':
      return node.entries.some(([name, child]) => privateFields(name) || jsonCredential(child, hidden || sensitive(name)));
    case 'array':
      return node.items.some((child) => jsonCredential(child, hidden));
    case 'string':
      return !!node.value && !template.test(node.value) && (hidden || auth.test(node.value.trim()) || privateFields(node.value));
    case 'null':
      return false;
    default:
      return hidden;
  }
}

/** Whether a text gives a value to a name that stands for a secret, such as `password=…` or `"token": …`. */
export function assigned(raw: string): boolean {
  if (privateFields(raw)) return true;
  const check = repeatedNames();
  const assignment = /(?:^|[\s{[,;&?])("(?:[^"\\]|\\.)*"|'[^'\r\n]*'|[\w.-]+)\s*[:=]\s*/g;
  for (const match of raw.matchAll(assignment)) {
    let name = match[1]!;
    if (name.startsWith('"')) {
      try {
        name = JSON.parse(name) as string;
      } catch {
        name = name.slice(1, -1);
      }
    } else if (name.startsWith("'")) name = name.slice(1, -1);
    if (!check(name)) continue;
    const rest = raw.slice(match.index! + match[0].length);
    if (
      rest &&
      !/^(?:null|""|''|["']?(?:(?:Bearer|Basic|Token|Api-?Key)\s+)?\{\{[^{}\r\n]+\}\}["']?)(?=\s*(?:$|[\r\n,}&;\]]))/i.test(rest)
    )
      return true;
  }
  return false;
}

// A text body can be a pasted form, header or unfinished JSON. Inspect assignments
// even while the document is incomplete, without requiring the user to finish it.
export function pasted(text: string): boolean {
  const raw = text.trim();
  if (!raw || template.test(raw)) return false;
  if (auth.test(raw)) return true;
  if (raw.startsWith('{') || raw.startsWith('[') || (raw.startsWith('"') && raw.endsWith('"'))) {
    const doc = readJson(raw);
    if (doc.ok) return jsonCredential(doc.root) || (doc.root.kind === 'string' && assigned(doc.root.value));
  }
  return assigned(raw);
}

// Only ordinary query filters have these exceptions. Headers, bodies, sign-in
// endpoints and callback parameters still use the full credential rules.
export function filterQuery({ address, query }: Pick<ApiRequest, 'address' | 'query'>) {
  if (!query.length && !address.includes('?')) return false;
  const sign =
    /auth|callback|sign[-_]?in|login|redirect|reset|verif|confirm|token|nonce|client[_-]?id|response[_-]?type|(?:^|[?&#/])code(?:=|$)/i;
  let decoded: string;
  try {
    decoded = decodeURIComponent(address);
  } catch {
    return false;
  }
  return !sign.test(decoded) && !decoded.includes('#') && !query.some((field) => sign.test(field.name));
}
export function ordinaryFilter(name: string, value?: string) {
  if (/^(?:(?:order|account|payment|shipment)[_-]?)?state$/i.test(name))
    return (
      value === undefined ||
      /^(?:open|closed|new|active|inactive|pending|draft|paid|unpaid|shipped|cancelled|completed|archived|all|[A-Z]{2})$/.test(
        value,
      )
    );
  if (/^status[_-]?code$/i.test(name)) return value === undefined || /^[1-5]\d\d$/.test(value);
  return /^(?:product|postal|zip|currency)[_-]?code$/i.test(name) && (value === undefined || /^[A-Z\d-]{1,12}$/.test(value));
}
export function queryCredential(field: ApiField, filters: boolean) {
  return !(filters && field.kind === 'plain' && ordinaryFilter(field.name, field.value)) && pastedField(field);
}

export function params(raw: string, filters = false) {
  if (privateFields(raw)) return true;
  const check = repeatedNames();
  // Decode consecutive, identical pairs in batches. Bound the repetition so a long run cannot exhaust the stack.
  const distinct = raw.replace(/(&[^&]*)(?:\1){1,256}(?=&|$)/g, '$1');
  for (const [name, value] of new URLSearchParams(distinct)) {
    if (privateFields(name) || privateFields(value)) return true;
    if (isLiteral(name, value, check) && !(filters && ordinaryFilter(name, value))) return true;
  }
  return false;
}

export function pastedField(field: ApiField) {
  if (pasted(field.name)) return true;
  if (field.kind === 'secret' || template.test(field.value)) return false;
  return literal(field.name, field.value) || pasted(field.value);
}

export function addressCredential(address: string, filters = false) {
  const [base = '', ...values] = address.split(/[?#]/);
  if (/\/\/[^/]*@/.test(base) || params(values.join('&'), filters)) return true;
  // A fixed route is also the text kept in the activity list. Distinguish an
  // actual credential from path parameters such as /token/:id and /token/{id}.
  let privateSegment = false;
  for (const raw of base.split('/')) {
    if (!raw) continue;
    let segment = raw;
    try {
      segment = decodeURIComponent(raw);
    } catch {
      // Check the literal segment if it isn't percent encoded.
    }
    const parameter = /^:[\w.-]+$|^\{[^{}]+\}$/.test(segment) || template.test(segment);
    if (!parameter && (privateSegment || pasted(segment))) return true;
    privateSegment = /^(?:(?:access|refresh|reset)[_-]?)?token$|^(?:api[_-]?key|password|passwd|secret|bearer|jwt)$/i.test(
      segment,
    );
  }
  return false;
}
