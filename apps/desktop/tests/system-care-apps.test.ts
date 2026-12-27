import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import AppsPanel from '@/components/system-care/apps/AppsPanel.vue';
import { currentApp, reviewInstallations, type Installation } from '@/lib/system-care/apps/model';
import type { SystemCareContext, SystemCareSnapshot } from '@/lib/system-care/contract';

import type { AppLocation } from '@/bindings/AppLocation';
import type { AppsInventory } from '@/bindings/AppsInventory';
import { compareInventory, matchingEntries, nextStep } from '@/lib/system-care/apps/inventory';

const scan = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: scan }));
afterEach(() => {
  scan.mockReset();
});

function app(overrides: Partial<Installation> = {}): Installation {
  return {
    ref: 'editor',
    name: 'Editor',
    version: '2',
    source: 'store',
    scope: 'account',
    state: 'installed',
    helpers: [{ ref: 'A1', link: 'required' }],
    launches: null,
    ...overrides,
  };
}

function snapshot(mailAutoStart: number | null): SystemCareSnapshot {
  return {
    observedAt: 1700000000000,
    platform: 'linux',
    version: '1.2.3',
    scratchFree: null,
    scratchMissing: false,
    temporaryBytes: null,
    recoveryCount: null,
    captureCount: null,
    unsavedCount: 0,
    activeCount: 0,
    draftCount: 0,
    reservedMemoryMiB: 0,
    encoderSlots: 0,
    keepRecents: true,
    keepUnsaved: false,
    mailAutoStart,
    onBattery: null,
    freeMemoryMiB: null,
    cores: 4,
    folder: null,
  };
}

function context(snapshot: SystemCareSnapshot | null): SystemCareContext {
  return { tabId: 'session', visible: true, revision: 1, busy: false, error: '', snapshot, folder: null };
}

describe('Installation and helper ownership', () => {
  it('keeps the second version’s helper protected after the first version is gone', () => {
    const old = app({ version: '1', launches: [{ ref: 'legacy', trigger: 'sign-in' }] });
    const both = reviewInstallations([old, app()]);
    expect(both[0]?.helpers?.[0]?.blocker).toBe('shared');
    const [gone, current] = reviewInstallations([{ ...old, state: 'absent' }, app()]);
    expect(gone?.installed).toBe(false);
    expect(gone?.routes?.[0]?.[0]?.ref).toBe('legacy');
    expect(gone?.helpers).toEqual([{ ref: 'A1', requiredBy: [current?.key], blocker: 'shared' }]);
    expect(current?.helpers?.[0]?.blocker).toBe('required');
  });

  it('attributes a live service only to its verified owner in this review', () => {
    const service = app({ helpers: [{ ref: 'A1', link: 'required', instance: 'service-1' }] });
    const [active, stale] = reviewInstallations([service, { ...service, version: '1', state: 'stale' }]);
    expect(active?.instances).toEqual([{ ref: 'A1', instance: 'service-1' }]);
    expect(stale?.instances).toBeNull();
    expect(active?.routes).toBeNull();
  });

  it('keeps matching names distinct by installation, source, version and scope', () => {
    const records = reviewInstallations([
      app(),
      app({ ref: 'other' }),
      app({ source: 'direct' }),
      app({ version: '1' }),
      app({ scope: 'machine' }),
    ]);
    expect(new Set(records.map((record) => record.key)).size).toBe(5);
    expect(records[0]?.helpers?.[0]?.requiredBy).toHaveLength(5);
  });

  it.each(['staged', 'disconnected', 'registered', 'shortcut', 'denied', 'unknown', 'stale'] as const)(
    'leaves installation status and helper use unknown for a %s observation',
    (state) => {
      const [entry] = reviewInstallations([app({ state, source: state === 'disconnected' ? 'portable' : 'store' })]);
      expect(entry?.installed).toBeNull();
      expect(entry?.app.state).toBe(state);
      expect(entry?.helpers?.[0]).toMatchObject({ blocker: 'unknown', requiredBy: [] });
      expect(entry?.routes).toBeNull();
    },
  );

  it('protects the native host of two extensions without inferring actual use from permission', () => {
    const extensions = ['a', 'b'].map((ref) => app({ ref, helpers: [{ ref: 'host', link: 'permitted' }] }));
    for (const list of [extensions, extensions.slice(1)]) {
      const [entry] = reviewInstallations(list);
      expect(entry?.helpers).toEqual([{ ref: 'host', requiredBy: [], blocker: 'unknown' }]);
    }
  });

  it('tracks a shared Windows runtime separately from each app’s own store', () => {
    const entries = ['one', 'two'].map((ref) =>
      app({
        ref,
        source: 'Windows',
        helpers: [
          { ref: 'runtime', link: 'required' },
          { ref: ref + '-store', link: 'required' },
        ],
      }),
    );
    const [first, second] = reviewInstallations(entries);
    expect(first?.helpers?.[0]?.blocker).toBe('shared');
    expect(second?.helpers?.[1]).toEqual({ ref: 'two-store', requiredBy: [second?.key], blocker: 'required' });
  });

  it('requires provider review for unknown uploads or a missing offline copy', () => {
    for (const provider of [
      { uploadsComplete: null, offlineCopy: true },
      { uploadsComplete: true, offlineCopy: false },
      { uploadsComplete: true, offlineCopy: null },
    ]) {
      expect(reviewInstallations([app({ provider })])[0]?.checkProvider).toBe(true);
    }
  });

  it('counts an XDG entry and its verified generated service once and preserves other triggers', () => {
    const [record] = reviewInstallations([
      app({
        launches: [
          { ref: 'service', trigger: 'sign-in', generatedFrom: 'xdg' },
          { ref: 'xdg', trigger: 'sign-in' },
          { ref: 'task', trigger: 'scheduled', generatedFrom: 'xdg' },
          { ref: 'unmatched', trigger: 'sign-in', generatedFrom: 'missing' },
        ],
      }),
    ]);
    expect(record?.routes?.map((group) => group.map((route) => route.ref))).toEqual([
      ['service', 'xdg'],
      ['task'],
      ['unmatched'],
    ]);
  });
});

describe('Apps & Startup', () => {
  it('distinguishes a project configured to start on app open from login or a verified installation', () => {
    const current = currentApp(snapshot(1));
    expect(current.installed).toBeNull();
    expect(current.helpers).toBeNull();
    expect(current.routes).toEqual([[{ ref: 'email-projects', trigger: 'app' }]]);
    expect(currentApp(snapshot(null)).routes).toBeNull();
    expect(currentApp(snapshot(0)).routes).toEqual([]);
  });

  it('shows only this review and keeps missing evidence distinct from a saved zero', async () => {
    const w = mount(AppsPanel, { props: { context: context(snapshot(1)) } });
    expect(w.text()).not.toContain('1.2.3');
    expect(w.find('[data-testid=sc-apps-projects]').exists()).toBe(false);
    await w.get('[data-testid=sc-task-about]').trigger('click');
    const projects = () => w.get('[data-testid=sc-apps-projects]').text();
    expect(w.text()).toContain('1.2.3');
    expect(projects()).toContain('1 project');
    await w.setProps({ context: { ...context(null), revision: 2, busy: true } });
    expect(w.text()).not.toContain('1.2.3');
    await w.setProps({ context: { ...context(snapshot(null)), revision: 2 } });
    expect(projects()).toContain('Unknown');
    await w.setProps({ context: { ...context(snapshot(0)), revision: 3 } });
    expect(projects()).toContain('0 projects');
    expect(w.emitted('request')).toBeUndefined();
    w.unmount();
  });

  it.each([
    ['windows', 'Startup apps'],
    ['macos', 'Login Items'],
    ['linux', 'autostart settings'],
  ] as const)('guides sign-in checks for %s without claiming a trigger', async (platform, setting) => {
    const w = mount(AppsPanel, { props: { context: context({ ...snapshot(2), platform }) } });
    await w.get('[data-testid=sc-task-about]').trigger('click');
    expect(w.get('[aria-live=polite]').text()).toContain(setting);
    expect(w.get('.care-grid .badge').text()).toBe('Unknown');
    w.unmount();
  });

  it('offers local diagnostic guidance and keyboard access to the retention preview', async () => {
    const w = mount(AppsPanel, { attachTo: document.body, props: { context: context(snapshot(2)) } });
    await w.get('[data-testid=sc-task-about]').trigger('click');
    expect(w.text()).toContain('autostart settings');
    await w.get('select').setValue('3');
    expect(w.text()).toContain('Open With');
    await w.get('[role=radiogroup]').trigger('keydown', { key: 'ArrowRight' });
    expect(document.activeElement?.textContent).toContain('What would remain?');
    expect(w.text()).toContain('shared helpers');
    expect(w.emitted('request')).toBeUndefined();
    await w.get('.care-grid button').trigger('click');
    expect(w.emitted('request')).toEqual([[{ type: 'navigate', section: 'privacy' }]]);
    w.unmount();
  });
});

function source(overrides: Partial<AppLocation> = {}): AppLocation {
  return {
    label: 'Flatpak',
    kind: 'app',
    account: true,
    state: 'checked',
    skipped: 0,
    entries: [{ name: 'Atlas', version: '2.0', token: 'opaque-key', modified: 100 }],
    ...overrides,
  };
}

function inventory(...sources: AppLocation[]): AppsInventory {
  return { observedAt: 1000, sources };
}

describe('On-demand app inventory', () => {
  it('keeps scopes distinct and treats name matches as evidence only', () => {
    const rows = compareInventory(
      inventory(source(), source({ account: false }), source({ kind: 'startup', label: 'Autostart' })),
      null,
    );
    expect(matchingEntries(rows, 'atlas', 'duplicates', 'all')).toHaveLength(2);
    expect(matchingEntries(rows, 'flatpak', 'all', 'shared')).toHaveLength(1);
    expect(matchingEntries(rows, '', 'changes', 'all')).toEqual([]);
    const [startup] = matchingEntries(rows, '', 'startup', 'all');
    expect(startup?.matches).toHaveLength(3);
    expect(nextStep(startup!, 'linux')).toContain('override');
  });

  it('protects data that matches an earlier app and hides unrelated data labels', () => {
    const data = source({
      kind: 'data',
      label: 'Settings',
      entries: [
        { name: null, token: 'opaque-key', version: null, modified: null },
        { name: null, token: 'unrelated', version: null, modified: null },
        { name: 'QuireHut', token: 'legacy', version: null, modified: null },
      ],
    });
    const rows = compareInventory(inventory(source({ entries: [] }), data), inventory(source(), data));
    const remaining = matchingEntries(rows, '', 'data', 'all');
    expect(remaining.map((r) => r.name)).toEqual(['Atlas', 'QuireHut']);
    expect(nextStep(remaining[0]!)).toContain('drafts');
    expect(nextStep(remaining[1]!)).toContain('FolioFern');
    expect(matchingEntries(rows, '', 'changes', 'all').map((r) => r.change)).toEqual(['No longer seen']);
  });

  it('shows coverage gaps separately from metadata and version changes', () => {
    const previous = inventory(source());
    for (const patch of [{ state: 'unavailable' }, { state: 'limited' }, { state: 'missing' }, { skipped: 1 }] as const) {
      const [old] = compareInventory(inventory(source({ ...patch, entries: [] })), previous);
      expect(old?.change).toBe('Check coverage');
    }
    const [update] = compareInventory(inventory(source({ entries: [{ ...source().entries[0]!, version: '3.0' }] })), previous);
    expect(update?.change).toBe('Details changed');
    expect(update?.previous?.version).toBe('2.0');
  });

  it('opens focused lists from the home cards and reuses the visible review', async () => {
    scan.mockResolvedValueOnce(inventory(source(), source({ kind: 'startup', label: 'Login', entries: [] })));
    const panel = mount(AppsPanel, { props: { context: context(snapshot(0)) } });
    expect(scan).not.toHaveBeenCalled();
    for (const id of ['startup', 'app', 'background', 'data']) {
      expect(panel.find('[data-testid=sc-apps-scan]').exists()).toBe(true);
      await panel.get('[data-testid=sc-task-' + id + ']').trigger('click');
      await flushPromises();
      expect(panel.find('.overview').exists()).toBe(false);
      expect(panel.get<HTMLSelectElement>('[aria-label="App evidence"]').element.value).toBe(id);
      expect(panel.find('[aria-label="Inventory results"]').exists()).toBe(id === 'app');
      await panel.get('[data-testid=sc-task-back]').trigger('click');
      expect(panel.text()).not.toContain('Atlas');
    }
    expect(scan.mock.calls).toEqual([['careApps']]);
    panel.unmount();
  });

  it.each(['app', 'startup', 'background'] as const)('opens the %s list directly from a quick scan', async (kind) => {
    scan.mockResolvedValueOnce(inventory(source({ kind })));
    const panel = mount(AppsPanel, { props: { context: { ...context(snapshot(0)), inventory: kind } } });
    await flushPromises();
    expect(panel.get<HTMLSelectElement>('[aria-label="App evidence"]').element.value).toBe(kind);
    expect(panel.text()).toContain('Atlas');
    expect(scan.mock.calls).toEqual([['careApps']]);
    panel.unmount();
  });

  it('issues a single argument-free review per click and clears observations when hidden', async () => {
    scan.mockResolvedValueOnce(inventory(source())).mockResolvedValueOnce(inventory(source({ entries: [] })));
    const panel = mount(AppsPanel, { props: { context: context(snapshot(0)) } });
    expect(scan).not.toHaveBeenCalled();
    const check = () => panel.get('[data-testid=sc-apps-scan]').trigger('click');
    await check();
    await flushPromises();
    expect(panel.text()).toContain('Atlas');
    expect(panel.html()).not.toContain('opaque-key');
    await check();
    await flushPromises();
    await panel.get('[aria-label="App evidence"]').setValue('changes');
    expect(panel.text()).toContain('No longer seen');
    expect(scan.mock.calls).toEqual([['careApps'], ['careApps']]);
    await panel.setProps({ context: { ...context(snapshot(0)), visible: false } });
    expect(panel.text()).not.toContain('Atlas');
    panel.unmount();
  });

  it('filters by measured category without rescanning or inventing counts for unavailable sources', async () => {
    scan.mockResolvedValueOnce(
      inventory(
        source(),
        source({ kind: 'startup', label: 'Login', entries: [] }),
        source({ kind: 'background', label: 'Services', state: 'unavailable', entries: [] }),
      ),
    );
    const panel = mount(AppsPanel, { props: { context: context(snapshot(0)) } });
    await panel.get('[data-testid=sc-apps-scan]').trigger('click');
    await flushPromises();
    expect(panel.get('[data-kind=app] strong').text()).toBe('1');
    expect(panel.get('[data-kind=background] strong').text()).toBe('—');
    const startup = panel.get('[data-kind=startup]');
    expect(startup.get('strong').text()).toBe('0');
    await startup.trigger('click');
    expect(startup.attributes('aria-pressed')).toBe('true');
    expect(panel.text()).toContain('No matches in the checked sources.');
    await startup.trigger('click');
    expect(panel.text()).toContain('Atlas');
    expect(scan).toHaveBeenCalledTimes(1);
    panel.unmount();
  });

  it.each([
    ['macos', 'Applications', 'Login Items'],
    ['windows', 'Installed apps', 'Startup apps'],
    ['linux', 'App launchers', 'Autostart folder'],
  ] as const)(
    'opens only fixed %s destinations after a review and waits for an explicit recheck',
    async (platform, apps, startup) => {
      scan
        .mockResolvedValueOnce(inventory(source()))
        .mockResolvedValueOnce(null)
        .mockResolvedValueOnce(null)
        .mockResolvedValueOnce(inventory(source()));
      const panel = mount(AppsPanel, { props: { context: context({ ...snapshot(0), platform }) } });
      const check = () => panel.get('[data-testid=sc-apps-scan]').trigger('click');
      expect(panel.find('[data-testid=sc-manage-apps]').exists()).toBe(false);
      await check();
      await flushPromises();
      const open = panel.get('[data-testid=sc-manage-apps]');
      expect(open.attributes('aria-label')).toBe('Open ' + apps);
      await open.trigger('click');
      await flushPromises();
      expect(panel.text()).toContain('Requested ' + apps);
      const login = panel.get('[data-testid=sc-manage-startup]');
      expect(login.attributes('aria-label')).toBe('Open ' + startup);
      await login.trigger('click');
      await flushPromises();
      expect(panel.text()).toContain('Requested ' + startup);
      expect(panel.text()).toContain('Atlas');
      expect(scan.mock.calls).toEqual([['careApps'], ['careManage', { startup: false }], ['careManage', { startup: true }]]);
      await check();
      await flushPromises();
      expect(scan).toHaveBeenLastCalledWith('careApps');
      expect(panel.text()).not.toContain('Requested ' + startup);
      panel.unmount();
    },
  );

  it('keeps scan results and withholds native details when a settings handoff fails', async () => {
    scan.mockResolvedValueOnce(inventory(source())).mockRejectedValueOnce(new Error('private-error'));
    const panel = mount(AppsPanel, { props: { context: context(snapshot(0)) } });
    await panel.get('[data-testid=sc-apps-scan]').trigger('click');
    await flushPromises();
    await panel.get('[data-testid=sc-manage-startup]').trigger('click');
    await flushPromises();
    expect(panel.get('[role=alert]').text()).toContain('Could not open Autostart folder');
    expect(panel.text()).toContain('Atlas');
    expect(panel.html()).not.toContain('private-error');
    expect(scan).toHaveBeenCalledTimes(2);
    panel.unmount();
  });

  it('discards late responses when the host refreshes', async () => {
    let finish!: (value: AppsInventory) => void;
    scan.mockReturnValueOnce(
      new Promise<AppsInventory>((resolve) => {
        finish = resolve;
      }),
    );
    const panel = mount(AppsPanel, { props: { context: context(snapshot(0)) } });
    await panel.get('[data-testid=sc-apps-scan]').trigger('click');
    await panel.setProps({ context: { ...context(snapshot(0)), revision: 2 } });
    finish(inventory(source()));
    await flushPromises();
    expect(panel.text()).not.toContain('Atlas');
    panel.unmount();
  });
});
