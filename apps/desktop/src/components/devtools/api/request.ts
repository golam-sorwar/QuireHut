import { readJson, type JsonNode } from '@/lib/exact_json';
import type { MockRoute } from '@/bindings/MockRoute';
import type { ApiSignIn } from '@/bindings/ApiSignIn';
import type { ApiProject } from '@/bindings/ApiProject';
import type { ApiEnvironment } from '@/bindings/ApiEnvironment';
import type { ApiRequest } from '@/bindings/ApiRequest';
import type { ApiField } from '@/bindings/ApiField';
import { isSecretEnvKey, isSecretHeaderName, isSecretQueryParam } from '@/lib/devtools';

export type Secrets = Map<ApiField, string>;
export const methods = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS'];
export const languages = ['cURL', 'JavaScript', 'PHP', 'Laravel', 'Python', 'Dart'] as const;
export type Language = (typeof languages)[number];
type Plain = Extract<ApiField, { kind: 'plain' }>;
type VisibleRequest = Omit<ApiRequest, 'headers' | 'query'> & { headers: Plain[]; query: Plain[] };
const variable = /\{\{\s*([^{}\r\n]{1,128}?)\s*\}\}/g;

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
      ({ field, equals }) => field.split('.').some(sensitive) || pastedField({ kind: 'plain', name: field, value: equals }),
    ) ||
    route.headers.some((field) => field.kind === 'secret' || sensitive(field.name) || pastedField(field))
  );
}

/** Keep credentials in temporary fields even when pasted directly into a request. */
export function inlineCredential(request: ApiRequest): boolean {
  if (request.fields?.some(pastedField) || pasted(request.variables ?? '') || pasted(request.description ?? '')) return true;
  if (request.headers.some(pastedField) || request.query.some(pastedField) || addressCredential(request.address)) return true;
  if (request.format === 'form') return params(request.body);
  return pasted(request.body);
}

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
/** Save and open cover every environment, including ones hidden in the editor. */
export function projectProblem(project: ApiProject, values: Secrets = new Map()): string {
  const snapshot = serializable(project);
  const known = [...values.values()].filter(Boolean);
  function unsafe(value: unknown): boolean {
    if (typeof value === 'string') return known.some((v) => value === v || (v.length >= 4 && value.includes(v)));
    return !!value && typeof value === 'object' && Object.values(value).some(unsafe);
  }
  if (known.length && unsafe(snapshot)) return 'Move passwords and tokens into a secret variable before saving.';
  const signIn = [...project.requests, ...(project.groups ?? [])]
    .map((item) => item.signIn)
    .filter((s): s is ApiSignIn => !!s && s.kind !== 'none');
  const slots = new Set(signIn.map((s) => s.slot.trim()).filter(Boolean));
  if (
    signIn.some(unsafeSignIn) ||
    project.environments.some((env) => env.variables.some((f) => f.kind === 'plain' && !!f.value && slots.has(f.name.trim())))
  )
    return 'Use a secret variable for sign-in. Remove credentials from the server address.';
  const names = [
    project.name,
    ...project.requests.map((r) => r.name),
    ...project.environments.map((e) => e.name),
    ...(project.folders ?? []).flat(),
    ...(project.groups ?? []).flatMap((g) => g.path),
  ];
  if (
    names.some(pasted) ||
    (project.checks ?? [])
      .flat()
      .some(
        ({ kind, field, value }) =>
          [kind, field, value].some(pasted) ||
          (kind !== 'capture' && literal(field.split('.').at(-1) ?? field, value)) ||
          (kind === 'capture' && (sensitive(value) || field.split('.').some(sensitive))),
      )
  )
    return 'Remove secret values from names, folders and checks.';
  if (project.routes.some(unsafeRoute)) return 'Remove secrets from mock paths, headers and responses.';
  const variables = project.environments.filter((env) => env.variables.some((field) => field.kind === 'plain'));
  const check = (request: ApiRequest) =>
    inlineCredential(request) ||
    (JSON.stringify(request).includes('{{') && variables.some((env) => prepare(request, env, new Map()).blocked));
  if (project.environments.some((env) => env.variables.some(pastedField)) || project.requests.some(check))
    return 'Move passwords and tokens into a secret variable before saving.';
  return '';
}

export function prepare(input: ApiRequest, environment: ApiEnvironment, values: Secrets) {
  const missing = new Set<string>(),
    problems = new Set<string>(),
    secrets = new Set([...values.values()].filter(Boolean));
  const variables = new Map<string, ApiField>();
  for (const field of environment.variables) {
    const name = field.name.trim();
    if (!name) continue;
    if (variables.has(name)) problems.add('Give each variable a different name.');
    variables.set(name, field);
  }
  function resolve(preview: boolean): VisibleRequest {
    // Limit expansion even when a short project repeats one very large variable many times.
    let budget = 4 << 20;
    function value(field: ApiField | undefined, name: string) {
      const privateValue = field?.kind === 'secret';
      const text = privateValue ? values.get(field) : field?.value;
      if (!text) missing.add(name);
      if (!text || (privateValue && preview)) return '{{' + name + '}}';
      budget -= text.length;
      if (budget < 0) {
        problems.add('Use a smaller request.');
        return '';
      }
      return text;
    }
    const expand = (source: string) => source.replace(variable, (_, name: string) => value(variables.get(name), name));
    function fields(list: ApiField[]): Plain[] {
      return list.map((f) => {
        const name = expand(f.name).trim();
        if (!name) problems.add('Give each field a name.');
        const raw = f.kind === 'secret' ? value(f, f.name) : f.value;
        const substitute = f.kind === 'plain' || (!preview && !!values.get(f));
        return { kind: 'plain', name, value: substitute ? expand(raw) : raw };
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
        slot = variables.get(name);
      const placeholder = '{{' + name + '}}';
      if (!name || !/^[^{}\r\n]{1,128}$/.test(name)) problems.add('Choose a secret variable for sign-in.');
      if (slot?.kind === 'plain') problems.add('Mark the sign-in variable as secret.');
      const secret = value(slot?.kind === 'secret' ? slot : undefined, name);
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
  const request = resolve(false),
    preview = resolve(true);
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
