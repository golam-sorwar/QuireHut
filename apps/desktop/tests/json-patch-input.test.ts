import { mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import JsonStudio from '@/components/studio/JsonStudio.vue';
import { previewPatch } from '@/lib/studio/patch';
import { compare } from '@/lib/studio/transform';
import { defaults } from '@/lib/studio/document';

it('replays a copied comparison in either format without rounding numbers', () => {
  const input = '{"a/b~":[1,2,3],"keep":-0,"gone":1}';
  const target = '{"a/b~":[1e400,9007199254740993],"keep":0,"new":1.00}';
  for (const mergePatch of [false, true]) {
    const { output } = compare(input, target, { ...defaults, patch: true, mergePatch });
    expect(previewPatch(input, output, mergePatch)).toBe('{"a/b~":[1e400,9007199254740993],"keep":-0,"new":1.00}');
  }
});

it('applies indexes in order and treats unusual keys as data, not inherited properties', () => {
  const patch = `[
    {"op":"add","path":"/","value":[1,2]},
    {"op":"add","path":"//1","value":-0},
    {"op":"remove","path":"//0"},
    {"op":"add","path":"//-","value":1.000e-1},
    {"op":"add","path":"/constructor","value":false}
  ]`;
  expect(previewPatch('{"constructor":true}', patch, false)).toBe('{"constructor":false,"":[-0,2,1.000e-1]}');
  expect(previewPatch('{}', '[{"op":"add","path":"","value":null}]', false)).toBe('null');
  expect(() => previewPatch('{}', '[{"op":"add","path":"/__proto__/x","value":1}]', false)).toThrow();
});

it('tests exact decimal values and unordered fields without changing the source layout', () => {
  const source = '{ "n": 9007199254740993, "a": [1e400, -0.00, "x", true, null] }';
  const value = String.raw`{"a":[10e399,0,"\u0078",true,null],"n":9007199254740993.0}`;
  expect(previewPatch(source, `[{"op":"test","path":"","value":${value}}]`, false)).toBe(source);
  for (const [path, wrong] of [
    ['/n', '9007199254740992'],
    ['/a/0', '1e401'],
    ['/a/1', '"0"'],
    ['/a', '[0,1e400,"x",true,null]'],
  ]) {
    expect(() => previewPatch(source, `[{"op":"test","path":"${path}","value":${wrong}}]`, false)).toThrow(
      /Operation 1: Test failed/,
    );
  }
});

it('copies the current subtree by value, decoding both pointers exactly once', () => {
  const patch = `[
    {"op":"add","path":"/a~1b/~01/","value":[1.00]},
    {"op":"copy","from":"/a~1b/~01","path":"/__proto__/~0~1"},
    {"op":"replace","path":"/__proto__/~0~1//0","value":2},
    {"op":"test","path":"/a~1b/~01","value":{"..":null,"":[1]}},
    {"op":"move","from":"/__proto__/~0~1","path":"/a~1b/~01x"}
  ]`;
  expect(previewPatch('{"a/b":{"~1":{"..":null}},"__proto__":{}}', patch, false)).toBe(
    '{"a/b":{"~1":{"..":null,"":[1.00]},"~1x":{"..":null,"":[2]}},"__proto__":{}}',
  );
});

it('resolves move destinations after removal and uses add semantics for array copies', () => {
  const patch = `[
    {"op":"move","from":"/0","path":"/2"},
    {"op":"copy","from":"/1","path":"/1"},
    {"op":"move","from":"/0","path":"/-"}
  ]`;
  expect(previewPatch('[1,2,3]', patch, false)).toBe('[3,3,1,2]');
  expect(() => previewPatch('[1,2]', '[{"op":"move","from":"/0","path":"/2"}]', false)).toThrow(/Operation 1/);
});

it('allows a snapshot inside its source but never moves a value inside itself', () => {
  expect(previewPatch('{"x":1}', '[{"op":"copy","from":"","path":"/child"}]', false)).toBe('{"x":1,"child":{"x":1}}');
  expect(previewPatch('{"x":1}', '[{"op":"move","from":"/x","path":""}]', false)).toBe('1');
  expect(previewPatch('{ "x":1, "y":2 }', '[{"op":"move","from":"/x","path":"/x"}]', false)).toBe('{ "x":1, "y":2 }');
  expect(previewPatch('{"a":1}', '[{"op":"move","from":"/a","path":"/ab"}]', false)).toBe('{"ab":1}');
  for (const from of ['', '/0', '/0/a~1b']) {
    const patch = JSON.stringify([{ op: 'move', from, path: '/0/a~1b/child' }]);
    expect(() => previewPatch('[{"a/b":{}},{"a/b":{}}]', patch, false)).toThrow(/Operation 1/);
  }
});

it('refuses ambiguous operations and bad paths instead of guessing a target', () => {
  for (const path of ['0', '/~2', '/~', '/00', '/0.0', '/-1', '/+0', '/ ', '/', '/-', '/1', '/0/key']) {
    expect(() => previewPatch('[1]', JSON.stringify([{ op: 'remove', path }]), false)).toThrow(/Operation 1/);
  }
  expect(() => previewPatch('{"~2":1}', '[{"op":"remove","path":"/~2"}]', false)).toThrow(/Operation 1/);
  expect(() => previewPatch('{"a":1}', '[{"op":"remove","path":"xa"}]', false)).toThrow(/Operation 1/);
  expect(() => previewPatch('[{"a":1}]', '[{"op":"remove","path":"/00/a"}]', false)).toThrow(/Operation 1/);
  for (const operation of [
    '{"op":"remove","path":"/a","path":"/b"}',
    '{"op":"replace","path":"/a"}',
    '{"op":"replace","path":"/b","value":1}',
    '{"op":"remove","path":""}',
    '{"op":"copy","path":"/b","from":"/missing"}',
    '{"op":"copy","path":"/b","from":"/a","from":"/a"}',
    '{"op":"move","path":"/a","from":null}',
    '{"op":"move","path":"/missing","from":"/missing"}',
    '{"op":"copy","path":"/b"}',
    '{"op":"test","path":"/a"}',
    '{"op":"test","path":"/missing","value":null}',
    '{"op":"invalid","path":"/a","value":1}',
  ]) {
    expect(() => previewPatch('{"a":1}', `[${operation}]`, false)).toThrow();
  }
  for (const from of ['0', '/~2', '/~', '/00', '/-', '/1', '/0/'.repeat(130)]) {
    expect(() => previewPatch('[1]', JSON.stringify([{ op: 'copy', path: '/-', from }]), false)).toThrow(/Operation 1/);
  }
  const duplicate = String.raw`{"a":1,"\u0061":2}`;
  expect(() => previewPatch(duplicate, '{}', true)).toThrow(/repeated/i);
  expect(() => previewPatch('{}', duplicate, true)).toThrow(/repeated/i);
});

it('keeps the original layout for an empty change and identifies the side with bad syntax', () => {
  const input = '{ "n": -0.00 }';
  expect(previewPatch(input, '[]', false)).toBe(input);
  expect(previewPatch(input, '{"absent":null}', true)).toBe(input);
  expect(() => previewPatch(input, '[', false)).toThrow(/Patch · Line/);
  expect(() => previewPatch('{', '{}', true)).toThrow(/Input · Line/);
});

it('bounds pasted text, array edits and the depth of the combined result', () => {
  expect(() => previewPatch('{}', '"' + 'é'.repeat(32768) + '"', true)).toThrow(/64 KiB/);
  const many = Array(257).fill({ op: 'add', path: '/-', value: 0 });
  expect(() => previewPatch('[]', JSON.stringify(many), false)).toThrow(/256/);
  const nested = '['.repeat(255) + ']'.repeat(255);
  expect(() => previewPatch(nested, JSON.stringify([{ op: 'add', path: '/0'.repeat(255), value: [[]] }]), false)).toThrow(/deep/);
});

it('bounds intermediate subtrees and the total compact UTF-8 size of all snapshots', () => {
  const source = JSON.stringify({ text: 'é'.repeat(16383) });
  const copy = { op: 'copy', from: '/text', path: '/other' };
  expect(previewPatch(source, JSON.stringify([copy, copy]), false)).toContain('"other"');
  expect(() => previewPatch(source, JSON.stringify([copy, copy, copy]), false)).toThrow(/Operation 3: .*64 KiB/);
  const doubling = Array(16).fill({ op: 'copy', from: '', path: '/-' });
  expect(() => previewPatch('[]', JSON.stringify(doubling), false)).toThrow(/64 KiB/);
  const nested = '['.repeat(255) + ']'.repeat(255);
  for (const op of ['move', 'copy']) {
    const patch = [
      { op, from: '/a', path: '/b/0' },
      { op: 'remove', path: '/b' },
    ];
    expect(() => previewPatch(`{"a":${nested},"b":[]}`, JSON.stringify(patch), false)).toThrow(/Operation 1: .*deep/);
  }
});

it('requires a successful test and review before applying moves and copies as one undoable edit', async () => {
  const w = mount(JsonStudio, { props: { initial: 'structured' } });
  try {
    const input = w.get<HTMLTextAreaElement>('#u01-input');
    const original = '{ "a": 1.00, "b": [] }';
    await input.setValue(original);
    await w.get('[aria-label="Paste a patch"]').trigger('click');
    const text = w.get('[aria-label="Patch text"]');
    const preview = () => w.get('[aria-label="Preview patch"]').trigger('click');
    const apply = '[aria-label="Apply patch"]';
    const changes = [
      { op: 'copy', from: '/a', path: '/b/-' },
      { op: 'move', from: '/a', path: '/c' },
    ];
    await text.setValue(JSON.stringify([...changes, { op: 'test', path: '/c', value: 2 }]));
    await preview();
    expect(w.get('[role="dialog"] [role="alert"]').text()).toContain('Operation 3: Test failed');
    expect(w.find(apply).exists()).toBe(false);
    expect(input.element.value).toBe(original);
    await text.setValue(JSON.stringify([...changes, { op: 'test', path: '/c', value: 1 }]));
    await preview();
    const result = '{"b":[1.00],"c":1.00}';
    expect(w.get<HTMLTextAreaElement>('[aria-label="Patched input"]').element.value).toBe(result);
    expect(input.element.value).toBe(original);
    await w.get(apply).trigger('click');
    expect(input.element.value).toBe(result);
    await w.get('[aria-label="Undo"]').trigger('click');
    expect(input.element.value).toBe(original);
  } finally {
    w.unmount();
  }
});

it('withdraws stale previews, refuses partial changes and lets Undo restore the exact input', async () => {
  const w = mount(JsonStudio, { props: { initial: 'structured' } });
  try {
    const input = w.get<HTMLTextAreaElement>('#u01-input');
    const original = '{ "a": 1.00, "b": [1,2] }';
    await input.setValue(original);
    await w.get('[aria-label="Paste a patch"]').trigger('click');
    const text = w.get('[aria-label="Patch text"]');
    const preview = () => w.get('[aria-label="Preview patch"]').trigger('click');
    const apply = '[aria-label="Apply patch"]';
    await text.setValue('[{"op":"remove","path":"/a"},{"op":"remove","path":"/bad"}]');
    await preview();
    expect(w.get('[role="dialog"] [role="alert"]').text()).toContain('Operation 2');
    expect(input.element.value).toBe(original);
    expect(w.find(apply).exists()).toBe(false);
    await w.get('[aria-label="Patch format"]').setValue('Merge Patch');
    await text.setValue('{"b":[-0]}');
    await preview();
    expect(w.get<HTMLTextAreaElement>('[aria-label="Patched input"]').element.value).toBe('{"a":1.00,"b":[-0]}');
    await text.setValue('{"b":null}');
    expect(w.find(apply).exists()).toBe(false);
    await preview();
    await w.get(apply).trigger('click');
    expect(input.element.value).toBe('{"a":1.00}');
    await w.get('[aria-label="Undo"]').trigger('click');
    expect(input.element.value).toBe(original);
    await w.get('[aria-label="Paste a patch"]').trigger('click');
    await w.get('[aria-label="Patch text"]').setValue('[{"op":"remove","path":"/a"}]');
    await preview();
    expect(w.find(apply).exists()).toBe(true);
    await input.setValue('{"a":9}');
    expect(w.find(apply).exists()).toBe(false);
  } finally {
    w.unmount();
  }
});
