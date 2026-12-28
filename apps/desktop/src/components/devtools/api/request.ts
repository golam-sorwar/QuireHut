import { readJson, type JsonNode } from '@/lib/exact_json';
import type { MockRoute } from '@/bindings/MockRoute';
import type { ApiSignIn } from '@/bindings/ApiSignIn';
import type { ApiCheck } from '@/bindings/ApiCheck';
import type { ApiProject } from '@/bindings/ApiProject';
import type { ApiEnvironment } from '@/bindings/ApiEnvironment';
import type { ApiRequest } from '@/bindings/ApiRequest';
import type { ApiField } from '@/bindings/ApiField';
import { fieldSteps } from './path';
import {
  asWritten,
  budget,
  createReader,
  faultTexts,
  holdsAny,
  pieces,
  secretForms,
  type Budget,
  type Filled,
  type Reader,
  type Secrets,
} from './variables';
import { isSecretEnvKey, isSecretHeaderName, isSecretQueryParam } from '@/lib/devtools';

export type { Secrets };

export const methods = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS'];
export const languages = ['cURL', 'JavaScript', 'PHP', 'Laravel', 'Python', 'Dart'] as const;
export type Language = (typeof languages)[number];
type Plain = Extract<ApiField, { kind: 'plain' }>;
type VisibleRequest = Omit<ApiRequest, 'headers' | 'query'> & { headers: Plain[]; query: Plain[] };

export function blankRequest(): ApiRequest {
  return {
    name: 'New request',
    method: 'GET',
    address: 'http://127.0.0.1:8080/',
    query: [],
    headers: [],
    format: 'text',
    body: '',
  };
}

export function blankProject(): ApiProject {
  return {
    name: 'Untitled',
    environments: [{ name: 'Local', variables: [] }],
    requests: [blankRequest()],
    samples: { seed: 1, tables: [] },
    routes: [],
  };
}

export function sensitive(name: string): boolean {
  return isSecretEnvKey(name) || isSecretQueryParam(name) || isSecretHeaderName(name) || /^authorization$/i.test(name.trim());
}

function persisted(field: ApiField): ApiField {
  const { name } = field;
  if (field.kind === 'secret' || (sensitive(name) && !template.test(field.value))) return { kind: 'secret', name };
  return { kind: 'plain', name, value: field.value };
}

export function storedRequest(request: ApiRequest): ApiRequest {
  return {
    ...request,
    fields: request.fields?.map(persisted),
    headers: request.headers.map(persisted),
    query: request.query.map(persisted),
  };
}

/** Copy only stored fields. Runtime substitutions and the secret map never belong to this object. */
export function serializable(project: ApiProject): ApiProject {
  return {
    name: project.name,
    format: project.format,
    folders: project.folders,
    checks: project.checks,
    groups: project.groups,
    environments: project.environments.map((e) => ({
      name: e.name,
      protected: e.protected,
      variables: e.variables.map(persisted),
    })),
    requests: project.requests.map(storedRequest),
    routes: project.routes.map((r) => ({ ...r, headers: r.headers.map(persisted) })),
    samples: project.samples,
  };
}

const template = /^\s*(?:(?:Bearer|Basic|Token|Api-?Key)\s+)?\{\{[^{}\r\n]+\}\}\s*$/i;
const auth = /^(?:bearer|basic|token|api-?key|digest|negotiate|hmac|oauth)\s+\S/i;

function literal(name: string, value: string) {
  return !!value && !template.test(value) && (sensitive(name) || auth.test(value.trim()));
}

// Keep every occurrence of a key. JSON.parse alone discards earlier duplicates.
function jsonCredential(node: JsonNode, hidden = false): boolean {
  switch (node.kind) {
    case 'object':
      return node.entries.some(([name, child]) => jsonCredential(child, hidden || sensitive(name)));
    case 'array':
      return node.items.some((child) => jsonCredential(child, hidden));
    case 'string':
      return !!node.value && !template.test(node.value) && (hidden || auth.test(node.value.trim()));
    case 'null':
      return false;
    default:
      return hidden;
  }
}

// A text body can be a pasted form, header or unfinished JSON. Inspect assignments
// even while the document is incomplete, without requiring the user to finish it.
function pasted(text: string): boolean {
  const raw = text.trim();
  if (!raw || template.test(raw)) return false;
  if (auth.test(raw)) return true;
  if (raw.startsWith('{') || raw.startsWith('[')) {
    const doc = readJson(raw);
    if (doc.ok) return jsonCredential(doc.root);
  }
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
    if (!sensitive(name)) continue;
    const rest = raw.slice(match.index! + match[0].length);
    if (
      rest &&
      !/^(?:null|""|''|["']?(?:(?:Bearer|Basic|Token|Api-?Key)\s+)?\{\{[^{}\r\n]+\}\}["']?)(?=\s*(?:$|[\r\n,}&;\]]))/i.test(rest)
    )
      return true;
  }
  return false;
}

function params(raw: string) {
  for (const [name, value] of new URLSearchParams(raw)) {
    if (literal(name, value)) return true;
  }
  return false;
}

export function pastedField(field: ApiField) {
  if (pasted(field.name)) return true;
  if (field.kind === 'secret' || template.test(field.value)) return false;
  return literal(field.name, field.value) || pasted(field.value);
}

export function addressCredential(address: string) {
  const [base = '', ...values] = address.split(/[?#]/);
  if (/\/\/[^/]*@/.test(base) || params(values.join('&'))) return true;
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

export function unsafeRoute(route: MockRoute) {
  return (
    addressCredential(route.path) ||
    pasted(route.body) ||
    route.when?.some(
      ({ field, equals }) => fieldSteps(field).some(sensitive) || pastedField({ kind: 'plain', name: field, value: equals }),
    ) ||
    route.headers.some((field) => field.kind === 'secret' || sensitive(field.name) || pastedField(field))
  );
}

/** The part of a request that holds a credential itself, or nothing. */
function credentialPart(request: ApiRequest): string {
  if (addressCredential(request.address)) return 'address';
  if (request.query.some(pastedField)) return 'query';
  if (request.headers.some(pastedField)) return 'headers';
  if (request.fields?.some(pastedField) || (request.format === 'form' ? params(request.body) : pasted(request.body)))
    return 'body';
  if (pasted(request.variables ?? '')) return 'GraphQL variables';
  return pasted(request.description ?? '') ? 'notes' : '';
}
/** Keep credentials in temporary fields even when pasted directly into a request. */
export const inlineCredential = (request: ApiRequest) => !!credentialPart(request);

/** Request settings win. An explicit “none” also stops inheritance. */
export function readyRequest(project: ApiProject, index: number): ApiRequest {
  const request = project.requests[index]!;
  if (request.signIn) return request;
  const path = project.folders?.[index] ?? [];
  let signIn: ApiSignIn | undefined;
  let depth = -1;
  for (const group of project.groups ?? []) {
    if (!group.signIn || group.path.length <= depth || !group.path.every((part, i) => path[i] === part)) continue;
    depth = group.path.length;
    signIn = group.signIn;
  }
  return signIn ? { ...request, signIn } : request;
}

function unsafeSignIn(signIn: ApiSignIn) {
  if (signIn.kind === 'none') return false;
  return (
    Object.values(signIn).some((s) => pasted(String(s))) ||
    addressCredential(signIn.tokenUrl ?? '') ||
    addressCredential(signIn.authorizeUrl ?? '')
  );
}
/** The parts of a request that differ between environments. The others need only one look. */
function changing(request: ApiRequest): ApiRequest {
  const uses = (text = '') => text.includes('{{');
  const list = (fields: ApiField[]) => fields.filter((f) => uses(f.name) || (f.kind === 'plain' && uses(f.value)));
  const body = uses(request.body) || uses(request.variables);
  return {
    ...request,
    address: uses(request.address) ? request.address : '',
    query: list(request.query),
    headers: list(request.headers),
    fields: request.fields && list(request.fields),
    body: body ? request.body : '',
    variables: body ? request.variables : undefined,
    description: undefined,
  };
}
/** Save and open cover every environment, including ones hidden in the editor. */
export function projectProblem(project: ApiProject, values: Secrets | readonly string[] = []): string {
  const { text = '', place = '' } = secretProblem(project, values) ?? {};
  return text && place ? text + ' Look at ' + place + '.' : text;
}
/**
 * What keeps a project from being saved or opened, and its place. A name can hold the secret, so a place is a number.
 * `values` are the secrets of this project, or every form of them when they belong to another one.
 */
export function secretProblem(
  project: ApiProject,
  values: Secrets | readonly string[] = [],
): { text: string; place: string; unread?: boolean } | undefined {
  const snapshot = serializable(project);
  const known = values instanceof Map ? secretForms(project.environments, values) : values;
  const unsafe = (value: unknown) => holdsAny(value, known);
  const move = 'Move passwords and tokens into a secret variable before saving.';
  const nth = (name: string, at: number) => (at < 0 ? '' : name + ' ' + (at + 1));
  if (known.length && unsafe(snapshot)) {
    const place =
      nth('request', snapshot.requests.findIndex(unsafe)) ||
      nth('environment', snapshot.environments.findIndex(unsafe)) ||
      nth('mock route', snapshot.routes.findIndex(unsafe));
    return { text: move, place };
  }
  const signs = (list: { signIn?: ApiSignIn }[]) => list.map((item) => item.signIn).filter((s) => s && s.kind !== 'none');
  const slots = new Set([...signs(project.requests), ...signs(project.groups ?? [])].map((s) => s!.slot.trim()).filter(Boolean));
  const unsafeSign = (item: { signIn?: ApiSignIn }) => !!item.signIn && unsafeSignIn(item.signIn);
  const sign =
    nth('request', project.requests.findIndex(unsafeSign)) ||
    nth('folder', project.groups?.findIndex(unsafeSign) ?? -1) ||
    nth(
      'environment',
      project.environments.findIndex((env) =>
        env.variables.some((f) => f.kind === 'plain' && !!f.value && slots.has(f.name.trim())),
      ),
    );
  if (sign) return { text: 'Use a secret variable for sign-in. Remove credentials from the server address.', place: sign };
  const unsafeCheck = ({ kind, field, value }: ApiCheck) =>
    [kind, field, value].some(pasted) ||
    (kind !== 'capture' && literal(fieldSteps(field).at(-1) ?? field, value)) ||
    (kind === 'capture' && (sensitive(value) || fieldSteps(field).some(sensitive)));
  const named =
    (pasted(project.name) && 'the project name') ||
    nth(
      'request',
      project.requests.findIndex(
        (r, i) => pasted(r.name) || project.folders?.[i]?.some(pasted) || project.checks?.[i]?.some(unsafeCheck),
      ),
    ) ||
    nth(
      'environment',
      project.environments.findIndex((e) => pasted(e.name)),
    ) ||
    nth('folder', project.groups?.findIndex((g) => g.path.some(pasted)) ?? -1);
  if (named) return { text: 'Remove secret values from names, folders and checks.', place: named };
  const route = project.routes.findIndex(unsafeRoute);
  if (route >= 0) return { text: 'Remove secrets from mock paths, headers and responses.', place: nth('mock route', route) };
  const environment = project.environments.findIndex((env) => env.variables.some(pastedField));
  if (environment >= 0) return { text: move, place: nth('environment', environment) };
  // A harmless looking variable can hold a password. All requests in all environments share one limit, because a small file
  // can ask for more text than there is time for. A password is never as long as the longest value here.
  const limit: Budget = { left: 64 << 20, longest: 65536 };
  // Reading the requests themselves is counted apart, so that a large but simple project is still read completely.
  let length = 64 << 20;
  const readers = project.environments
    .filter((env) => env.variables.some((field) => field.kind === 'plain'))
    .map((env) => createReader(env, new Map(), limit));
  for (const [i, request] of project.requests.entries()) {
    const part = credentialPart(request);
    if (part) return { text: move, place: nth('request', i) + ', ' + part };
    const open = changing(request);
    const size = JSON.stringify(open).length;
    if (!open.address && !open.body && !open.variables && ![open.query, open.headers, open.fields].some((l) => l?.length))
      continue;
    for (const reader of readers) {
      if (inlineCredential(complete(open, reader, true, limit))) return { text: move, place: nth('request', i) };
      length -= size;
      // What was not read could hold a password, so it is not saved as if it were checked.
      if (limit.over || length < 0)
        return {
          text: 'Use fewer or shorter variables, so that this project can be checked for passwords.',
          place: nth('request', i),
          unread: true,
        };
    }
  }
}

const namesIn = (text: string) => pieces(text).filter((_, i) => i % 2);
/**
 * The names between double braces in a request, each once and in the order they are written. The names inside the values of
 * `list` follow them.
 */
export function usedVariables(request: ApiRequest, list: readonly ApiField[] = []) {
  const { address, query, headers, body, fields, variables, format, signIn } = request;
  const texts = [address, body, format === 'graphql' ? (variables ?? '') : ''];
  for (const f of [...query, ...headers, ...(fields ?? [])]) texts.push(f.name, f.kind === 'plain' ? f.value : '');
  if (signIn && signIn.kind !== 'none') texts.push('{{' + signIn.slot + '}}');
  const names = new Set(texts.flatMap(namesIn));
  const values = new Map(list.map((f) => [f.name.trim(), f]));
  // A set also visits what is added while it is read, and each name only once.
  for (const name of names) {
    const field = values.get(name);
    if (field?.kind === 'plain' && !asWritten.has(field)) for (const inner of namesIn(field.value)) names.add(inner);
  }
  return [...names];
}

type Notes = { missing: Set<string>; problems: Set<string>; secrets: Set<string> };
/** A request with its variables filled in. In a preview the secrets keep their names. */
function complete(
  input: ApiRequest,
  reader: Reader,
  preview: boolean,
  limit: Budget,
  notes: Notes = { missing: new Set(), problems: new Set(), secrets: new Set() },
  values: Secrets = new Map(),
): VisibleRequest {
  const { missing, problems, secrets } = notes;
  function take({ text, shown, ...open }: Filled) {
    for (const name of open.missing) missing.add(name);
    for (const problem of faultTexts(open.problems)) problems.add(problem);
    return preview ? shown : text;
  }
  const expand = (source: string) => take(reader.fill(source, limit));
  /** The value of a secret that a request holds itself. */
  function own(field: ApiField) {
    const text = values.get(field);
    if (text) return take(reader.secret(field.name, text));
    missing.add(field.name);
    return '{{' + field.name + '}}';
  }
  function fields(list: ApiField[]): Plain[] {
    return list.map((f) => {
      const name = expand(f.name).trim();
      if (!name) problems.add('Give each field a name.');
      return { kind: 'plain', name, value: f.kind === 'secret' ? own(f) : expand(f.value) };
    });
  }
  const sign = input.signIn;
  const active = sign && ['bearer', 'basic', 'key'].includes(sign.kind);
  const headerName = sign?.kind === 'key' ? sign.header?.trim() || 'X-API-Key' : 'Authorization';
  const headers = fields(
    active ? input.headers.filter((f) => f.name.trim().toLowerCase() !== headerName.toLowerCase()) : input.headers,
  );
  if (active) {
    const name = sign.slot.trim(),
      hides = reader.isSecret(name);
    const placeholder = '{{' + name + '}}';
    if (!name || !/^[^{}\r\n]{1,128}$/.test(name)) problems.add('Choose a secret variable for sign-in.');
    if (hides === false) problems.add('Mark the sign-in variable as secret.');
    if (!hides) missing.add(name);
    const secret = hides ? take(reader.read(name)) : placeholder;
    let token = secret;
    if (sign.kind === 'basic') {
      if (!preview && secret !== placeholder) {
        const bytes = new TextEncoder().encode((sign.username ?? '') + ':' + secret);
        token = btoa(Array.from(bytes, (c) => String.fromCharCode(c)).join(''));
        secrets.add(token);
      }
      token = 'Basic ' + token;
    } else if (sign.kind === 'bearer') token = 'Bearer ' + token;
    if (!preview && secret !== placeholder) secrets.add(token);
    headers.push({ kind: 'plain', name: headerName, value: token });
  }
  const formFields = input.format === 'multipart' || input.format === 'form' ? fields(input.fields ?? []) : undefined;
  const rawBody = expand(input.body);
  const variablesText = input.format === 'graphql' ? expand(input.variables ?? '') : undefined;
  let body = rawBody;
  if (input.format === 'graphql') {
    const vars = variablesText?.trim();
    const parsed = vars ? readJson(vars) : undefined;
    if (!preview && parsed && (!parsed.ok || parsed.repeated.length || parsed.root.kind !== 'object') && !missing.size)
      problems.add('Enter GraphQL variables as one JSON object with unique names.');
    if (preview) body = '{"query":' + JSON.stringify(rawBody) + (vars ? ',"variables":' + vars : '') + '}';
  } else if (preview && input.format === 'form' && formFields?.length) {
    body = new URLSearchParams(formFields.map((f) => [f.name, f.value])).toString();
  }
  const defaultType: Record<string, string> = {
    json: 'application/json',
    graphql: 'application/json',
    xml: 'application/xml',
    form: 'application/x-www-form-urlencoded',
  };
  if (
    (body || formFields?.length) &&
    !['multipart', 'file'].includes(input.format) &&
    !headers.some((h) => h.name.toLowerCase() === 'content-type')
  ) {
    headers.push({ kind: 'plain', name: 'Content-Type', value: defaultType[input.format] ?? 'text/plain' });
  }
  return {
    ...input,
    address: expand(input.address.trim()),
    headers,
    query: fields(input.query),
    body,
    fields: formFields,
    variables: variablesText,
  };
}

export function prepare(
  input: ApiRequest,
  environment: ApiEnvironment,
  values: Secrets,
  reader: Reader = createReader(environment, values),
) {
  const missing = new Set<string>(),
    problems = new Set<string>(),
    secrets = new Set(reader.forms);
  if (reader.repeated) problems.add('Give each variable a different name.');
  const notes = { missing, problems, secrets };
  const request = complete(input, reader, false, budget(), notes, values),
    preview = complete(input, reader, true, budget(), notes, values);
  // The public expansion substitutes plain values but leaves marked secrets as
  // placeholders. A harmless-looking variable can be used as a password.
  const blocked = inlineCredential(input) || inlineCredential(preview) || !!(input.signIn && unsafeSignIn(input.signIn));
  if (blocked) {
    problems.add('Move passwords and tokens into a secret variable before sending, saving or copying.');
    missing.clear();
    preview.headers = [];
    preview.query = [];
    preview.address = '';
    preview.body = '';
    preview.fields = undefined;
    preview.variables = undefined;
    preview.signIn = undefined;
  }
  if (!methods.includes(request.method)) problems.add('Choose a request method.');
  if (!request.address) problems.add('Enter an address.');
  if (request.headers.some((h) => /[^\x21-\x7e]|[:]/.test(h.name) || /[\r\n\0]/.test(h.value)))
    problems.add('Check the header names and values.');
  if (
    (request.body || request.fields?.length || ['file', 'multipart'].includes(request.format)) &&
    ['HEAD', 'GET'].includes(request.method)
  )
    problems.add('Remove the body or choose a method that accepts one.');
  if (request.body && request.format === 'json' && !missing.size) {
    try {
      JSON.parse(request.body);
    } catch {
      problems.add('Check the JSON body.');
    }
  }
  return { request, preview, blocked, missing: [...missing], problems: [...problems], secrets: [...secrets] };
}

const shell = (v: string) => "'" + v.replaceAll("'", "'\\''") + "'";
const php = (v: string) => "'" + v.replaceAll('\\', '\\\\').replaceAll("'", "\\'") + "'";
const quote = (v: string) => JSON.stringify(v);
const dart = (v: string) => quote(v).replaceAll('$', '\\$');

/** Called only with the public preview. The application never executes these examples. */
export function snippets(r: VisibleRequest): Record<Language, string> {
  const query = new URLSearchParams(r.query.map((f) => [f.name, f.value])).toString();
  const base = r.address.split('#')[0] ?? '';
  const address = base + (query ? (base.includes('?') ? '&' : '?') + query : '');
  const headers = r.headers.map((f) => f.name + ': ' + f.value);
  const object = JSON.stringify(Object.fromEntries(r.headers.map((f) => [f.name, f.value])));
  const laravelHeaders = r.headers.map((f) => php(f.name) + ' => ' + php(f.value)).join(', ');
  return {
    cURL: [
      'curl --request ' + shell(r.method),
      '--url ' + shell(address),
      ...headers.map((h) => '--header ' + shell(h)),
      ...(r.body ? ['--data-raw ' + shell(r.body)] : []),
    ].join(' \\\n  '),
    JavaScript:
      'const response = await fetch(' +
      quote(address) +
      ', {\n  method: ' +
      quote(r.method) +
      ',\n  headers: ' +
      object +
      (r.body ? ',\n  body: ' + quote(r.body) : '') +
      '\n});\nconsole.log(await response.text());',
    PHP:
      '<?php\n$ch = curl_init(' +
      php(address) +
      ');\ncurl_setopt_array($ch, [\n    CURLOPT_RETURNTRANSFER => true,\n    CURLOPT_CUSTOMREQUEST => ' +
      php(r.method) +
      ',\n    CURLOPT_HTTPHEADER => [' +
      headers.map(php).join(', ') +
      '],' +
      (r.body ? '\n    CURLOPT_POSTFIELDS => ' + php(r.body) + ',' : '') +
      '\n]);\necho curl_exec($ch);',
    Laravel:
      'use Illuminate\\Support\\Facades\\Http;\n\n$response = Http::withHeaders([' +
      laravelHeaders +
      '])\n    ->send(' +
      php(r.method) +
      ', ' +
      php(address) +
      (r.body ? ", ['body' => " + php(r.body) + ']' : '') +
      ');\necho $response->body();',
    Python:
      'from urllib.request import Request, urlopen\n\nrequest = Request(\n    ' +
      quote(address) +
      ',\n    method=' +
      quote(r.method) +
      ',\n    headers=' +
      object +
      ',' +
      (r.body ? '\n    data=' + quote(r.body) + '.encode("utf-8"),' : '') +
      '\n)\nwith urlopen(request) as response:\n    print(response.read().decode("utf-8"))',
    Dart:
      "import 'dart:convert';\nimport 'dart:io';\n\nFuture<void> main() async {\n  final client = HttpClient();\n  try {\n    final request = await client.openUrl(" +
      dart(r.method) +
      ', Uri.parse(' +
      dart(address) +
      '));\n' +
      r.headers.map((h) => '    request.headers.add(' + dart(h.name) + ', ' + dart(h.value) + ');\n').join('') +
      (r.body ? '    request.add(utf8.encode(' + dart(r.body) + '));\n' : '') +
      '    final response = await request.close();\n    print(await response.transform(utf8.decoder).join());\n  } finally {\n    client.close();\n  }\n}',
  };
}
