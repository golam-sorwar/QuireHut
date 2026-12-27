import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils';
import { vi, it, expect, afterEach } from 'vitest';
import type { AppObservation } from '@/bindings/AppObservation';
import type { AppsInventory } from '@/bindings/AppsInventory';
import type { AppLocation } from '@/bindings/AppLocation';
import type { SystemCareContext } from '@/lib/system-care/contract';
import { appSummary } from '@/lib/system-care/apps/summary';
import { compareInventory, canTryLogin } from '@/lib/system-care/apps/inventory';
import { groupApps } from '@/lib/system-care/apps/profile';
import AppInventoryReview from '@/components/system-care/apps/AppInventoryReview.vue';

const read = vi.hoisted(() => vi.fn());
vi.mock('@/lib/bridge', async (real) => ({ ...(await real<typeof import('@/lib/bridge')>()), call: read }));
enableAutoUnmount(afterEach);
afterEach(() => {
  read.mockReset();
});

function entry(name: string, patch: Partial<AppObservation> = {}): AppObservation {
  return { name, version: null, modified: null, token: 'token-' + name, ...patch };
}
function source(entries: AppObservation[], patch: Partial<AppLocation> = {}): AppLocation {
  return { kind: 'app', label: 'Applications', account: true, state: 'checked', skipped: 0, entries, ...patch };
}
function context(...sources: AppLocation[]): SystemCareContext {
  const checkedApps: AppsInventory = { observedAt: 100, sources };
  return {
    visible: true,
    revision: 1,
    tabId: 'desk',
    busy: false,
    error: '',
    snapshot: null,
    folder: null,
    checkedApps,
    inventory: 'app',
  };
}

it('counts installations once, separates built-ins, and leaves helpers and drivers out of the totals', () => {
  const snapshot = context(
    source([
      entry('Draw'),
      entry('Draw', { version: '2' }),
      entry('Editor', { category: 'web' }),
      entry('Uninstall Draw', { category: 'helper' }),
    ]),
    source([entry('Safari')], { label: 'System applications' }),
    source([], { label: 'Downloads', state: 'unavailable' }),
    source([entry('driver')], { label: 'Services and drivers', kind: 'background' }),
  );
  expect(appSummary(snapshot.checkedApps)).toMatchObject({ apps: 2, system: 1, background: 0, appGaps: 1 });
  const rows = compareInventory(snapshot.checkedApps!, null).filter((r) => r.source.kind === 'app');
  expect(groupApps(rows, 'name').map((r) => r.name)).toEqual(['Draw', 'Editor', 'Safari']);
});
it('shows uncertain counts, view-only discoveries, stores and measurements without granting removal', async () => {
  read.mockResolvedValueOnce([{ token: 'token-Draw', sizeBytes: 2 * 1024 ** 2 }]);
  const panel = mount(AppInventoryReview, {
    props: {
      context: context(
        source([
          entry('Draw', { measure: true, viewOnly: true, origin: 'Windows package' }),
          entry('Editor', { category: 'web' }),
        ]),
        source([], { label: 'Desktop', state: 'limited' }),
      ),
    },
  });
  await flushPromises();
  expect(panel.get('[data-testid=sc-app-answer]').text()).toContain('At least 2 apps');
  expect(panel.find('[data-testid=sc-app-review]').exists()).toBe(false);
  expect(panel.text()).toContain('Not recorded');
  expect(panel.text()).not.toContain('Measuring');
  expect(panel.text()).not.toContain('token-');
  expect(read.mock.calls).toEqual([['careAppFacts', { tokens: ['token-Draw'] }]]);
  await panel
    .findAll('.app-chip')
    .find((b) => b.text() === 'Web apps')!
    .trigger('click');
  expect(panel.get('.preview h3').text()).toBe('Editor');
});
it('scales beyond the old page size and keeps a searchable result near the end', async () => {
  const entries = Array.from({ length: 600 }, (_, id) => entry('Tool ' + id));
  const panel = mount(AppInventoryReview, { props: { context: context(source(entries)) } });
  await flushPromises();
  expect(panel.text()).toContain('600 apps');
  expect(panel.find('[aria-label="Next results"]').exists()).toBe(false);
  await panel.get('input[type=search]').setValue('Tool 599');
  expect(panel.get('.preview h3').text()).toBe('Tool 599');
});
it('never offers an off or hidden login entry as an opt-out trial and reports state changes', () => {
  for (const login of ['disabled', 'hidden']) {
    const now = context(source([entry('Editor', { login })], { kind: 'startup' }));
    const previous = context(source([entry('Editor', { login: 'enabled' })], { kind: 'startup' }));
    const row = compareInventory(now.checkedApps!, previous.checkedApps!)[0]!;
    expect(row.change).toBe('Details changed');
    expect(canTryLogin(row)).toBe(false);
  }
});
it('shows only explicit login owner records and their recorded state', async () => {
  const panel = mount(AppInventoryReview, {
    props: {
      context: context(
        source([entry('News')]),
        source([entry('Notifications', { login: 'disabled', owner: 'News', viewOnly: true })], {
          kind: 'startup',
          label: 'Login items inside apps',
        }),
      ),
    },
  });
  await flushPromises();
  await panel.get('[data-testid=sc-app-page-startup]').trigger('click');
  const group = panel.get('[aria-label="Included login items"]');
  expect(group.text()).toContain('Notifications');
  expect(group.text()).toContain('Off');
  expect(read).not.toHaveBeenCalled();
});
it('separates disabled, hidden and unknown login registrations and never treats them as active', async () => {
  const panel = mount(AppInventoryReview, {
    props: {
      context: {
        ...context(
          source([entry('Chat', { login: 'enabled' }), entry('Editor', { login: 'disabled' })], {
            kind: 'startup',
            label: 'Run',
          }),
          source([entry('Reminders', { login: 'hidden' }), entry('Task', { viewOnly: true })], {
            kind: 'startup',
            label: 'Scheduled logons',
            account: false,
          }),
        ),
        inventory: 'startup',
      },
    },
  });
  await flushPromises();
  expect(panel.get('[data-testid=sc-app-answer]').text()).toContain('At least 4 login entries');
  const controls = panel.get('[aria-label="Login status"]');
  for (const [label, name] of [
    ['Off', 'Editor'],
    ['Hidden', 'Reminders'],
    ['Status unknown', 'Task'],
  ] as const) {
    await controls
      .findAll('button')
      .find((b) => b.text().startsWith(label))!
      .trigger('click');
    expect(panel.get('.preview h3').text()).toBe(name);
    expect(panel.find('[data-testid=sc-try-login]').exists()).toBe(false);
  }
  await panel.get('input[type=search]').setValue('Chat');
  expect(panel.get('.preview h3').text()).toBe('Chat');
  expect(read).not.toHaveBeenCalled();
});
it('sends a reveal capability instead of exposing a filename or granting uninstall', async () => {
  const panel = mount(AppInventoryReview, {
    props: { context: context(source([entry('Packaged tool', { viewOnly: true, revealToken: 'private-capability' })])) },
  });
  await flushPromises();
  expect(panel.find('[data-testid=sc-app-review]').exists()).toBe(false);
  expect(panel.html()).not.toContain('private-capability');
  await panel.get('[data-testid=sc-app-reveal]').trigger('click');
  await flushPromises();
  expect(read.mock.calls).toEqual([['careAppReveal', { token: 'private-capability' }]]);
});
