import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { JobItem } from '@/bindings/JobItem';
import type { JobRequest } from '@/bindings/JobRequest';
import type { JobSnapshot } from '@/bindings/JobSnapshot';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { SavedRecipe } from '@/bindings/SavedRecipe';
import type { WatchRule } from '@/bindings/WatchRule';
import { buildTrialRequest, filterBatchItems, itemCategory, summarizeBatchItems } from '@/lib/batchTrial';

const recorded = vi.hoisted(() => ({
  calls: [] as { name: string; args?: Record<string, unknown> }[],
  reply: {} as Record<string, (args?: Record<string, unknown>) => unknown>,
}));

vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: vi.fn(async (name: string, args?: Record<string, unknown>) => {
    recorded.calls.push({ name, args });
    return recorded.reply[name]?.(args) ?? null;
  }),
  draw: vi.fn(async () => ({ width: 10, height: 10, full: [10, 10], warnings: [], data: new Uint8ClampedArray(400) })),
  windowDo: () => Promise.resolve(),
  windowStays: () => Promise.resolve(true),
  listen: () => Promise.resolve(),
}));

import { batchPane, jobs, notices } from '@/lib/store';
import BatchView from '@/views/BatchView.vue';

function imageInfo(width = 2400, height = 1600) {
  return {
    type: 'image' as const,
    format: 'jpeg',
    width,
    height,
    orientation: 1,
    ppi: 72,
    channels: 3,
    bitDepth: 8,
    alpha: false,
    frames: 1,
    profile: 'sRGB',
    metadata: [],
    hasGps: false,
    extensionMismatch: false,
    pageSizes: [] as [number, number][],
  };
}

function makeImage(index: number, bytes = 200_000): OpenedFile {
  const num = String(index + 1).padStart(3, '0');
  return {
    handle: `img-${num}`,
    name: `photo-${num}.jpg`,
    bytes,
    revision: `rev-${num}`,
    info: imageInfo(),
    error: null,
  };
}

function makeItem(index: number, kind: 'done' | 'notice' | 'failed', saved = true): JobItem {
  const num = String(index + 1).padStart(3, '0');
  if (kind === 'failed') {
    return {
      name: `photo-${num}.jpg`,
      inputBytes: 200_000,
      state: 'failed',
      phase: 'reading',
      done: 0,
      total: null,
      outputs: [],
      error: { code: 'damaged', detail: 'truncated image stream' },
    };
  }
  return {
    name: `photo-${num}.jpg`,
    inputBytes: 200_000,
    state: 'completed',
    phase: '',
    done: 1,
    total: 1,
    outputs: [
      {
        handle: `out-${num}`,
        name: `photo-${num}.jpg`,
        saved,
        facts: {
          bytes: 80_000,
          width: 1920,
          height: 1280,
          pages: null,
          quality: 85,
          unchanged: false,
          warnings: kind === 'notice' ? [{ code: 'colours-converted', detail: 'display-p3' }] : [],
        },
      },
    ],
    error: null,
  };
}

beforeEach(() => {
  recorded.calls.length = 0;
  recorded.reply = {
    recipes: () => ({ recipes: [], damaged: [] }),
    watches: () => [],
    watchStatuses: () => [],
    queueOrder: () => [],
    cancel: () => null,
    forgetJob: () => null,
    openOutput: () => null,
    revealOutput: () => null,
    useOutput: (args) => ({
      handle: `opened-${String(args?.handle ?? '')}`,
      name: 'photo-001.jpg',
      bytes: 80_000,
      revision: '1',
      info: imageInfo(1920, 1280),
      error: null,
    }),
    open: (args) => ({
      session: `sess-${String(args?.handle ?? '')}`,
      name: 'photo-001.jpg',
      bytes: 80_000,
      version: 1,
      dirty: false,
      samePages: true,
      warnings: [],
      undo: null,
      redo: null,
      info: imageInfo(1920, 1280),
    }),
  };
  batchPane.value = 'setup';
  jobs.clear();
  notices.splice(0, notices.length);
});

afterEach(() => {
  jobs.clear();
  notices.splice(0, notices.length);
});

describe('batchTrial pure helpers', () => {
  it('builds a 1-file draft request with no destination grant', () => {
    const file = makeImage(0);
    const req = buildTrialRequest({
      schema: 1,
      inputs: [{ handle: file.handle, revision: file.revision }],
      destination: { grant: 'output', conflict: 'number' },
      steps: [{ op: 'encode', format: 'jpeg', quality: 85 }],
      extras: [],
      pattern: '{stem}.{ext}',
      resource: 'auto',
    })!.request;
    expect(req.inputs).toEqual([{ handle: file.handle, revision: file.revision }]);
    expect(req.destination).toBeUndefined();
    expect('destination' in req).toBe(false);
  });

  it('picks the first non-skipped file for a trial', () => {
    const files = [makeImage(0), makeImage(1), makeImage(2)];
    const req: JobRequest = {
      schema: 1,
      inputs: files.map(({ handle, revision }) => ({ handle, revision })),
      steps: [{ op: 'encode', format: 'jpeg' }],
      extras: [{ handle: 'stamp', revision: '2' }],
    };
    expect(buildTrialRequest(req)?.request.inputs).toEqual([req.inputs[0]]);
    req.exceptions = [{ input: 0 }, { input: 1, steps: [{ op: 'resize', longest: 1920 }] }];
    expect(buildTrialRequest(req)?.request).toMatchObject({
      inputs: [req.inputs[1]],
      extras: req.extras,
      steps: req.exceptions[1]!.steps,
    });
    expect(buildTrialRequest({ ...req, inputs: [] })).toBeNull();
    req.exceptions = files.map((_, input) => ({ input }));
    expect(buildTrialRequest(req)).toBeNull();
  });

  it('classifies, counts, and filters Done, With a notice, and Failed items', () => {
    const items = [makeItem(0, 'done'), makeItem(1, 'notice'), makeItem(2, 'failed'), makeItem(3, 'done')];
    expect(itemCategory(items[0]!)).toBe('done');
    expect(itemCategory(items[1]!)).toBe('notice');
    expect(itemCategory(items[2]!)).toBe('failed');

    expect(summarizeBatchItems(items)).toEqual({
      total: 4,
      done: 2,
      notice: 1,
      failed: 1,
      completed: 3,
    });

    const indexed = items.map((item, index) => ({ item, index }));
    expect(filterBatchItems(indexed, 'all')).toHaveLength(4);
    expect(filterBatchItems(indexed, 'done').map((r) => r.index)).toEqual([0, 3]);
    expect(filterBatchItems(indexed, 'notice').map((r) => r.index)).toEqual([1]);
    expect(filterBatchItems(indexed, 'failed').map((r) => r.index)).toEqual([2]);
  });
});

describe('Try one file first in Batch', () => {
  it('releases a draft if the batch closes while the worker is starting', async () => {
    let release!: (job: string) => void;
    recorded.reply.pickFiles = () => [makeImage(0)];
    recorded.reply.start = () =>
      new Promise<string>((resolve) => {
        release = resolve;
      });
    recorded.reply.snapshot = () => ({ job: 'late', state: 'completed', items: [makeItem(0, 'done', false)] });
    const w = mount(BatchView);
    await flushPromises();
    await w
      .findAll('button')
      .find((b) => b.text().trim() === 'Choose files')!
      .trigger('click');
    await flushPromises();
    await w
      .findAll('button')
      .find((b) => b.text().includes('Try one file'))!
      .trigger('click');
    await flushPromises();
    w.unmount();
    release('late');
    await flushPromises();
    expect(recorded.calls.some((c) => c.name === 'forgetJob' && c.args?.job === 'late')).toBe(true);
    expect(jobs.has('late')).toBe(false);
  });

  it('leaves earlier outputs out of the trial and never opens a draft in an external program', async () => {
    recorded.reply.pickFiles = () => [makeImage(0), makeImage(1)];
    recorded.reply.pickFolder = () => ({ grant: 'picked', name: 'Results', folder: true });
    recorded.reply.forecast = () => [{ inside: true }, { inside: false }];
    recorded.reply.start = () => 'trial';
    const item = makeItem(1, 'done', false);
    item.outputs[0]!.name = 'movie.mp4';
    recorded.reply.snapshot = () => ({ job: 'trial', state: 'completed', items: [item] });
    const w = mount(BatchView);
    await flushPromises();
    await w
      .findAll('button')
      .find((b) => b.text().trim() === 'Choose files')!
      .trigger('click');
    await flushPromises();
    await w.get('button.dest').trigger('click');
    await flushPromises();
    await w
      .findAll('button')
      .find((b) => b.text().includes('Try one file'))!
      .trigger('click');
    await flushPromises();
    const req = recorded.calls.find((c) => c.name === 'start')!.args!.request as JobRequest;
    expect(req.inputs.map((i) => i.handle)).toEqual(['img-002']);
    expect(req.destination).toBeUndefined();
    expect(w.find('[aria-label="Open movie.mp4"]').exists()).toBe(false);
    expect(w.text()).toContain('Run all 1');
    w.unmount();
  });

  it('runs a draft-only trial on only the first file without a destination, shows result, and offers Run all 500', async () => {
    const allFiles = Array.from({ length: 500 }, (_, i) => makeImage(i));
    const snapshots = new Map<string, JobSnapshot>();
    let seq = 0;

    recorded.reply.pickInputFolder = () => allFiles;
    recorded.reply.pickFolder = () => ({ grant: 'dest-grant', name: 'Exported', folder: true });
    recorded.reply.forecast = (args) => {
      const req = args?.request as JobRequest;
      return req.inputs.map((_, i) => ({
        name: `photo-${String(i + 1).padStart(3, '0')}.jpg`,
        several: false,
        exact: true,
        taken: false,
        repeated: false,
        inside: false,
      }));
    };
    recorded.reply.start = (args) => {
      const id = `job-${++seq}`;
      const req = args?.request as JobRequest;
      const saved = !!req.destination;
      snapshots.set(id, {
        job: id,
        state: 'completed',
        items: req.inputs.map((_, i) => makeItem(i, 'done', saved)),
      });
      return id;
    };
    recorded.reply.snapshot = (args) => snapshots.get(String(args?.job ?? '')) ?? null;

    const w = mount(BatchView);
    await flushPromises();

    const chooseFolderBtn = w.findAll('button').find((b) => b.text().trim() === 'Choose a folder');
    expect(chooseFolderBtn).toBeDefined();
    await chooseFolderBtn!.trigger('click');
    await flushPromises();
    expect(w.text()).toContain('500 files');

    const destBtn = w.find('button.dest');
    await destBtn.trigger('click');
    await flushPromises();
    expect(destBtn.text()).toContain('Exported');

    recorded.calls.length = 0;

    const tryOneBtn = w.findAll('button').find((b) => b.text().includes('Try one file'));
    expect(tryOneBtn).toBeDefined();
    await tryOneBtn!.trigger('click');
    await flushPromises();

    const startCalls = recorded.calls.filter((c) => c.name === 'start');
    expect(startCalls).toHaveLength(1);
    const trialReq = startCalls[0]!.args?.request as JobRequest;
    expect(trialReq.inputs).toHaveLength(1);
    expect(trialReq.inputs[0]!.handle).toBe('img-001');
    expect(trialReq.destination).toBeUndefined();
    expect('destination' in trialReq).toBe(false);
    expect(recorded.calls.some((c) => c.name === 'pickFolder')).toBe(false);
    expect(recorded.calls.some((c) => c.name === 'saveDrafts' || c.name === 'zipDrafts')).toBe(false);

    const card = w.get('[aria-label="Trial result"]');
    expect(card.text()).toContain('Trial finished');
    expect(card.text()).toContain('Done');
    expect(card.text()).toContain('Draft only — nothing was saved to your target folder.');
    expect(card.text()).toContain('photo-001.jpg');
    expect(card.text()).toContain('200 KB to 80 KB');
    expect(card.text()).toContain('60% smaller');

    const inspectBtn = card.findAll('button').find((b) => b.text().includes('Inspect'));
    expect(inspectBtn).toBeDefined();
    await inspectBtn!.trigger('click');
    await flushPromises();
    expect(recorded.calls.some((c) => c.name === 'useOutput' && c.args?.handle === 'out-001' && c.args?.keep === true)).toBe(
      true,
    );

    const runAllBtn = card.findAll('button').find((b) => b.text().includes('Run all 500'));
    expect(runAllBtn).toBeDefined();
    expect(runAllBtn!.classes()).toContain('primary');
    await runAllBtn!.trigger('click');
    await flushPromises();

    const fullStart = recorded.calls.filter((c) => c.name === 'start')[1]!.args?.request as JobRequest;
    expect(fullStart.inputs).toHaveLength(500);
    expect(fullStart.destination).toEqual({ grant: 'dest-grant', conflict: 'number' });
    expect(recorded.calls.some((c) => c.name === 'forgetJob' && c.args?.job === 'job-1')).toBe(true);
    expect(w.text()).toContain('500 files done');
  });

  it('shows warnings or failure details in the trial card and keeps Run all N available', async () => {
    const files = [makeImage(0), makeImage(1), makeImage(2)];
    const snapshots = new Map<string, JobSnapshot>();
    let seq = 0;

    recorded.reply.pickFiles = () => files;
    recorded.reply.start = () => {
      const id = `trial-${++seq}`;
      snapshots.set(id, {
        job: id,
        state: seq === 1 ? 'completed' : 'failed',
        items: [makeItem(0, seq === 1 ? 'notice' : 'failed', false)],
      });
      return id;
    };
    recorded.reply.snapshot = (args) => snapshots.get(String(args?.job ?? '')) ?? null;

    const w = mount(BatchView);
    await flushPromises();

    await w
      .findAll('button')
      .find((b) => b.text().trim() === 'Choose files')!
      .trigger('click');
    await flushPromises();

    await w
      .findAll('button')
      .find((b) => b.text().includes('Try one file'))!
      .trigger('click');
    await flushPromises();

    const card = w.get('[aria-label="Trial result"]');
    expect(card.text()).toContain('Trial finished with a notice');
    expect(card.text()).toContain('With a notice');
    expect(card.text()).toContain('Colours outside the ordinary range of screens were moved into it');
    expect(card.text()).toContain('Run all 3');

    await card
      .findAll('button')
      .find((b) => b.text().includes('Try again'))!
      .trigger('click');
    await flushPromises();

    expect(card.text()).toContain('Trial failed');
    expect(card.text()).toContain('This file is damaged or incomplete');
    expect(card.text()).toContain('Run all 3');
  });

  it('lets 499 of 500 succeed past 1 bad file, filters Done / With a notice / Failed, and retries only failed items', async () => {
    const allFiles = Array.from({ length: 500 }, (_, i) => makeImage(i));
    const batchItems: JobItem[] = allFiles.map((_, i) => {
      if (i === 42) return makeItem(i, 'failed', true);
      if (i < 9) return makeItem(i, 'notice', true);
      return makeItem(i, 'done', true);
    });
    let currentSnap: JobSnapshot = {
      job: 'batch-500',
      state: 'failed',
      items: batchItems,
    };

    recorded.reply.pickInputFolder = () => allFiles;
    recorded.reply.pickFolder = () => ({ grant: 'dest-500', name: 'Out500', folder: true });
    recorded.reply.forecast = (args) =>
      (args?.request as JobRequest).inputs.map((_, i) => ({
        name: `photo-${String(i + 1).padStart(3, '0')}.jpg`,
        several: false,
        exact: true,
        taken: false,
        repeated: false,
        inside: false,
      }));
    recorded.reply.start = () => 'batch-500';
    recorded.reply.snapshot = () => currentSnap;
    recorded.reply.retryFailed = (args) => {
      expect(args?.job).toBe('batch-500');
      const retried = currentSnap.items.map((item, i) => (item.state === 'failed' ? makeItem(i, 'done', true) : item));
      currentSnap = { job: 'batch-500', state: 'completed', items: retried };
      return 1;
    };

    const w = mount(BatchView);
    await flushPromises();

    await w
      .findAll('button')
      .find((b) => b.text().trim() === 'Choose a folder')!
      .trigger('click');
    await flushPromises();

    const runBtn = w.findAll('button').find((b) => b.text().includes('Run on 500 files'));
    expect(runBtn).toBeDefined();
    await runBtn!.trigger('click');
    await flushPromises();

    expect(w.text()).toContain('499 done, 1 failed');

    const filterGroup = w.get('[role="radiogroup"][aria-label="Filter results"]');
    const radios = filterGroup.findAll('button[role="radio"]');
    expect(radios.map((r) => r.text())).toEqual(['All (500)', 'Done (490)', 'With a notice (9)', 'Failed (1)']);

    await radios[3]!.trigger('click');
    await flushPromises();
    let visibleRows = w.findAll('.rows > li');
    expect(visibleRows).toHaveLength(1);
    expect(visibleRows[0]!.text()).toContain('photo-043.jpg');
    expect(visibleRows[0]!.text()).toContain('This file is damaged or incomplete');

    await radios[2]!.trigger('click');
    await flushPromises();
    visibleRows = w.findAll('.rows > li');
    expect(visibleRows).toHaveLength(9);
    expect(visibleRows[0]!.text()).toContain('photo-001.jpg');
    expect(visibleRows[0]!.text()).toContain('With a notice');
    expect(visibleRows[0]!.text()).toContain('Colours outside the ordinary range of screens');

    await radios[1]!.trigger('click');
    await flushPromises();
    visibleRows = w.findAll('.rows > li:not([aria-hidden="true"])');
    expect(visibleRows).toHaveLength(150);
    expect(visibleRows[0]!.text()).toContain('photo-010.jpg');
    expect(visibleRows.every((li) => !li.text().includes('photo-043.jpg'))).toBe(true);
    expect(visibleRows.every((li) => !li.text().includes('With a notice'))).toBe(true);

    await filterGroup.trigger('keydown', { key: 'ArrowRight' });
    await flushPromises();
    expect(radios[2]!.attributes('aria-checked')).toBe('true');

    const retryBtn = w.findAll('button').find((b) => b.text().includes('Try failed again'));
    expect(retryBtn).toBeDefined();
    const startsBeforeRetry = recorded.calls.filter((c) => c.name === 'start').length;
    await retryBtn!.trigger('click');
    await flushPromises();

    expect(recorded.calls.filter((c) => c.name === 'retryFailed')).toEqual([
      { name: 'retryFailed', args: { job: 'batch-500', conflict: undefined } },
    ]);
    expect(recorded.calls.filter((c) => c.name === 'start')).toHaveLength(startsBeforeRetry);
    expect(w.text()).toContain('500 files done');
    expect(filterGroup.findAll('button[role="radio"]').map((r) => r.text())).toEqual([
      'All (500)',
      'Done (491)',
      'With a notice (9)',
      'Failed (0)',
    ]);
    expect(w.findAll('button').some((b) => b.text().includes('Try failed again'))).toBe(false);
  });

  it('keeps existing preview, recipes, and folder rules intact', async () => {
    const savedRecipe: SavedRecipe = {
      name: 'Web photos',
      recipe: {
        version: 1,
        input: 'image',
        steps: [
          { op: 'resize', longest: 1200, neverUpscale: true },
          { op: 'encode', format: 'webp', quality: 80 },
        ],
        output: { name: '{stem}.{ext}', conflict: 'number' },
      },
    };
    const watchRule: WatchRule = {
      id: 'rule-1',
      name: 'Inbox photos',
      recipe: 'Web photos',
      enabled: true,
      recursive: false,
      source: 'Inbox',
      target: 'Ready',
    };

    recorded.reply.recipes = () => ({ recipes: [savedRecipe], damaged: [] });
    recorded.reply.watches = () => [watchRule];
    recorded.reply.pickFiles = () => [makeImage(0), makeImage(1)];
    recorded.reply.pickFolder = () => ({ grant: 'g1', name: 'Out', folder: true });
    recorded.reply.forecast = () => [
      { name: 'photo-001.jpg', several: false, exact: true, taken: false, repeated: false, inside: false },
      { name: 'photo-002.jpg', several: false, exact: true, taken: true, repeated: false, inside: false },
    ];

    const w = mount(BatchView);
    await flushPromises();

    expect(w.text()).toContain('Web photos');
    expect(w.text()).toContain('Inbox photos');
    expect(w.text()).toContain('1 on');

    const recipeBtn = w.findAll('.line button.grow').find((b) => b.text().includes('Web photos'));
    expect(recipeBtn).toBeDefined();
    await recipeBtn!.trigger('click');
    await flushPromises();
    expect(w.text()).toContain('Recipe: Web photos');

    await w
      .findAll('button')
      .find((b) => b.text().trim() === 'Choose files')!
      .trigger('click');
    await flushPromises();
    await w
      .findAll('button')
      .find((b) => b.text().trim() === 'Preview without running')!
      .trigger('click');
    await flushPromises();
    expect(w.text()).toContain('What a run would make');
    expect(w.text()).toContain('photo-001.jpg');
    expect(w.text()).toContain('Exists');
  });
});
