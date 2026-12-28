import type { ApiField } from '@/bindings/ApiField';
import type { ApiProject } from '@/bindings/ApiProject';
import type { ApiRequest } from '@/bindings/ApiRequest';
import { readJson } from '@/lib/exact_json';
import { methods, projectProblem, prepare, readyRequest, snippets } from './request';

/** This is the entire import response. Raw file data stays in the worker. */
export type Collection = { project: ApiProject; skippedScripts: number; omitted: number; warnings: string[]; skipped?: string[] };
export const formats = {
  Postman: '.postman_collection.json',
  OpenAPI: '.openapi.json',
  Markdown: '.md',
  HTML: '.html',
  PDF: '.pdf',
  cURL: '.txt',
};
export type Format = keyof typeof formats;
const escapeText = (s: string) =>
  s.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');
const heading = (s: string) => escapeText(s.replace(/[\r\n]/g, ' ')).replace(/([\\[\]!*#_~()])/g, '\\$1');
const publicFields = (list: ApiField[]) =>
  list.map((f) => ({ key: f.name, value: f.kind === 'plain' ? f.value : '{{' + f.name + '}}' }));
const json = (data: unknown) => JSON.stringify(data, null, 2);
type ObjectData = Record<string, unknown>;

function postmanBody(r: ApiRequest) {
  if (r.format === 'graphql') return { mode: 'graphql', graphql: { query: r.body, variables: r.variables ?? '' } };
  if ((r.format === 'form' || r.format === 'multipart') && r.fields?.length) {
    const mode = r.format === 'form' ? 'urlencoded' : 'formdata';
    return { mode, [mode]: publicFields(r.fields) };
  }
  if (r.body)
    return { mode: 'raw', raw: r.body, options: { raw: { language: ['json', 'xml'].includes(r.format) ? r.format : 'text' } } };
}

function apiBody(r: ApiRequest) {
  if (!r.body && !r.fields?.length) return;
  const types: Record<string, string> = {
    json: 'application/json',
    graphql: 'application/json',
    form: 'application/x-www-form-urlencoded',
    multipart: 'multipart/form-data',
    xml: 'application/xml',
  };
  const mime = types[r.format] ?? 'text/plain';
  let example: unknown = r.body;
  if (r.fields?.length) example = Object.fromEntries(publicFields(r.fields).map((f) => [f.key, f.value]));
  else if (r.format === 'json') {
    const doc = readJson(r.body);
    // Preserve unquoted variable templates or large integer literals exactly.
    if (doc.ok && !doc.repeated.length && JSON.stringify(JSON.parse(r.body)) === r.body) example = JSON.parse(r.body);
  } else if (r.format === 'graphql') example = { query: r.body, variables: r.variables ?? '' };
  return { content: { [mime]: { example } } };
}

export function exportCollection(project: ApiProject, format: Format, environment = 0) {
  if (projectProblem(project)) throw Error('Remove secrets from the project before exporting.');
  const env = project.environments[environment]!;
  const requests = project.requests.map((_, i) => {
    const r = readyRequest(project, i);
    const query = r.query
      .map((f) => encodeURIComponent(f.name) + '=' + (f.kind === 'plain' ? encodeURIComponent(f.value) : '{{' + f.name + '}}'))
      .join('&');
    const address = r.address + (query ? (r.address.includes('?') ? '&' : '?') + query : '');
    return { r, address, folder: project.folders?.[i] ?? [] };
  });
  if (format === 'Postman') {
    type Item = { name: string; item?: Item[]; request?: ObjectData };
    const item: Item[] = [];
    for (const { r, address, folder } of requests) {
      let entries = item;
      for (const name of folder) {
        let section = entries.find((x) => x.item && x.name === name);
        if (!section) {
          section = { name, item: [] };
          entries.push(section);
        }
        entries = section.item!;
      }
      entries.push({
        name: r.name,
        request: {
          method: r.method,
          url: address,
          description: r.description,
          header: publicFields(r.headers),
          body: postmanBody(r),
        },
      });
    }
    const variable = env.variables.map((f) => ({
      key: f.name,
      type: f.kind === 'secret' ? 'secret' : 'string',
      value: f.kind === 'secret' ? '' : f.value,
    }));
    return json({
      info: { name: project.name, schema: 'https://schema.getpostman.com/json/collection/v2.1.0/collection.json' },
      variable,
      item,
    });
  }
  if (format === 'OpenAPI') {
    const paths: Record<string, ObjectData> = Object.create(null);
    for (const { r, folder } of requests) {
      const base = r.address.match(/^(?:https?:\/\/[^/?#]+|\{\{[^{}]+\}\})/)?.[0] ?? '';
      const raw = r.address.slice(base.length).split(/[?#]/)[0] || '/';
      const path = raw.replace(/\{\{([^{}]+)\}\}/g, '{$1}');
      if (!path.startsWith('/')) throw Error('Use an HTTP address or path.');
      const p = (paths[path] ??= {});
      const method = r.method.toLowerCase();
      if (p[method] || !methods.includes(r.method)) throw Error('Use a unique method and path for OpenAPI.');
      const parameters: ObjectData[] = [...new Set([...path.matchAll(/\{([^{}]+)\}/g)].map((m) => m[1]))].map((name) => ({
        name,
        in: 'path',
        required: true,
        schema: { type: 'string' },
      }));
      const query = new Map(new URLSearchParams(r.address.split('?')[1] ?? ''));
      for (const field of publicFields(r.query)) query.set(field.key, field.value);
      for (const [name, example] of query) parameters.push({ name, in: 'query', schema: { type: 'string' }, example });
      for (const field of publicFields(r.headers)) {
        if (!['authorization', 'content-type', 'accept'].includes(field.key.toLowerCase()))
          parameters.push({ name: field.key, in: 'header', schema: { type: 'string' }, example: field.value });
      }
      const servers = base.startsWith('http') && !base.includes('{') ? [{ url: base }] : undefined;
      p[method] = {
        summary: r.name,
        description: r.description,
        tags: folder,
        parameters,
        servers,
        requestBody: apiBody(r),
        responses: { default: { description: 'Response' } },
      };
    }
    return json({ openapi: '3.0.3', info: { title: project.name, version: '1.0.0' }, paths });
  }
  if (format === 'cURL') {
    let length = 0;
    return requests
      .map(({ r }) => {
        const { preview, blocked } = prepare(r, env, new Map());
        if (blocked || preview.headers.some((h) => h.name.startsWith('@') || /[\r\n]/.test(h.value))) throw Error();
        const command = snippets(preview).cURL;
        length += command.length;
        if (length > 8 << 20) throw Error();
        return command;
      })
      .join('\n\n');
  }
  const sections = requests.map(({ r, address, folder }) => {
    const title = [...folder, r.name].join(' / ');
    const lines = [
      r.method + ' ' + address,
      ...publicFields(r.headers).map((h) => h.key + ': ' + h.value),
      ...publicFields(r.fields ?? []).map((h) => h.key + ' = ' + h.value),
      r.body,
      r.variables,
    ]
      .filter(Boolean)
      .join('\n');
    const description = r.description ?? '';
    return format === 'HTML'
      ? '<h2>' + escapeText(title) + '</h2><p>' + escapeText(description) + '</p><pre>' + escapeText(lines) + '</pre>'
      : '## ' + heading(title) + '\n\n' + heading(description) + '\n\n    ' + lines.replace(/\r\n?|\n/g, '\n    ');
  });
  if (format === 'HTML') {
    const title = escapeText(project.name);
    return (
      '<!doctype html><html lang="en"><meta charset="utf-8"><title>' +
      title +
      '</title>' +
      '<style>body{font:1rem/1.5 system-ui;max-width:60rem;margin:2rem auto}pre{padding:1rem;white-space:pre-wrap;overflow-wrap:anywhere;background:#f1f3f5}h2{margin-top:2rem}</style><h1>' +
      title +
      '</h1>' +
      sections.join('\n') +
      '</html>'
    );
  }
  return '# ' + heading(project.name) + '\n\n' + sections.join('\n\n');
}
