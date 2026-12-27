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
  if (field.kind === 'secret' || (sensitive(name) && !field.value.match(variable))) return { kind: 'secret', name };
  return { kind: 'plain', name, value: field.value };
}

/** Copy only stored fields. Runtime substitutions and the secret map never belong to this object. */
export function serializable(project: ApiProject): ApiProject {
  return {
    name: project.name,
    environments: project.environments.map((e) => ({ name: e.name, variables: e.variables.map(persisted) })),
    requests: project.requests.map((r) => ({ ...r, headers: r.headers.map(persisted), query: r.query.map(persisted) })),
    routes: project.routes.map((r) => ({ ...r, headers: r.headers.map(persisted) })),
    samples: project.samples,
  };
}

/** Keep credentials in temporary fields even when pasted directly into a URL or request body. */
export function inlineCredential(request: ApiRequest): boolean {
  const unsafe = (name: string, text: unknown) =>
    sensitive(name) &&
    text != null &&
    text !== '' &&
    !(typeof text === 'string' && /^\s*(?:(?:Bearer|Basic)\s+)?\{\{[^{}\r\n]+\}\}\s*$/i.test(text));
  function params(raw: string) {
    for (const [name, value] of new URLSearchParams(raw)) {
      if (unsafe(name, value)) return true;
    }
    return false;
  }
  const [base = '', query = ''] = request.address.split('#')[0]!.split('?', 2);
  if (/\/\/[^/]*@/.test(base) || params(query)) return true;
  if (request.format === 'form') return params(request.body);
  if (request.format !== 'json' || !request.body.trim()) return false;
  let found = false;
  try {
    JSON.parse(request.body, (name, text: unknown) => {
      if (unsafe(name, text)) found = true;
      return text;
    });
  } catch {
    // Incomplete JSON is checked separately while the user is typing.
  }
  return found;
}

export function prepare(input: ApiRequest, environment: ApiEnvironment, values: Secrets) {
  const missing = new Set<string>(),
    problems = new Set<string>(),
    secrets = new Set<string>();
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
      if (privateValue && text) secrets.add(text);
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
    const headers = fields(input.headers);
    const body = expand(input.body);
    if (body && !headers.some((h) => h.name.toLowerCase() === 'content-type')) {
      const type =
        input.format === 'json'
          ? 'application/json'
          : input.format === 'form'
            ? 'application/x-www-form-urlencoded'
            : 'text/plain';
      headers.push({ kind: 'plain', name: 'Content-Type', value: type });
    }
    return { ...input, address: expand(input.address.trim()), headers, query: fields(input.query), body };
  }
  const request = resolve(false),
    preview = resolve(true);
  if (inlineCredential(input)) {
    problems.add('Move passwords and tokens into a secret variable before sending, saving or copying.');
    preview.address = '';
    preview.body = '';
  }
  if (!methods.includes(request.method)) problems.add('Choose a request method.');
  if (!request.address) problems.add('Enter an address.');
  if (request.headers.some((h) => /[^\x21-\x7e]|[:]/.test(h.name) || /[\r\n\0]/.test(h.value)))
    problems.add('Check the header names and values.');
  if (request.body && ['HEAD', 'GET'].includes(request.method))
    problems.add('Remove the body or choose a method that accepts one.');
  if (request.body && request.format === 'json' && !missing.size) {
    try {
      JSON.parse(request.body);
    } catch {
      problems.add('Check the JSON body.');
    }
  }
  return { request, preview, missing: [...missing], problems: [...problems], secrets: [...secrets] };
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
