import type { ApiProject } from '@/bindings/ApiProject';
import type { ApiRequest } from '@/bindings/ApiRequest';

export type TreeRow = { index: number; depth: number; path: string; parts: string[]; name: string; count: number };
type Branch = { row: TreeRow; children: Branch[] };
export function treeRows(project: ApiProject, hidden: Set<string>, query: string) {
  const root: Branch[] = [],
    folders = new Map<string, Branch>();
  const q = query.trim().toLowerCase();
  function add(parts: string[], index: number, name: string) {
    let list = root;
    for (let i = 0; i < Math.min(32, parts.length); i++) {
      const prefix = parts.slice(0, i + 1),
        path = JSON.stringify(prefix);
      let group = folders.get(path);
      if (!group) {
        group = { row: { index: -1, depth: i, path, parts: prefix, name: parts[i]!, count: 0 }, children: [] };
        list.push(group);
        folders.set(path, group);
      }
      if (index >= 0) group.row.count++;
      list = group.children;
    }
    if (index >= 0) list.push({ row: { index, depth: parts.length, path: 'r' + index, parts, name, count: 0 }, children: [] });
  }
  project.requests.forEach((r, i) => {
    const path = project.folders?.[i] ?? [];
    if (!q || [...path, r.method, r.name, r.address, r.description].join(' ').toLowerCase().includes(q)) add(path, i, r.name);
  });
  for (const { path } of project.groups ?? []) if (!q || path.join(' ').toLowerCase().includes(q)) add(path, -1, '');
  const rows: TreeRow[] = [];
  function visit({ row, children }: Branch) {
    rows.push(row);
    if (q || !hidden.has(row.path)) children.forEach(visit);
  }
  root.forEach(visit);
  return rows;
}
const matches = (list: string[], path: string[]) => path.every((part, i) => part === list[i]);
const allPaths = (project: ApiProject) => [...(project.folders ?? []), ...(project.groups?.map((g) => g.path) ?? [])];
/** A folder cannot go into itself, where its name is taken, or too deep. */
export function canRelocate(project: ApiProject, from: string[], to: string[]) {
  return (
    from.length > 0 &&
    to.length > 0 &&
    !matches(to, from) &&
    !allPaths(project).some((path) => matches(path, to) || (matches(path, from) && path.length + to.length - from.length > 32))
  );
}
export function relocate(project: ApiProject, from: string[], to: string[]) {
  if (!canRelocate(project, from, to)) return false;
  for (const path of allPaths(project)) if (matches(path, from)) path.splice(0, from.length, ...to);
  return true;
}
export function assignFolder(project: ApiProject, index: number, path: string[]) {
  // The value of `??=` is the bare new list, and nothing notices what is put into that. Read it back through the project.
  project.folders ??= [];
  const { folders } = project;
  while (folders.length < project.requests.length) folders.push([]);
  folders[index] = [...path];
}
export function duplicateRequest(project: ApiProject, index: number) {
  const item = JSON.parse(JSON.stringify(project.requests[index])) as ApiRequest;
  item.name += ' copy';
  const to = project.requests.length;
  project.requests.push(item);
  assignFolder(project, to, project.folders?.[index] ?? []);
  return to;
}
