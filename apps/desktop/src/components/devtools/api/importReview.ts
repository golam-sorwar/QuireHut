import type { ApiField } from '@/bindings/ApiField';
import type { ApiProject } from '@/bindings/ApiProject';
import { readyRequest } from './request';

/** Compare templates, never the addresses or values produced by filling them in. */
function operations(project: ApiProject) {
  const positions = new Map<string, number[]>();
  const rows = project.requests.map(({ address, method, name }, i) => {
    const target = address.trim().split(/[?#]/, 1)[0]!;
    const base = target.match(/^(?:https?:\/\/[^/]+|\{\{[^{}]+\}\})(?=\/|$)/i)?.[0] ?? '';
    const path = target.slice(base.length) || (base ? '/' : '');
    // Changing a parameter name or server is a difference, not a new operation.
    const key = method.toUpperCase() + ' ' + path.replace(/\{\{[^{}]+\}\}/g, '{}');
    const indices = positions.get(key) ?? [];
    indices.push(i);
    positions.set(key, indices);
    return { key, title: `${method} · ${name}`, path: path.startsWith('/') ? path : '' };
  });
  return { rows, positions };
}

function sameFields(a: ApiField[] = [], b: ApiField[] = []) {
  return (
    a.length === b.length &&
    a.every((field, i) => {
      const other = b[i]!;
      return (
        field.name === other.name &&
        field.kind === other.kind &&
        (field.kind === 'secret' || (other.kind === 'plain' && field.value === other.value))
      );
    })
  );
}

function differences(project: ApiProject, i: number, source: ApiProject, j: number) {
  const a = readyRequest(project, i),
    b = source.requests[j]!;
  const changes: string[] = [];
  if (a.name !== b.name) changes.push('name');
  if (a.address !== b.address) changes.push('address');
  if (!sameFields(a.query, b.query)) changes.push('query');
  if (!sameFields(a.headers, b.headers)) changes.push('headers');
  if (
    a.format !== b.format ||
    a.body !== b.body ||
    !sameFields(a.fields, b.fields) ||
    (a.variables ?? '') !== (b.variables ?? '')
  )
    changes.push('body');
  if ((a.description ?? '') !== (b.description ?? '')) changes.push('notes');
  if (a.timeout !== b.timeout) changes.push('timeout');
  if (JSON.stringify(a.signIn) !== JSON.stringify(b.signIn)) changes.push('sign-in');
  const local = project.checks?.[i] ?? [],
    incoming = source.checks?.[j] ?? [];
  if (
    local.length !== incoming.length ||
    local.some(({ kind, field, value }, k) => {
      const check = incoming[k]!;
      return kind !== check.kind || field !== check.field || value !== check.value;
    })
  )
    changes.push('checks');
  return changes;
}

/** A confirmed change to a request that already exists. Its checks, name, query, body and sign-in stay. */
export type ImportUpdate = { at: number; from: number; parts: ('address' | 'headers')[] };

/** Only a unique operation absent from the project can be added. Order is the import order, including its checks. */
export function compareImport(project: ApiProject, source: ApiProject) {
  const current = operations(project),
    incoming = operations(source);
  const rows: { kind: string; title: string; path: string; detail: string; update?: ImportUpdate }[] = [];
  const added: number[] = [];
  const updates: ImportUpdate[] = [];
  let matches = 0,
    omissions = 0;
  incoming.rows.forEach(({ key, title, path }, i) => {
    const found = current.positions.get(key) ?? [];
    let detail: string;
    if (!path) detail = 'Could not identify the path.';
    else if (incoming.positions.get(key)!.length > 1) detail = 'Repeated in the import.';
    else if (found.length > 1) detail = 'Repeated in this project.';
    else if (!found.length) {
      added.push(i);
      const count = source.checks?.[i]?.length ?? 0;
      rows.push({ kind: 'Addition', title, path, detail: `New request · ${count} ${count === 1 ? 'check' : 'checks'}` });
      return;
    } else {
      const at = found[0]!;
      const changes = differences(project, at, source, i);
      if (!changes.length) {
        matches++;
        rows.push({ kind: 'Match', title, path, detail: `Same as request ${at + 1}.` });
        return;
      }
      detail = `Differs from request ${at + 1}: ${changes.join(', ')}.`;
      // The method and path already match, so a review can update where the request goes and its headers.
      const parts = (['address', 'headers'] as const).filter((part) => changes.includes(part));
      if (parts.length) updates.push({ at, from: i, parts });
      rows.push({ kind: 'Conflict', title, path, detail, ...(parts.length ? { update: { at, from: i, parts } } : {}) });
      return;
    }
    rows.push({ kind: 'Conflict', title, path, detail });
  });
  current.rows.forEach(({ key, title, path }) => {
    if (incoming.positions.has(key)) return;
    omissions++;
    rows.push({ kind: 'Omission', title, path, detail: 'Only in this project. Kept.' });
  });
  const additions: ApiProject = {
    ...source,
    requests: added.map((i) => source.requests[i]!),
    folders: added.map((i) => source.folders?.[i] ?? []),
    checks: added.map((i) => source.checks?.[i] ?? []),
  };
  return {
    rows,
    additions,
    matches,
    conflicts: incoming.rows.length - matches - added.length,
    omissions,
    updates,
  };
}

/** Apply only the changes the person confirmed. Returns how many requests changed. */
export function applyUpdates(project: ApiProject, source: ApiProject, updates: readonly ImportUpdate[]) {
  let count = 0;
  for (const { at, from, parts } of updates) {
    const target = project.requests[at],
      origin = source.requests[from];
    if (!target || !origin) continue;
    if (parts.includes('address')) target.address = origin.address;
    if (parts.includes('headers')) target.headers = origin.headers.map((field) => ({ ...field }));
    count++;
  }
  return count;
}
