#!/usr/bin/env node
/**
 * Runs an earlier published version on a copy of what a newer version wrote, on Linux:
 *
 *   node tests/ui/old-version.mjs --old 1.4.0 --new target/debug/ff-harness
 *   node tests/ui/old-version.mjs --old 1.3.2 --new 1.4.0 --report /tmp/old-version.json
 *
 * --old and --new each take a published version, a .deb or a program. A version is downloaded and compared with
 * its pinned checksum list. Nothing is installed, and every profile is made up and lives in a temporary folder.
 * A packaged program needs xvfb-run, dbus-run-session, xdotool and WebKitWebDriver
 * (package webkitgtk-webdriver).
 */
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, relative, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { downloadInstaller } from '../../scripts/installer-download.mjs';
import { manifests } from '../fixtures/upgrade.mjs';
import { lost } from '../fixtures/records.mjs';
import { startHarness } from './harness.mjs';
import { findDriver, isolated, startPackaged } from './webdriver.mjs';

const root = resolve(import.meta.dirname, '../..');
const { values: asked } = parseArgs({
  options: { old: { type: 'string' }, new: { type: 'string' }, driver: { type: 'string' }, report: { type: 'string' } },
});
assert.ok(asked.old && asked.new, 'Name both versions: --old 1.4.0 --new target/debug/ff-harness');
assert.equal(process.platform, 'linux', 'This check runs the Linux packages');

/**
 * What a published version is known to lose: the file, the places in it, and why. Such a version can no longer be
 * changed, so docs/limitations-reference.md says it. Every other loss fails the check.
 */
const settingsKnown = new Set();
const laterDraft = ['api-draft.json', /./, 'New API work replaces an unsaved API project of a later format.'];
const laterVisit = ['history.json', /^\[\d+\]$/, 'It starts a new list when it cannot read an entry.'];
const known = {
  '1.3.2': [
    [
      'settings.json',
      { test: (at) => !settingsKnown.has(at.split('.')[0]) },
      'It keeps only the settings it knows. Those of a later version go back to their start values.',
    ],
    ['spreadsheets.json', /^\[\d+\](\.fromLater)?$/, 'It keeps one record of each spreadsheet, and only the fields it knows.'],
    laterDraft,
    laterVisit,
  ],
  '1.4.0': [laterDraft, laterVisit],
};

const work = realpathSync(mkdtempSync(join(tmpdir(), 'quirehut-old-version-')));
const results = [];
const tell = (state, what, detail = '') => {
  results.push({ state, what, detail });
  console.log(`${state.padEnd(7)} ${what}${detail && ` — ${detail}`}`);
};

async function prepare(name, spec) {
  const fetched = manifests[spec] && (await downloadInstaller('linux-x64', spec, '.deb'));
  let program = resolve(fetched || spec);
  assert.ok(existsSync(program), `${spec} is neither a pinned version nor a file`);
  if (program.endsWith('.deb')) {
    const folder = join(work, name);
    mkdirSync(folder);
    execFileSync('dpkg-deb', ['-x', program, folder]);
    if (fetched) rmSync(dirname(fetched), { recursive: true });
    program = join(folder, 'usr/bin/QuireHut');
  }
  const harness = basename(program) === 'ff-harness';
  const version = harness
    ? JSON.parse(readFileSync(join(root, 'apps/desktop/package.json'), 'utf8')).version
    : execFileSync(join(program, '../quirehut-cli'), ['--version'], { encoding: 'utf8' }).trim().split(' ')[1];
  const sha256 = createHash('sha256').update(readFileSync(program)).digest('hex');
  console.log(`${name}: ${version}${harness ? ' (this checkout, through the test server)' : ''}, ${sha256}`);
  return { program, harness, version, sha256 };
}

const profile = join(work, 'profile');
const own = (kind) => join(profile, kind, 'studio.foliofern.desktop');
const config = own('config');
const home = join(profile, 'home');
let driver;

/** The program with this profile. The test server wants both folders under one roof, so they move there and back. */
async function start({ program, harness }, files = []) {
  if (!harness) return startPackaged(program, profile, { driver, files });
  const state = join(profile, 'server');
  mkdirSync(state, { recursive: true });
  for (const kind of ['config', 'cache']) if (existsSync(own(kind))) renameSync(own(kind), join(state, kind));
  const { server, request } = await startHarness(program, join(root, 'apps/desktop/dist'), state, 4870, {
    cwd: home,
    env: { ...isolated(profile), FF_PROGRAMS: '' },
  });
  if (files.length) await request('/open', files);
  return {
    kind: 'harness',
    call: async (command) => {
      const reply = await request('/call', command);
      const value = await reply.json();
      return reply.ok ? { value } : { refused: value };
    },
    /** The test server answers its next dialog with what it was given. */
    choose: async (command, path) => {
      await request('/shell', [path]);
      return (await request('/call', command)).json();
    },
    async stop() {
      const gone = new Promise((ok) => server.once('exit', ok));
      server.kill();
      await gone;
      for (const kind of ['config', 'cache']) {
        mkdirSync(join(profile, kind), { recursive: true });
        if (existsSync(join(state, kind))) renameSync(join(state, kind), own(kind));
      }
    },
  };
}
/** Runs a program on the profile and always ends it. */
async function using(which, does, files) {
  const app = await start(which, files);
  const run = async (command) => {
    const { value, refused } = await app.call(command);
    if (refused) throw new Error(`${command.do} ${command.ask?.act ?? ''} was refused: ${JSON.stringify(refused)}`);
    return value;
  };
  let answer;
  try {
    answer = await does({ ...app, run });
  } catch (e) {
    await (app.kill ?? app.stop)();
    throw e;
  }
  await app.stop();
  return answer;
}

const keep = (name) => cpSync(profile, join(work, name), { recursive: true, preserveTimestamps: true });
const putBack = (name) => {
  rmSync(profile, { recursive: true });
  cpSync(join(work, name), profile, { recursive: true, preserveTimestamps: true });
};
// Window places, locks, caches of the web view and the mail database change with every start.
const passing = /(^|\/)(window[^/]*\.json|.*\.lock|.*-(wal|shm)|.*\.sqlite)$/;
function files(from = profile) {
  const found = {};
  for (const start of [join(from, 'config', 'studio.foliofern.desktop'), join(from, 'home')])
    for (const entry of existsSync(start) ? readdirSync(start, { recursive: true, withFileTypes: true }) : []) {
      if (!entry.isFile()) continue;
      const path = join(entry.parentPath, entry.name);
      const name = relative(start, path);
      if (!passing.test(name) && !name.split('/').some((part) => ['.cache', '.config', '.local'].includes(part)))
        found[name] = readFileSync(path);
    }
  return found;
}

const orders = join(home, 'Orders.csv');
const other = join(home, 'Visits.csv');
const notebook = join(home, 'Notebook');
const saved = join(home, 'Visits.quirehut-api.json');
const noteFile = (title, text) => ({
  id: '',
  title,
  tags: ['made-up'],
  pinned: false,
  links: [],
  text,
  revision: '',
  modified: 0,
});
const reminder = (id, title) => ({
  id,
  title,
  date: '2099-04-04',
  time: null,
  zone: 'UTC',
  repeat: 'once',
  note: null,
  state: 'waiting',
  laterUntil: null,
  shown: [],
});
const view = (id, name) => ({
  views: { 'Orders.csv': [{ id, name, filters: [{ col: 1, op: 'equals', value: 'Rome' }], sort: [] }] },
});
const project = (name, extra = {}) => ({
  format: 2,
  name,
  environments: [{ name: 'Local', variables: [] }],
  requests: [
    { name: 'Visits', method: 'GET', address: 'http://127.0.0.1:9/visits', query: [], headers: [], body: '', format: 'text' },
  ],
  samples: { seed: 1, tables: [] },
  routes: [],
  ...extra,
});
const recipe = (degrees) => ({
  version: 1,
  input: 'image',
  steps: [{ op: 'rotate', degrees }],
  output: { name: '{stem}.{ext}', conflict: 'number' },
});

const api = (act, more = {}) => ({ do: 'apiStudio', ask: { act, ...more } });
const book = (act, more = {}) => ({ do: 'notebook', ask: { act, ...more } });
const remind = (act, more = {}) => ({ do: 'reminders', ask: { act, ...more } });
const sheet = async (app, path, act, data) => {
  const item = (await app.run({ do: 'history' })).find((h) => h.name === basename(path));
  assert.ok(item?.file, `${basename(path)} is not in the history`);
  return { do: 'runTool', kind: 'sheet.kept', handles: [item.file.handle], params: { act, ...(data && { data }) } };
};
/** One finished exchange with the local test server, so that the history of requests has a row. */
async function exchange(app) {
  const { port } = await app.run(
    api('start', {
      port: 0,
      routes: [{ method: 'GET', path: '/visits', status: 200, headers: [], body: '[]', delay: 0, table: null }],
      samples: { seed: 1, tables: [] },
    }),
  );
  const [request] = project('').requests;
  await app.run(api('send', { request: { ...request, address: `http://127.0.0.1:${port}/visits` }, secrets: [] }));
  await app.run(api('stop'));
}
const found = async (path) => (await waitFor(() => existsSync(path))) || assert.fail(`${path} was not written`);
async function waitFor(check) {
  for (let i = 0; i < 40; i++) {
    if (await check()) return true;
    await new Promise((ok) => setTimeout(ok, 250));
  }
  return false;
}
const opened = (app, path) =>
  waitFor(async () => (await app.run({ do: 'history' })).some((h) => h.name === basename(path) && h.file));

/** What a version gives to its page about the made-up records. */
async function facts(app) {
  const { notes } = await app.run(book('list'));
  const texts = {};
  for (const { id, title } of notes) texts[title] = (await app.run(book('read', { id }))).text;
  return {
    settings: await app.run({ do: 'settings' }),
    history: (await app.run({ do: 'history' })).map((h) => h.name).sort(),
    notes: texts,
    reminders: await app.run(remind('list')),
    view: (await app.run(await sheet(app, orders, 'read'))).data,
    recipes: (await app.run({ do: 'recipes' })).recipes.map((r) => r.name).sort(),
    requests: (await app.run(api('history'))).entries.length,
  };
}

/** `meant` names the places that this check changed on purpose. */
function compare(what, before, after, meant = []) {
  for (const name of Object.keys(before).sort()) {
    if (after[name]?.equals(before[name])) {
      tell('same', `${what}: ${name}`);
      continue;
    }
    const gone = lost(before[name], after[name]).filter((at) => !meant.some((m) => m.test(`${name} ${at}`)));
    const why = (at) => known[old.version]?.find(([file, places]) => file === name && places.test(at))?.[2];
    const told = gone.filter(why);
    const bad = gone.filter((at) => !why(at));
    if (!gone.length) tell('kept', `${what}: ${name}`, 'written again, with every earlier record');
    if (told.length) tell('KNOWN', `${what}: ${name}`, `${told.join(', ')}. ${why(told[0])}`);
    if (bad.length) tell('LOST', `${what}: ${name}`, bad.join(', '));
  }
}

let old, next;
try {
  old = await prepare('old', asked.old);
  next = await prepare('new', asked.new);
  if (!old.harness || !next.harness) driver = findDriver(asked.driver && resolve(asked.driver));

  // 1. The earlier version writes a profile through its own commands.
  mkdirSync(notebook, { recursive: true });
  mkdirSync(config, { recursive: true });
  writeFileSync(orders, 'City,Guests\nRome,4\nBerlin,2\nRome,1\n');
  writeFileSync(other, 'City,Guests\nOslo,7\n');
  // Only the choice of the folder goes through a dialog of the system.
  writeFileSync(join(config, 'notebook.json'), JSON.stringify(notebook));
  await using(
    old,
    async (app) => {
      const now = await app.run({ do: 'settings' });
      for (const name of Object.keys(now)) settingsKnown.add(name);
      await app.run({
        do: 'setSettings',
        settings: { ...now, theme: 'dark', units: 'in', keepRecents: true, keepUnsaved: true },
      });
      assert.ok(await opened(app, orders), 'the spreadsheet was not opened');
      await app.run(await sheet(app, orders, 'save', view('{00000000-0000-4000-8000-000000000001}', 'Only Rome')));
      await app.run(book('save', { note: noteFile('First note', 'Written by the earlier version.\n') }));
      await app.run(remind('save', { reminder: reminder('first', 'Look at the first note') }));
      await app.run({ do: 'saveRecipe', name: 'Turn 90', recipe: recipe(90) });
      await exchange(app);
      await app.run(api('draft', { project: project('Before the update') }));
    },
    [orders],
  );
  await found(join(config, 'api-draft.json'));
  keep('before-update');

  // 2. The newer version opens it, reads everything, and adds its own.
  const untouched = {};
  const upgraded = await using(next, async (app) => {
    const seen = await facts(app);
    const draft = await app.run(api('recover'));
    assert.equal(seen.settings.theme, 'dark');
    assert.equal(seen.settings.units, 'in');
    assert.deepEqual(Object.keys(seen.notes), ['First note']);
    assert.deepEqual(seen.reminders, [reminder('first', 'Look at the first note')]);
    assert.equal(seen.view.views['Orders.csv'][0].name, 'Only Rome');
    assert.deepEqual(seen.recipes, ['Turn 90']);
    assert.equal(seen.requests, 1);
    assert.equal(draft?.name, 'Before the update');
    tell('ok', `${next.version} read everything that ${old.version} wrote`);
    const settings = { ...seen.settings, careAutoReleaseDays: 30, careSaveMap: true };
    if (settings.capture) settings.capture = { ...settings.capture, cardSeconds: 9 };
    await app.run({ do: 'setSettings', settings });
    await app.run(book('save', { note: noteFile('Second note', 'Written by the newer version.\n') }));
    await app.run(remind('save', { reminder: reminder('second', 'Look at the second note') }));
    await app.run({ do: 'saveRecipe', name: 'Turn 180', recipe: recipe(180) });
    await exchange(app);
    const check = { kind: 'status', field: '', value: '200' };
    const later = draft.format === 3 || (draft.requests[0].checks ?? null) !== null;
    const [first] = project('').requests;
    const mine = later
      ? project('After the update', { format: 3, requests: [{ ...first, checks: [check] }] })
      : project('After the update', { checks: [[check]] });
    await app.run(api('draft', { project: mine }));
    // These records exist only in some versions. One that is missing is said, never assumed.
    const id = '00000000-0000-4000-8000-000000000002';
    for (const [name, command] of [
      [
        'linked-data.json',
        {
          do: 'linkedData',
          ask: {
            act: 'keep',
            key: id,
            snapshot: { id, taken: 1740000000000, source: { name: 'Orders.csv' }, rows: [['City'], ['Rome']] },
          },
        },
      ],
      [
        'last-tabs.json',
        { do: 'lastTabs', ask: { act: 'keep', day: '2026-01-02', tabs: [{ kind: 'tool', tool: 'merge', title: 'Merge' }] } },
      ],
    ]) {
      const { refused } = await app.call(command);
      if (
        refused ||
        !(await waitFor(() => existsSync(join(app.kind === 'harness' ? join(profile, 'server/config') : config, name))))
      )
        tell('absent', `${next.version} did not write ${name}`, refused?.detail?.split(',')[0] ?? refused?.code ?? '');
    }
    const { grant } = await app.choose({ do: 'pickSave', name: basename(saved) }, saved);
    await app.run(api('save', { grant, project: mine }));
    const { book: open } = await app.run(book('preferences'));
    const { token } = await app.run(book('previewBackup', { book: open }));
    const to = await app.choose({ do: 'pickSave', name: 'Notebook backup.zip' }, join(home, 'Notebook backup.zip'));
    await app.run(book('backup', { token, grant: to.grant }));
    return { facts: await facts(app), draft: await app.run(api('recover')) };
  });
  keep('from-new');
  Object.assign(untouched, files());
  tell('ok', `${next.version} wrote`, Object.keys(untouched).sort().join(', '));

  // 3. The earlier version only looks at the copy.
  await using(old, async (app) => {
    const seen = await facts(app);
    assert.deepEqual(Object.keys(seen.notes).sort(), ['First note', 'Second note']);
    assert.equal(seen.reminders.length, 2);
    assert.equal(seen.view.views['Orders.csv'][0].name, 'Only Rome');
    assert.deepEqual(seen.recipes, ['Turn 180', 'Turn 90']);
    tell('ok', `${old.version} reads the notes, reminders, views, recipes and files that ${next.version} wrote`);
    tell('seen', `${old.version} shows ${seen.requests} of ${upgraded.facts.requests} past requests`);
    const { value, refused } = await app.call(api('recover'));
    tell(
      'seen',
      `${old.version} ${value ? 'offers' : 'does not offer'} the unsaved API project of ${next.version}`,
      refused?.detail ?? '',
    );
    for (const [screen, inside, sign] of [
      ['Notes & Reminders', undefined, 'Second note'],
      ['Spreadsheet Studio', undefined, 'Spreadsheet Studio'],
      ['History', undefined, 'Orders.csv'],
      // Last, because its question about unsaved work covers the window.
      ['Developer Tools', 'API Studio', value ? 'Recover unsaved work?' : 'API Studio'],
    ]) {
      const shown = await app.screen?.(screen, inside);
      if (shown) assert.ok(shown.includes(sign), `${inside ?? screen} does not show “${sign}”:\n${shown}`);
      if (shown && inside && refused && !shown.includes('Could not load recovery'))
        tell('seen', `${old.version} opens API Studio without a word about the unsaved project it cannot read`);
    }
    if (app.screen) tell('ok', `${old.version} opened Notes & Reminders, Spreadsheet Studio, History and API Studio`);
  });
  compare('only looking', untouched, files());

  // 4. The earlier version works in another copy, then the newer version comes back.
  putBack('from-new');
  await using(
    old,
    async (app) => {
      const settings = await app.run({ do: 'settings' });
      await app.run({ do: 'setSettings', settings: { ...settings, theme: 'light' } });
      await app.run(book('save', { note: noteFile('Third note', 'Written after going back.\n') }));
      const second = (await app.run(book('list'))).notes.find((n) => n.title === 'Second note');
      const note = await app.run(book('read', { id: second.id }));
      await app.run(book('save', { note: { ...note, text: `${note.text}Changed after going back.\n` } }));
      await app.run(remind('save', { reminder: reminder('third', 'Look at the third note') }));
      await app.run({ do: 'saveRecipe', name: 'Turn 270', recipe: recipe(270) });
      await app.run(
        await sheet(app, orders, 'save', {
          ...view('{00000000-0000-4000-8000-000000000001}', 'Only Rome'),
          numbers: { decimal: ',', group: '.', dates: 'd.m.y' },
        }),
      );
      await exchange(app);
      assert.ok(await opened(app, saved), 'the API project was not opened');
      const { handle } = (await app.run({ do: 'history' })).find((h) => h.name === basename(saved)).file;
      const { value, refused } = await app.call(api('open', { handle }));
      tell(
        'seen',
        `${old.version} ${value ? 'opens' : 'does not open'} the saved API project of ${next.version}`,
        refused?.detail ?? '',
      );
    },
    [saved],
  );
  compare('working', untouched, files(), [
    /^settings\.json theme$/,
    /^Notebook\/Second note\.md /,
    /^history\.json \[\d+\]\.(id|at|what)$/,
  ]);
  await using(next, async (app) => {
    const seen = await facts(app);
    assert.equal(seen.settings.theme, 'light');
    assert.deepEqual(Object.keys(seen.notes).sort(), ['First note', 'Second note', 'Third note']);
    assert.equal(seen.notes['Second note'], 'Written by the newer version.\nChanged after going back.\n');
    assert.deepEqual(
      seen.reminders.map((r) => r.id),
      ['first', 'second', 'third'],
    );
    assert.deepEqual(seen.recipes, ['Turn 180', 'Turn 270', 'Turn 90']);
    assert.deepEqual(await app.run(api('recover')), upgraded.draft, 'the unsaved API project changed');
    tell('ok', `${next.version} opened the profile again after ${old.version} had worked in it`);
  });

  // 5. The copy from before the update still works in the earlier version, whatever happened since.
  putBack('before-update');
  const start0 = files();
  await using(old, async (app) => {
    const seen = await facts(app);
    assert.deepEqual(Object.keys(seen.notes), ['First note']);
    assert.equal(seen.requests, 1);
    assert.equal((await app.run(api('recover'))).name, 'Before the update');
    tell('ok', `${old.version} opened the copy from before the update as it left it`);
  });
  compare('going back to the copy', start0, files());

  // 6. Records that the earlier version cannot know, and records that contradict each other.
  const json = (name) => JSON.parse(readFileSync(join(config, name), 'utf8'));
  const put = (name, value) => writeFileSync(join(config, name), typeof value === 'string' ? value : JSON.stringify(value));
  const strange = async (what, plant) => {
    putBack('from-new');
    plant();
    const before = files();
    await using(
      old,
      async (app) => {
        const attempts = [
          ['a setting', async () => ({ do: 'setSettings', settings: { ...(await app.run({ do: 'settings' })), units: 'mm' } })],
          ['a reminder', () => remind('save', { reminder: reminder('later', 'After going back') })],
          ['a view', () => sheet(app, orders, 'save', view('{00000000-0000-4000-8000-000000000003}', 'Another view'))],
          ['a recipe', () => ({ do: 'saveRecipe', name: 'Turn 270', recipe: recipe(270) })],
          ['a note', () => book('save', { note: noteFile('Third note', 'Written after going back.\n') })],
        ];
        if (what === 'unknown records')
          attempts.push(['unsaved API work', () => api('draft', { project: project('After going back') })]);
        assert.ok(await opened(app, other), 'the second spreadsheet was not opened');
        for (const [name, command] of attempts) {
          const reply = await Promise.resolve()
            .then(command)
            .then(app.call)
            .catch((e) => ({ refused: { detail: e.message } }));
          tell(
            reply.refused ? 'refused' : 'saved',
            `${what}: ${old.version} and ${name}`,
            reply.refused?.detail ?? reply.refused?.code ?? '',
          );
        }
        await exchange(app);
      },
      [orders, other],
    );
    // The new unit, the view that takes the place of another, and the time of a second visit.
    compare(what, before, files(), [
      /^settings\.json units$/,
      /^spreadsheets\.json \[0\]\.data\.views\./,
      /^history\.json \[\d+\]\.(id|at|what)$/,
    ]);
  };
  await strange('unknown records', () => {
    put('settings.json', { ...json('settings.json'), fromLater: { items: [1, 2, 3] } });
    put(
      'spreadsheets.json',
      json('spreadsheets.json').map((k) => ({ ...k, fromLater: ['kept'] })),
    );
    put(
      'reminders.json',
      json('reminders.json').map((r, i) => (i ? r : { ...r, fromLater: 'kept' })),
    );
    put('history.json', [
      ...json('history.json'),
      { id: 'later', path: join(home, 'Later.csv'), at: 1740000000, what: 'fromLater' },
    ]);
    put('api-draft.json', { ...json('api-draft.json'), format: 99, fromLater: true });
    put('recipes/From later.json', { version: 99, input: 'image', steps: [{ op: 'fromLater' }] });
    put('from-later.json', { format: 1, rows: ['kept'] });
    const header = { id: '4'.repeat(32), title: 'Later', tags: [], pinned: false, links: [], fromLater: true };
    writeFileSync(join(notebook, 'Later.md'), `---\nnote: ${JSON.stringify(header)}\n---\nA header of a later version.\n`);
  });
  await strange('contradicting records', () => {
    const [kept] = json('spreadsheets.json');
    put('spreadsheets.json', [kept, { ...kept, data: view('{00000000-0000-4000-8000-000000000004}', 'The other one') }]);
    const [first, ...rest] = json('reminders.json');
    put('reminders.json', [first, { ...first, title: 'The other one' }, ...rest]);
    const note = readFileSync(join(notebook, 'First note.md'), 'utf8');
    writeFileSync(join(notebook, 'First note (copy).md'), `${note}The same note, changed elsewhere.\n`);
  });

  // 7. What Clear history of the earlier version leaves behind.
  putBack('from-new');
  await using(old, (app) => app.run({ do: 'clearHistory' }));
  const left = Object.keys(files()).filter((name) => /^(api-history|linked-data|last-tabs|history|spreadsheets)/.test(name));
  tell('seen', `Clear history of ${old.version} leaves`, left.join(', ') || 'nothing');
} catch (e) {
  tell('FAILED', e.message);
  console.error(e);
}
const bad = results.filter((r) => ['LOST', 'FAILED'].includes(r.state));
if (asked.report)
  writeFileSync(asked.report, JSON.stringify({ at: new Date().toISOString(), old, new: next, results }, null, 2) + '\n');
if (!process.env.FF_KEEP) rmSync(work, { recursive: true, force: true });
else console.log(`Kept ${work}`);
console.log(bad.length ? `\n${bad.length} not right.` : `\n${old.version} ran on a copy of the data of ${next.version}.`);
process.exit(bad.length ? 1 : 0);
