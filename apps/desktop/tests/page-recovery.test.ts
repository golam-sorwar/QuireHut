import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { defineComponent, h, nextTick, ref } from 'vue';

const bridge = vi.hoisted(() => ({ reply: (_: any): any => 'kept', calls: [] as any[] }));
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: async (name: string, args: any) => {
    bridge.calls.push([name, JSON.parse(JSON.stringify(args ?? null))]);
    return bridge.reply(args);
  },
  listen: () => Promise.resolve(),
}));
import type { ImageInfo } from '@/bindings/ImageInfo';
import type { OpenedFile } from '@/bindings/OpenedFile';
import { packForm, unpackForm, type Item } from '@/lib/formDraft';
import { packPicture, unpackPicture } from '@/lib/imageDraft';
import { useRecovery } from '@/lib/recovery';
import { settings } from '@/lib/store';
import { arrange, layers, layout, translate } from '@/lib/imageLayers';
import { transform, recrop } from '@/lib/imageGeometry';
import { histogram, suggestion } from '@/lib/imageTone';
import { fresh, separate, extras, marks, operations } from '@/lib/studio';

const info = { format: 'jpeg', alpha: false, width: 900, height: 600, pageSizes: [[900, 600]] } as unknown as ImageInfo;
const picture = (handle: string) =>
  ({
    handle,
    name: `${handle}.png`,
    revision: '',
    bytes: 1,
    info: { type: 'image', width: 5, height: 5 },
    error: null,
  }) as unknown as OpenedFile;
const place = { x: 10, y: 20, w: 100, h: 20 };
const old = (key: number, name: string): Item => ({
  key,
  was: { name } as Item['was'],
  page: 0,
  area: place,
  kind: 'text',
  name,
  options: [],
  required: false,
  tooltip: '',
  rule: {},
  spots: [],
  extra: [],
  initial: '',
});

it('brings every edit of a picture back, with new names for the pictures laid over it', () => {
  const s = {
    ...fresh('jpeg', false),
    size: { w: 600, h: 400 },
    crop: { x: 1, y: 2, w: 300, h: 200 },
    cutout: {
      ...separate(true),
      picture: picture('wall'),
      strokes: [{ keep: true, width: 0.06, points: [{ x: 0.1 + 0.2, y: -0.01 }] }],
    },
    logo: { file: picture('mark'), x: 0.5, y: 0.5, width: 0.2, opacity: 1, angle: 0, tile: false },
    labels: [{ text: 'Ñandú\n"x"', x: 0.5, y: 0.5, size: 0.1, colour: '#ffffff', opacity: 1, angle: 0, tile: false, bold: true }],
  };
  const kept = packPicture(s)!;
  expect(kept.extras).toEqual(['wall', 'mark']);
  expect(kept.data).not.toContain('.png');
  const again = [picture('new-wall'), picture('new-mark')];
  const back = unpackPicture(kept.data, again, info)!;
  expect(unpackPicture(kept.data, again, info, 'project')).toEqual(back);
  expect(unpackPicture(kept.data, [...again, picture('extra')], info, 'project')).toBeNull();
  const raw = JSON.parse(kept.data);
  raw.logo.file = 0;
  expect(unpackPicture(JSON.stringify(raw), again, info, 'project')).toBeNull();
  for (const patch of [{ hide: undefined }, { adjust: null }]) {
    expect(unpackPicture(JSON.stringify({ ...JSON.parse(kept.data), ...patch }), again, info, 'project')).toBeNull();
  }
  expect(unpackPicture('{}', [], info, 'project')).toBeNull();
  expect(back).toEqual({ ...s, cutout: { ...s.cutout, picture: again[0] }, logo: { ...s.logo, file: again[1] } });
  // A setting that did not exist yet starts as it always does.
  const { policy: _, ...older } = JSON.parse(kept.data);
  expect(unpackPicture(JSON.stringify(older), again, info)!.policy).toBe('remove-personal');
});

it('applies nothing of picture settings that something else has written', () => {
  const good = JSON.parse(packPicture(fresh('jpeg', false))!.data);
  const refused = (patch: object, extras: OpenedFile[] = []) =>
    expect(unpackPicture(JSON.stringify({ ...good, ...patch }), extras, info), JSON.stringify(patch).slice(0, 80)).toBeNull();
  expect(unpackPicture(JSON.stringify(good), [], info)).toEqual(fresh('jpeg', false));
  for (const text of ['', 'null', '[]', '"x"', '{"page":']) expect(unpackPicture(text, [], info)).toBeNull();
  refused({ later: 1 });
  refused({ page: 1 });
  refused({ size: { w: 1e9, h: 2 } });
  refused({ size: { w: 5 } });
  refused({ background: 'url(x)' });
  refused({ format: 'svg' });
  refused({ adjust: 'x' });
  refused({ adjust: { ...good.adjust, gamma: null } });
  refused({ sheet: [{ x: 0, y: 0 }] });
  refused({ labels: Array(10_001).fill({}) });
  refused({ logo: { file: 0, x: 0, y: 0, width: 1, opacity: 1, angle: 0, tile: false } });
});

it('lays a form out again over the fields of its document, or not at all', () => {
  const read = [old(0, 'name'), old(1, 'town'), { ...old(2, 'pay'), kind: 'radio' as const }];
  const fresh: Item = { ...old(7, 'total'), was: null, rule: { reckon: 'sum', from: ['name'], decimals: 2 }, initial: '5' };
  const items = [{ ...read[2]!, extra: ['Cash'], required: true }, fresh, { ...read[0]!, name: 'full name' }];
  const data = packForm({ items, gone: ['town'] })!;
  const back = unpackForm(data, read, 1)!;
  expect(back).toEqual({ items: [items[0], { ...fresh, key: 3 }, items[2]], gone: ['town'] });
  const change = (edit: (d: any) => void) => {
    const d = JSON.parse(data);
    edit(d);
    return unpackForm(JSON.stringify(d), read, 1);
  };
  expect(change(() => undefined)).toEqual(back);
  expect(change((d) => (d.fields[1].page = 1))).toBeNull();
  expect(change((d) => (d.fields[1].kind = 'script'))).toBeNull();
  expect(change((d) => (d.fields[1].area.x = null))).toBeNull();
  expect(change((d) => (d.fields[2].was = 'other'))).toBeNull();
  expect(change((d) => (d.gone = []))).toBeNull();
  expect(change((d) => d.gone.push('town'))).toBeNull();
  expect(change((d) => (d.fields[2].extra = ['x']))).toBeNull();
  expect(change((d) => (d.path = '/etc'))).toBeNull();
});

const text = ref('');
function host() {
  let api!: ReturnType<typeof useRecovery>;
  const w = mount(
    defineComponent(() => {
      const work = () => (text.value === 'odd' ? null : { kind: 'picture' as const, data: text.value, extras: [] });
      api = useRecovery(() => ({ session: 's', work: text.value ? work : null }));
      return () => h('p');
    }),
  );
  const set = async (v: string) => {
    text.value = v;
    api.touch();
    await vi.advanceTimersByTimeAsync(500);
  };
  return { w, api, set };
}
beforeEach(() => {
  vi.useFakeTimers();
  bridge.calls.length = 0;
  bridge.reply = () => 'kept';
  text.value = '';
  settings.keepUnsaved = true;
});
afterEach(() => vi.useRealTimers());

it('keeps the newest state, hands a recovered entry over once, and takes it away when all is undone', async () => {
  const { w, api, set } = host();
  await set('');
  expect(bridge.calls).toEqual([]);
  text.value = 'a';
  api.cameFrom('old/one');
  bridge.reply = () => Promise.reject({ code: 'diskFull' });
  await vi.advanceTimersByTimeAsync(500);
  expect(api.unkept.value).toEqual({ why: 'failed', earlier: true });
  bridge.reply = () => 'kept';
  await set('b');
  expect(api.unkept.value).toBeNull();
  await set('c');
  await set('');
  const work = (data: string) => ({ kind: 'picture', data, extras: [] });
  expect(bridge.calls).toEqual([
    ['keepWork', { session: 's', work: work('a'), from: 'old/one' }],
    ['keepWork', { session: 's', work: work('b'), from: 'old/one' }],
    ['keepWork', { session: 's', work: work('c') }],
    ['keepWork', { session: 's' }],
  ]);
  w.unmount();
});

it('says when work would not come back, and asks nothing while the setting is off', async () => {
  const { w, api, set } = host();
  bridge.reply = () => 'protected';
  await set('a');
  expect(api.unkept.value).toEqual({ why: 'protected', earlier: false });
  bridge.reply = () => 'kept';
  await set('b');
  const sent = bridge.calls.length;
  await set('x'.repeat((2 << 20) + 1));
  expect(api.unkept.value).toEqual({ why: 'too-large', earlier: true });
  await set('odd');
  expect(api.unkept.value?.why).toBe('failed');
  settings.keepUnsaved = false;
  await nextTick();
  await set('c');
  expect(api.unkept.value).toBeNull();
  expect(bridge.calls).toHaveLength(sent);
  settings.keepUnsaved = true;
  await vi.advanceTimersByTimeAsync(500);
  expect(bridge.calls.at(-1)[1].work.data).toBe('c');
  w.unmount();
  await flushPromises();
});

it('does not offer recovered work again that was closed before it was kept', async () => {
  const early = host();
  text.value = 'a';
  early.api.cameFrom('old/one');
  early.w.unmount();
  expect(bridge.calls).toEqual([['forgetUnsaved', { id: 'old/one' }]]);
  await vi.advanceTimersByTimeAsync(500);
  bridge.calls.length = 0;
  const late = host();
  late.api.cameFrom('old/two');
  await vi.advanceTimersByTimeAsync(500);
  late.w.unmount();
  expect(bridge.calls.map((c) => c[0])).toEqual(['keepWork']);
});

it('recovers placed pictures in draw order with independent visibility, locks and the same covers', () => {
  const s = fresh('png', true);
  s.logo = { file: picture('logo'), x: 0.5, y: 0.25, width: 0.2, opacity: 0.8, angle: 0, tile: false };
  s.pictures.push({ ...s.logo, file: picture('front') });
  s.cutout = { ...separate(), fill: 'picture', picture: picture('back') };
  s.labels.push({ text: 'Date', x: 0.5, y: 0.25, size: 0.09, opacity: 1, angle: 0, colour: '#ffffff', bold: false, tile: false });
  s.hide.areas.push(place);
  arrange(s, layers(s)[2], -1);
  s.labels[0]!.layer!.locked = true;
  s.logo.layer!.hidden = true;
  const kept = packPicture(s)!;
  const recovered = unpackPicture(kept.data, kept.extras.map(picture), info)!;
  expect(recovered).toEqual(s);
  expect(extras(recovered).map((f) => f.handle)).toEqual(['back', 'logo', 'front']);
  expect(marks(recovered).map((o) => o.op)).toEqual(['picture-overlay', 'text-overlay', 'picture-overlay', 'obscure']);
  expect(marks(recovered)[2]).toMatchObject({ op: 'picture-overlay', input: 3 });
  expect(JSON.stringify(operations(recovered))).not.toContain('layer');
  const corrupt = JSON.parse(kept.data);
  corrupt.labels[0].layer.id = corrupt.logo.layer.id;
  expect(unpackPicture(JSON.stringify(corrupt), kept.extras.map(picture), info)).toBeNull();
});
it('maps crops and hidden pixels in distinct coordinate systems and refuses partial covers', () => {
  const s = fresh('png', true);
  s.crop = { x: 20, y: 10, w: 400, h: 200 };
  s.hide.areas.push(place);
  s.labels.push({ text: 'A', x: 0.5, y: 0.25, size: 0.1, opacity: 1, angle: 0, colour: '#ffffff', bold: false, tile: false });
  s.shapes.push({
    kind: 'line',
    points: [
      { x: 0, y: 0.5 },
      { x: 1, y: 0.75 },
    ],
    width: 0.01,
    opacity: 1,
    colour: '#ffffff',
    fill: null,
  });
  const original = JSON.stringify(s);
  expect(transform(s, 900, 600, 'right')).toBe(true);
  expect(s.crop).toEqual({ x: 390, y: 20, w: 200, h: 400 });
  expect(s.hide.areas).toEqual([{ x: 160, y: 10, w: 20, h: 100 }]);
  expect(s.shapes[0]!.points).toEqual([
    { x: 0.5, y: 0 },
    { x: 0.25, y: 1 },
  ]);
  expect(s.labels[0]).toMatchObject({ x: 0.75, y: 0.5, angle: 90, size: 0.05 });
  expect(transform(s, 900, 600, 'left')).toBe(true);
  expect(JSON.stringify(s)).toBe(original);
  for (const flip of ['h', 'v'] as const) {
    expect(transform(s, 900, 600, flip)).toBe(true);
    expect(transform(s, 900, 600, 'right')).toBe(true);
    expect(s.turn).toBe(270);
    expect(transform(s, 900, 600, 'left')).toBe(true);
    expect(transform(s, 900, 600, flip)).toBe(true);
    expect(JSON.stringify(s)).toBe(original);
  }
  expect(recrop(s, 900, 600, { x: 40, y: 20, w: 300, h: 150 })).toBe(false);
  expect(JSON.stringify(s)).toBe(original);
  expect(recrop(s, 900, 600, null)).toBe(true);
  expect(s.hide.areas).toEqual([{ x: 30, y: 30, w: 100, h: 20 }]);
});
it('ignores transparent padding in auto enhance and can dial back to the original exposure', () => {
  const bins = histogram(new Uint8ClampedArray([255, 255, 255, 0, 34, 34, 34, 255]));
  expect(bins[8]).toBe(1);
  expect(bins[63]).toBe(0);
  const suggest = suggestion(bins, fresh('png', true).adjust)!;
  expect(suggest(100).exposure).toBeGreaterThan(suggest(50).exposure);
  expect(suggest(0)).toEqual({ exposure: 0, contrast: 0, vibrance: 0 });
  expect(suggestion(histogram(new Uint8Array(4)), fresh('png', true).adjust)).toBeNull();
});

it('keeps normalized group spacing, respects locks, and upgrades earlier layer records', () => {
  const s = fresh('png', true);
  s.labels = [0.1, 0.2, 0.9].map((x, i) => ({
    x,
    y: 0.1 + i * 0.1,
    angle: 0,
    opacity: 1,
    colour: '#ffffff',
    bold: false,
    tile: false,
    text: String(i),
    size: 0.1,
  }));
  const rows = layers(s);
  expect(layout(s, rows, 'space-x')).toBe(true);
  expect(s.labels.map((l) => l.x)).toEqual([0.1, 0.5, 0.9]);
  expect(layout(s, rows, 'align-y')).toBe(true);
  for (const l of s.labels) expect(l.y).toBeCloseTo(0.2);
  expect(layout(s, rows, 'group')).toBe(true);
  expect(translate(rows, s.labels[0]!, 0.5, 0)).toBe(true);
  expect(s.labels[2]!.x).toBe(1);
  expect(s.labels[0]!.x).toBeCloseTo(0.2);
  s.labels[1]!.layer!.locked = true;
  expect(translate(rows, s.labels[0]!, 0, 0.2)).toBe(false);
  const kept = packPicture(s)!;
  expect(unpackPicture(kept.data, [], info)).toEqual(s);
  const old = JSON.parse(kept.data);
  for (const l of old.labels) delete l.layer.group;
  expect(unpackPicture(JSON.stringify(old), [], info)!.labels.map((l) => l.layer?.group)).toEqual([0, 0, 0]);
  old.labels[0].layer.group = -1;
  expect(unpackPicture(JSON.stringify(old), [], info)).toBeNull();
  expect(layout(s, [rows[0]!], 'ungroup')).toBe(true);
  expect(s.labels.every((l) => l.layer?.group === 0)).toBe(true);
});
