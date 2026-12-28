import { describe, expect, it, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import { computed, nextTick, ref } from 'vue';
import PageView from '@/editor/PageView.vue';
import { createEditor, editorKey } from '@/lib/editor';
import { tabVisible } from '@/lib/shortcuts';
import type { Tab } from '@/lib/store';
import type { PageContent } from '@/bindings/PageContent';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({
  ...(await real<typeof import('@/lib/bridge')>()),
  call: read,
}));

function reader() {
  const tab = {
    kind: 'document',
    id: 'pdf-resources',
    file: { name: 'scan.pdf' },
    session: {
      session: 's1',
      version: 1,
      info: { type: 'pdf', pages: Array.from({ length: 1000 }, () => ({ width: 612, height: 792 })) },
    },
  } as unknown as Extract<Tab, { kind: 'document' }>;
  const word = { text: 'Example', line: 0, area: { x: 1, y: 1, w: 30, h: 12 } };
  const page: PageContent = {
    kind: 'scan-with-words',
    runs: [],
    blocks: [],
    shapes: [],
    words: [word],
    images: [],
    annotations: [],
    fields: [],
  };
  read.mockReset().mockResolvedValue(page);
  return createEditor(tab, 'view');
}

describe('PDF reader resources', () => {
  it('discards distant page data without dropping selections or stopping page scans', async () => {
    const ed = reader();
    ed.selection.value = { page: 1, from: 0, to: 0 };
    for (let page = 0; page < 1000; page++) {
      ed.current.value = page;
      expect((await ed.load(page))?.kind).toBe('scan-with-words');
    }
    expect(ed.contents.size).toBeLessThanOrEqual(10);
    expect(ed.selected.value?.text).toBe('Example');
    expect(ed.contents.has(999)).toBe(true);
    expect(ed.contents.has(200)).toBe(false);
    expect((await ed.load(200))?.words[0]?.text).toBe('Example');
    expect(read).toHaveBeenCalledTimes(1001);
  });

  it('keeps dense pages intact while mounted, then frees their records', async () => {
    const ed = reader();
    const page = (await ed.load(0))!;
    const dense = { ...page, words: Array(20000).fill(page.words[0]) };
    read.mockResolvedValueOnce(dense);
    ed.keepPages([0, 1]);
    expect(await ed.load(1)).toBe(dense);
    expect(ed.contents.get(1)).toBe(dense);
    ed.keepPages([0]);
    await nextTick();
    expect(ed.contents.has(1)).toBe(false);
  });

  it('cancels obsolete neighbouring lookups and reads the current page immediately', async () => {
    vi.useFakeTimers();
    const ed = reader();
    const visible = ref(true);
    const w = mount(PageView, {
      props: { page: 1, zoom: 1, root: null },
      global: {
        provide: { [editorKey]: ed, [tabVisible]: computed(() => visible.value) },
        stubs: { TileSurface: true },
      },
    });
    try {
      await w.setProps({ page: 2 });
      visible.value = false;
      await vi.advanceTimersByTimeAsync(100);
      expect(read).not.toHaveBeenCalled();
      visible.value = true;
      ed.current.value = 2;
      await nextTick();
      expect(read).toHaveBeenCalledExactlyOnceWith('page', { session: 's1', page: 2 });
      await w.setProps({ page: 3 });
      await vi.advanceTimersByTimeAsync(100);
      expect(read).toHaveBeenLastCalledWith('page', { session: 's1', page: 3 });
      await w.setProps({ page: 4 });
      w.unmount();
      await vi.advanceTimersByTimeAsync(100);
      expect(read).toHaveBeenCalledTimes(2);
    } finally {
      if (w.exists()) w.unmount();
      vi.useRealTimers();
    }
  });

  it('shares reads and discards results for a replaced document revision or closed tab', async () => {
    const ed = reader();
    const pending = ed.load(4);
    expect(ed.load(4)).toBe(pending);
    ed.tab.session.version++;
    expect(await pending).toBeNull();
    const closed = ed.load(6);
    ed.open.value = false;
    expect(await closed).toBeNull();
    expect(ed.contents.size).toBe(0);
    expect(await ed.load(7)).toBeNull();
    expect(read).toHaveBeenCalledTimes(2);
  });
});
