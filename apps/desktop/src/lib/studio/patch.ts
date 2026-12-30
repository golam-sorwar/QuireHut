import { compactJson, compareJsonSemantic, type JsonDiffEntry, type JsonNode } from '../exact_json';
import { bytes, parse } from './document';

type ObjectNode = Extract<JsonNode, { kind: 'object' }>;
const pasteLimit = 64 * 1024;
const maxDepth = 256;

// Positional comparison changes shared indexes, appends in order and removes only tails.
function jsonPatch(diffs: JsonDiffEntry[]) {
  const changes = diffs.filter((d) => d.kind !== 'removed');
  const removals = diffs.filter((d) => d.kind === 'removed').reverse();
  const operations = changes.concat(removals).map((d) => {
    const op = d.kind === 'removed' ? 'remove' : d.kind === 'added' ? 'add' : 'replace';
    const value = d.right === undefined ? '' : ',"value":' + d.right;
    return `{"op":"${op}","path":${JSON.stringify(d.path)}${value}}`;
  });
  return '[' + operations.join(',') + ']';
}

// Never coerce an empty key, a leading zero or an exponent into an array index.
function arrayIndex(key: string) {
  return /^(0|[1-9]\d*)$/.test(key) ? Number(key) : Infinity;
}

function pointer(value: JsonNode | undefined, name: string, label: string) {
  if (value?.kind !== 'string') throw Error(`${label}Include a ${name} string.`);
  if (!value.value) return [];
  if (!value.value.startsWith('/') || /~(?![01])/.test(value.value)) throw Error(`${label}Check the ${name} pointer.`);
  const parts = value.value.slice(1).split('/', maxDepth + 1);
  if (parts.length > maxDepth) throw Error(`${label}The ${name} pointer is too deep.`);
  return parts.map((s) => s.replaceAll('~1', '/').replaceAll('~0', '~'));
}

// Replay on a private tree. Map keeps names such as __proto__ separate from inherited properties.
function replay(root: JsonNode, patch: JsonNode): JsonNode {
  if (patch.kind !== 'array') throw Error('JSON Patch needs an array of operations.');
  let copyBudget = pasteLimit;
  const maps = new Map<ObjectNode, Map<string, JsonNode>>();
  function fields(node: ObjectNode) {
    if (!maps.has(node)) maps.set(node, new Map(node.entries));
    return maps.get(node)!;
  }
  function lookup(parts: string[], invalid: string): JsonNode {
    let node: JsonNode | undefined = root;
    for (const part of parts) {
      if (node.kind === 'object') node = fields(node).get(part);
      else if (node.kind === 'array') node = node.items[arrayIndex(part)];
      else throw Error(invalid);
      if (!node) throw Error(invalid);
    }
    return node;
  }
  // Compare in place rather than building a full list of differences with repeated path prefixes.
  function matches(node: JsonNode | undefined, expected: JsonNode): boolean {
    if (!node || node.kind !== expected.kind) return false;
    if (node.kind === 'object' && expected.kind === 'object') {
      const map = fields(node);
      return map.size === expected.entries.length && expected.entries.every(([key, child]) => matches(map.get(key), child));
    }
    if (node.kind === 'array' && expected.kind === 'array')
      return node.items.length === expected.items.length && expected.items.every((child, i) => matches(node.items[i], child));
    if (node.kind === 'number' && expected.kind === 'number') {
      if (node.text === expected.text) return true;
      const check = compareJsonSemantic(node.text, expected.text);
      return check.ok && check.equal;
    }
    return compactJson(node) === compactJson(expected);
  }
  // A snapshot needs current fields. Bound nesting before a later operation can reuse the result.
  function prepare(node: JsonNode, depth: number, label: string) {
    if (node.kind !== 'object' && node.kind !== 'array') return;
    if (depth >= maxDepth) throw Error(`${label}The result is more than ${maxDepth} levels deep.`);
    if (node.kind === 'array') {
      for (const item of node.items) prepare(item, depth + 1, label);
    } else {
      const map = maps.get(node);
      if (map) node.entries = [...map];
      for (const [, child] of node.entries) prepare(child, depth + 1, label);
    }
  }
  function edit(parts: string[], op: 'add' | 'replace' | 'remove', value: JsonNode | undefined, label: string) {
    const invalid = label + 'Check the path and array index.';
    if (!parts.length) {
      if (op === 'remove' || !value) throw Error(label + 'Cannot remove the whole document.');
      root = value;
      return;
    }
    const key = parts.at(-1)!;
    const parent = lookup(parts.slice(0, -1), invalid);
    if (parent.kind === 'object') {
      const map = fields(parent);
      if (op !== 'add' && !map.has(key)) throw Error(invalid);
      if (op === 'remove') map.delete(key);
      else if (value) map.set(key, value);
    } else if (parent.kind === 'array') {
      const items = parent.items,
        index = key === '-' ? items.length : arrayIndex(key);
      if (op === 'remove' && index < items.length) items.splice(index, 1);
      else if (op === 'add' && index <= items.length && value) items.splice(index, 0, value);
      else if (op === 'replace' && index < items.length && value) items[index] = value;
      else throw Error(invalid);
    } else throw Error(invalid);
  }
  for (const [i, operation] of patch.items.entries()) {
    const label = `Operation ${i + 1}: `;
    if (operation.kind !== 'object') throw Error(label + 'Use an object with op and path.');
    const data = new Map(operation.entries);
    const op = data.get('op');
    const path = pointer(data.get('path'), 'path', label);
    if (op?.kind !== 'string') throw Error(label + 'Include an op string.');
    if (op.value === 'remove') edit(path, 'remove', undefined, label);
    else if (op.value === 'move' || op.value === 'copy') {
      const from = pointer(data.get('from'), 'from', label);
      let value = lookup(from, label + 'Check the from pointer and array index.');
      if (op.value === 'move' && from.every((part, index) => part === path[index])) {
        if (from.length === path.length) continue;
        throw Error(label + 'Cannot move a value inside itself.');
      }
      prepare(value, path.length, label);
      if (op.value === 'move') edit(from, 'remove', undefined, label);
      else {
        // Charge the whole snapshot even when it overwrites an earlier copy.
        const snapshot = compactJson(value);
        copyBudget -= bytes(snapshot);
        if (copyBudget < 0) throw Error(label + 'Copy up to 64 KiB in total.');
        value = parse(snapshot).root;
      }
      edit(path, 'add', value, label);
    } else if (op.value === 'test' || op.value === 'add' || op.value === 'replace') {
      const value = data.get('value');
      if (!value) throw Error(label + 'Include a value.');
      if (op.value === 'test') {
        if (!matches(lookup(path, label + 'Check the path and array index.'), value)) throw Error(label + 'Test failed.');
      } else {
        prepare(value, path.length, label);
        edit(path, op.value, value, label);
      }
    } else throw Error(label + 'Use add, remove, replace, move, copy or test.');
  }
  for (const [node, map] of maps) node.entries = [...map];
  return root;
}

function mergePatch(before: JsonNode, after: JsonNode, diffs: JsonDiffEntry[]): JsonNode {
  const changed = new Set<string>();
  for (const diff of diffs) {
    let path = diff.path;
    while (path && !changed.has(path)) {
      changed.add(path);
      path = path.slice(0, path.lastIndexOf('/'));
    }
  }
  function delta(left: JsonNode | undefined, right: JsonNode, path: string): JsonNode {
    if (right.kind !== 'object') return right;
    const old = new Map(left?.kind === 'object' ? left.entries : []);
    const entries: ObjectNode['entries'] = [];
    for (const [key, child] of right.entries) {
      const next = path + '/' + key.replaceAll('~', '~0').replaceAll('/', '~1');
      if (!old.has(key) || changed.has(next)) {
        if (child.kind === 'null') throw Error('Merge Patch deletes a field set to null. Choose JSON Patch to keep it.');
        entries.push([key, delta(old.get(key), child, next)]);
      }
      old.delete(key);
    }
    for (const key of old.keys()) entries.push([key, { kind: 'null' }]);
    return { kind: 'object', entries };
  }
  return delta(before, after, '');
}

function merge(target: JsonNode | undefined, patch: JsonNode): JsonNode {
  if (patch.kind !== 'object') return patch;
  const fields = new Map(target?.kind === 'object' ? target.entries : []);
  for (const [key, value] of patch.entries) {
    if (value.kind === 'null') fields.delete(key);
    else fields.set(key, merge(fields.get(key), value));
  }
  return { kind: 'object', entries: [...fields] };
}

// Pasted previews run on demand in the editor. Bound both parsing and repeated array shifts.
export function previewPatch(source: string, text: string, merging: boolean) {
  function read(input: string, side: string) {
    if (input.length > pasteLimit || bytes(input) > pasteLimit) throw Error(`${side} exceeds 64 KiB.`);
    try {
      const doc = parse(input);
      if (doc.repeated.length) throw Error('Resolve repeated keys first.');
      return doc.root;
    } catch (e) {
      throw Error(side + ' · ' + (e instanceof Error ? e.message : String(e)));
    }
  }
  const before = read(source, 'Input');
  const patch = read(text, 'Patch');
  if (!merging && patch.kind === 'array' && patch.items.length > 256) throw Error('Use up to 256 JSON Patch operations.');
  const original = compactJson(before);
  const result = compactJson(merging ? merge(before, patch) : replay(before, patch));
  // Two individually valid trees can be too deep when combined.
  parse(result);
  return result === original ? source : result;
}

export function reviewPatch(before: JsonNode, after: JsonNode, diffs: JsonDiffEntry[], merging: boolean) {
  const output = merging ? compactJson(mergePatch(before, after, diffs)) : jsonPatch(diffs);
  const patch = parse(output).root;
  const applied = compactJson(merging ? merge(before, patch) : replay(before, patch));
  const check = compareJsonSemantic(applied, compactJson(after));
  if (!check.ok || !check.equal) throw Error('The patch did not match the right input. Nothing was changed.');
  return { output, diffs, applied: diffs.length ? applied : '' };
}
