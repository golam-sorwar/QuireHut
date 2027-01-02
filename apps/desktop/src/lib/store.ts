/** Application state shared by the views. Documents and results stay on the native side. */
import { isSpreadsheet } from '@/spreadsheet/open';
import { refreshFeatures } from './features';
import { settingsAt } from './components';
import { isDocument } from '@/documents/kinds';
import { acceptMonitor, background, loadMonitor } from '@/lib/system-care/maintenance/background';
import type { Capabilities } from '@/bindings/Capabilities';
import type { EarlierTab } from '@/bindings/EarlierTab';
import type { FfError } from '@/bindings/FfError';
import type { HistoryItem } from '@/bindings/HistoryItem';
import type { JobSnapshot } from '@/bindings/JobSnapshot';
import type { MarkdownChange } from '@/bindings/MarkdownChange';
import type { MarkdownOpened } from '@/bindings/MarkdownOpened';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { LastTabsAsk } from '@/bindings/LastTabsAsk';
import type { OpenTab } from '@/bindings/OpenTab';
import type { Operation } from '@/bindings/Operation';
import type { PlaceReview } from '@/bindings/PlaceReview';
import type { Session } from '@/bindings/Session';
import type { Unsaved } from '@/bindings/Unsaved';
import type { Settings } from '@/bindings/Settings';
import { computed, reactive, ref, shallowReactive, shallowRef, toRaw, watch, watchEffect } from 'vue';
import {
  asError,
  call,
  globalKeysTaken,
  listen,
  listenStudioHandoff,
  openBrowser,
  onVisit,
  windowDo,
  windowStays,
  type RecoveredWork,
  native,
} from './bridge';
import { mac } from './shortcuts';
import { explain, note } from './format';
import type { IconName } from './icons';
import { remembered } from './languages';
import { forget } from './tiles';
import { moving, refreshTransfers, transfers } from './transfers';
import { rememberOrigin } from './sendTo/route';
import { runningRequest, visualRequest } from './search';
import { carriedFile, decideOpen, directAction, type DocRef } from './navigate';
import type { DataTable, RecoveredReview } from './data';
import type { Studio } from './studio';
import { start as first, toolById, type Field, type Values } from './tools';

import type { PdfTask } from './pdfTask';
export const pdfChoices = ref<OpenedFile[]>([]);
export type Tab =
  | { id: string; kind: 'home' | 'tools' | 'batch' | 'history' | 'settings'; title: string }
  | { id: string; kind: 'tool'; title: string; tool: string; files: OpenedFile[]; values?: Values }
  | {
      id: string;
      kind: 'document';
      title: string;
      session: Session;
      file: OpenedFile;
      mode: string;
      visualSignature?: boolean;
      task?: PdfTask;
    };

const defaults: Settings = {
  theme: 'system',
  motion: 'system',
  language: 'en',
  units: 'mm',
  resource: 'auto',
  conflict: 'number',
  keepRecents: true,
  keepUnsaved: true,
  checkUpdates: false,
  downloadUpdates: false,
  favourites: [],
  author: 'Reviewer',
  shortcuts: {},
  sidebarCollapsed: false,
  ocrLanguages: ['eng'],
  sizes: [],
  looks: [],
  prints: [],
  ocrFavourites: [],
  ocrRecent: [],
  ocrProfile: 'any',
  clipEmail: { bytes: 20_000_000, height: 480 },
  clipMessaging: { bytes: 16_000_000, height: 720 },
  markdown: { mode: 'split', size: 15, leading: 1.6, width: 80, side: true, typewriter: false, focus: false },
  capture: {
    native: 'auto',
    card: true,
    cardCorner: 'bottom-right',
    cardSeconds: 5,
    cleanAfterDays: 0,
    searchText: false,
    storeTitles: true,
  },
  careReadings: [],
  careIgnored: [],
  careWarningChoice: undefined,
  careLoginReminder: undefined,
  careFolderChoice: undefined,
  careProtectedChoice: undefined,
  careAutoReleaseDays: undefined,
  keepCareTotals: false,
  careTotals: [],
  pins: [],
  homeSet: 'kept',
  spreadsheetNameSeen: true,
  suggestOpenActions: true,
  welcomeSeen: true,
};
export const settings = reactive<Settings>({ ...defaults });
export const capabilities = ref<Capabilities | null>(null);

const home: Tab = { id: 'home', kind: 'home', title: 'Home' };
export const tabs = reactive<Tab[]>([home]);
export const activeId = ref('home');
export const active = computed<Tab>(() => tabs.find((t) => t.id === activeId.value) ?? home);
export const documents = computed(() => tabs.filter((t): t is Extract<Tab, { kind: 'document' }> => t.kind === 'document'));

export interface Notice {
  id: number;
  title: string;
  text: string;
  tone: 'info' | 'error';
  action?: { label: string; run: () => void };
}
export const notices = reactive<Notice[]>([]);
let count = 0;
export function notify(
  title: string,
  text = '',
  tone: Notice['tone'] = 'info',
  action?: Notice['action'],
  stays = false,
  ms?: number,
): void {
  const id = ++count;
  notices.push({ id, title, text, tone, action });
  if (notices.length > 4) notices.shift();
  // A message that names files stays until the person has dealt with it.
  if (!stays) setTimeout(() => dismiss(id), ms ?? (tone === 'error' ? 12000 : 5000));
}
export function dismiss(id: number): void {
  const i = notices.findIndex((n) => n.id === id);
  if (i >= 0) notices.splice(i, 1);
}
export function report(e: unknown): void {
  const info = asError(e);
  if (info.code === 'cancelled') return;
  const x = explain(info);
  notify(x.title, x.next, 'error', undefined, x.stays);
}

export function show(kind: 'tools' | 'batch' | 'history' | 'settings' | 'home'): void {
  const now = active.value;
  if (
    (kind === 'home' || kind === 'tools') &&
    (now.kind === 'document' || (now.kind === 'tool' && now.tool === 'markdown-studio'))
  ) {
    originId.value = now.id;
    offerCurrent.value = true;
  }
  if (kind !== 'home' && kind !== 'tools') offerCurrent.value = false;
  const title = { tools: 'All tools', batch: 'Batch', history: 'History', settings: 'Settings', home: 'Home' }[kind];
  if (!tabs.some((t) => t.id === kind)) tabs.push({ id: kind, kind, title });
  activeId.value = kind;
}
/** The document named on Home and All Tools, when the person left one open. */
export const originId = ref('');
/** True while that name is on screen. A hidden document is never used. */
export const offerCurrent = ref(false);
export const currentOffer = computed(() => {
  if (!offerCurrent.value || !['home', 'tools'].includes(active.value.kind)) return null;
  const t = tabs.find((t) => t.id === originId.value);
  if (t?.kind === 'document') return { id: t.id, name: t.title, type: t.session.info.type, handle: t.file.handle };
  if (t?.kind === 'tool') return { id: t.id, name: t.title, type: 'markdown', handle: '' };
  return null;
});
export function chooseAnother(): void {
  offerCurrent.value = false;
}
/** The document offered by name on Home and All tools, as input for a typed request. */
export function offeredFiles(): OpenedFile[] {
  const id = currentOffer.value?.id;
  const t = tabs.find((t) => t.id === id);
  return t?.kind === 'document' ? [carryDocument(t)] : [];
}
/**
 * Sets the mode of an open PDF without remounting it.
 * Resolves false when pending text could not be kept. The recorded mode stays as it was.
 */
export const modeSetters = new Map<string, (mode: string) => void | Promise<boolean>>();
/** Image adjustments live in the studio, even after a copy has been saved. */
export const imageEdits = new Map<string, { changed: () => boolean; showExport: () => void; saved: () => string | undefined }>();
export const handovers = new Map<
  string,
  {
    scope?: () => { page: number; chosen: number[] };
    unfinished: () => boolean;
    ready: () => Promise<boolean>;
    markedOnly?: () => object | null;
    flushPosition?: () => Promise<void>;
  }
>();
/** Opens export for the Markdown document already on screen, including unsaved text. */
export const studioActions = new Map<string, { export: () => void }>();
function openMarkdownExport(): boolean {
  const here = active.value;
  const id =
    here.kind === 'tool' && here.tool === 'markdown-studio'
      ? here.id
      : currentOffer.value && tabs.some((t) => t.id === originId.value && t.kind === 'tool' && t.tool === 'markdown-studio')
        ? originId.value
        : '';
  const act = id ? studioActions.get(id) : undefined;
  if (!id || !act) return false;
  activeId.value = id;
  act.export();
  return true;
}
/** Set up a batch, or look at work that is already running. Both live in Batch. */
export const batchPane = ref<'setup' | 'running'>('setup');
export function showBatch(): void {
  if (activeId.value !== 'batch') batchPane.value = 'setup';
  show('batch');
}
export function showRunning(): void {
  batchPane.value = 'running';
  show('batch');
}
let next = 0;
const docRef = (t: Extract<Tab, { kind: 'document' }>): DocRef => ({
  id: t.id,
  handle: t.file.handle,
  type: t.session.info.type,
});
function focusMode(tab: Extract<Tab, { kind: 'document' }>, mode: string, visual = false): void {
  activeId.value = tab.id;
  if (!mode) return;
  const set = modeSetters.get(tab.id);
  // The editor applies the mode only after pending text is kept. A picture has no such step.
  if (set)
    void Promise.resolve(set(mode)).then((ok) => {
      if (visual && ok && tab.mode === 'add') tab.visualSignature = true;
    });
  else tab.mode = mode;
}
// Bind each handover to the bytes and any redaction choice reviewed before the tool loads.
const reviews = new WeakMap<OpenedFile, { id: string; version: number; marks?: object | null }>();
export function sourceProblem(file: OpenedFile): string {
  const review = reviews.get(toRaw(file));
  if (!review) return '';
  const tab = documents.value.find((t) => t.id === review.id && t.session.session === file.handle);
  if (!tab) return 'The document was closed. Open it again before continuing.';
  const edit = handovers.get(tab.id);
  if (edit?.unfinished() && (!review.marks || edit.markedOnly?.() !== review.marks))
    return 'Review the pending edits in the document and open this tool again.';
  if (tab.session.version !== review.version)
    return 'The document changed. Open this tool again from the document to refresh its preview.';
  return '';
}
/** The session the person is editing, never the copy first opened from disk. */
function carryDocument(tab: Extract<Tab, { kind: 'document' }>): OpenedFile {
  const file = carriedFile({
    handle: tab.session.session,
    name: tab.file.name,
    bytes: tab.session.bytes,
    info: tab.session.info,
  });
  reviews.set(file, { id: tab.id, version: tab.session.version, marks: handovers.get(tab.id)?.markedOnly?.() });
  return file;
}
/** An explicit file that is already open is the edited session, matched by handle only. */
function preferSessions(list: OpenedFile[]): OpenedFile[] {
  return list.map((f) => {
    const doc = sourceOf(f);
    return doc?.kind === 'document' ? carryDocument(doc) : f;
  });
}
function sourceOf(file: OpenedFile) {
  return documents.value.find((t) => file.handle && (file.handle === t.file.handle || file.handle === t.session.session));
}
export function editedImage(files: OpenedFile[]) {
  for (const f of files) {
    const source = sourceOf(f);
    if (!source) continue;
    const edits = imageEdits.get(source.id);
    if (!edits?.changed()) continue;
    activeId.value = source.id;
    edits.showExport();
    notify(
      'Save a copy with your edits first',
      'Then choose that copy in the next tool. The original does not include these edits.',
    );
    return true;
  }
  return false;
}
/** Only carry a saved result while it still matches every adjustment in the studio. */
function savedImage(files: OpenedFile[], next: (file: OpenedFile) => void) {
  const source = files.length === 1 && files[0] && sourceOf(files[0]);
  if (!source) return false;
  const edits = imageEdits.get(source.id);
  const handle = edits?.changed() && edits.saved();
  if (!handle) return false;
  const origin = activeId.value;
  void openResult(
    handle,
    () => activeId.value === origin && imageEdits.get(source.id)?.saved() === handle,
    (file) => {
      if (file.info?.type !== 'image') return false;
      next(file);
      return true;
    },
  );
  return true;
}
function prepareSources(files: OpenedFile[], next: (current: OpenedFile[]) => void) {
  const sources = [...new Set(files.map(sourceOf).filter((x) => !!x))];
  const pending = sources.filter((x) => handovers.get(x.id)?.unfinished());
  if (!pending.length) return false;
  void (async () => {
    for (const source of pending) {
      if (!documents.value.includes(source)) return;
      activeId.value = source.id;
      if (!(await handovers.get(source.id)?.ready()) || activeId.value !== source.id) return;
    }
    if (sources.every((x) => documents.value.includes(x)))
      next(
        files.map((f) => {
          const source = sourceOf(f);
          return source ? carryDocument(source) : f;
        }),
      );
  })().catch(report);
  return true;
}
export function changePdfTask(id: string, next?: PdfTask, after?: () => void) {
  const doc = documents.value.find((d) => d.id === id);
  if (!doc) return;
  const previous = doc.task;
  const apply = () => {
    if (activeId.value !== id || previous !== doc.task) return;
    doc.task = next;
    after?.();
  };
  if (previous?.guard) previous.guard(apply);
  else apply();
}

/** Opens a tool with files and, where a form is concerned, values already filled in. */
export function openTool(tool: string, files: OpenedFile[] = [], values: Values = {}, finished = false): void {
  const t = toolById(tool);
  if (!t) return;
  if (locked.value || closing.value) return;
  if (tool === 'browser') {
    void openBrowser().catch(() => notify('Browser could not open. Check Manage Features in Settings.'));
    return;
  }
  if (tool === 'markdown-to-pdf' && !files.length && openMarkdownExport()) return;
  const documents = tabs.flatMap((tab) => (tab.kind === 'document' ? [docRef(tab)] : []));
  const activeTab = active.value;
  const origin = documents.find((d) => d.id === originId.value) ?? null;
  const decision = decideOpen(
    {
      view: t.view,
      mode: t.view === 'document' ? (values.find === true ? 'find' : t.mode) : undefined,
      panel: t.view === 'image' ? t.panel : undefined,
      kinds: t.kinds,
    },
    {
      active:
        activeTab.kind === 'document'
          ? { kind: 'document', id: activeTab.id, handle: activeTab.file.handle, type: activeTab.session.info.type }
          : { kind: activeTab.kind, id: activeTab.id },
      origin,
      offerCurrent: !!currentOffer.value,
      documents,
      files: files.map((f) => ({ handle: f.handle })),
      held: locked.value !== null || closing.value !== null,
    },
  );
  if (decision.do === 'stay') return;
  if (decision.do === 'batch') {
    showBatch();
    return;
  }
  if (decision.do === 'switch') {
    const tab = tabs.find((x) => x.id === decision.tabId);
    if (tab?.kind === 'document') {
      activeId.value = tab.id;
      changePdfTask(tab.id, undefined, () => focusMode(tab, decision.mode, values.visualSignature === true));
    }
    return;
  }
  if (decision.do === 'pick' || decision.do === 'open-files') {
    const mode =
      decision.do === 'open-files'
        ? decision.mode
        : t.view === 'document'
          ? values.find === true
            ? 'find'
            : t.mode
          : t.view === 'image'
            ? t.panel
            : '';
    void (async () => {
      try {
        await openFiles(
          files.length ? files : await call('pickFiles', { many: true, kinds: t.kinds }),
          mode,
          false,
          values.visualSignature === true,
        );
      } catch (e) {
        report(e);
      }
    })();
    return;
  }
  const from = decision.filesFrom ? tabs.find((x) => x.id === decision.filesFrom) : undefined;
  const input =
    tool === 'system-care' || (tool === 'pdf-studio' && values.start)
      ? []
      : files.length
        ? files
        : from?.kind === 'document'
          ? [carryDocument(from)]
          : [];
  if (tool === 'pdf-studio' && input.length) {
    const doc = sourceOf(input[0]!);
    if (doc && doc.session.info.type === 'pdf') activeId.value = doc.id;
    else void openFiles(input);
    return;
  }
  if (tool === 'capture' && !files.length) {
    const open = tabs.find((x) => x.kind === 'tool' && x.tool === tool);
    if (open) {
      activeId.value = open.id;
      return;
    }
  }
  if (savedImage(input, (file) => openTool(tool, [file], values))) return;
  if (editedImage(input)) return;
  if (!finished && prepareSources(input, (current) => openTool(tool, current, values, true))) return;
  const chosen = preferSessions(input);
  const source = chosen.length === 1 && sourceOf(chosen[0]!);
  if (
    source &&
    source.session.info.type === 'pdf' &&
    (tool === 'convert-pdf' || (t.pdf && t.view === 'form' && t.kinds.includes('pdf')))
  ) {
    activeId.value = source.id;
    const scope = handovers.get(source.id)?.scope?.();
    const selected = scope?.chosen.length ? [...scope.chosen].sort((a, b) => a - b).map((n) => n + 1) : [];
    const defaults: Values = {};
    if (tool === 'split' && selected.length) {
      defaults.by = 'ranges';
      defaults.ranges = selected.join('; ');
    }
    if (scope && t.view === 'form') {
      for (const f of t.fields) {
        if (f.key === 'pages' && f.type === 'pages' && (selected.length || tool === 'extract' || tool === 'remove-pages'))
          defaults.pages = selected.length ? selected.join(', ') : String(scope.page + 1);
        if (f.key === 'page' && f.type === 'number') defaults.page = scope.page + 1;
      }
    }
    changePdfTask(source.id, { tool, files: chosen, values: { ...defaults, ...values }, serial: ++routeSerial });
    return;
  }
  const same = tabs.find(
    (x) =>
      x.kind === 'tool' &&
      x.tool === tool &&
      !x.files.length &&
      !chosen.length &&
      (!Object.keys(values).length || tool === 'pdf-studio') &&
      // Its start page may have become a document since.
      (tool !== 'markdown-studio' || x.title === t.name),
  );
  if (same?.kind === 'tool') {
    if (Object.keys(values).length) same.values = { ...same.values, ...values };
    activeId.value = same.id;
    return;
  }
  // A workspace that is already open keeps its draft and only changes panel.
  const open = tabs.find((x) => x.kind === 'tool' && x.tool === tool && !chosen.length);
  if (
    open?.kind === 'tool' &&
    (tool === 'notes' ||
      tool === 'files' ||
      tool === 'developer-tools' ||
      tool === 'data-studio' ||
      tool === 'capture' ||
      tool === 'system-care')
  ) {
    if (Object.keys(values).length) open.values = { ...open.values, ...values };
    activeId.value = open.id;
    return;
  }
  const id = `tool-${++next}`;
  const title = chosen.length === 1 ? chosen[0]!.name : chosen.length > 1 ? `${chosen.length} files` : t.name;
  tabs.push({
    id,
    kind: 'tool',
    title,
    tool,
    files: chosen,
    values,
  });
  activeId.value = id;
}
export function manageFeatures() {
  settingsAt.value = 'Manage Features';
  show('settings');
}

/** Search that names a panel inside a workspace opens that panel. */
let routeSerial = 0;
export function openReminder(noteId: string): void {
  openTool('notes', [], { action: 'read', noteId, routeSerial: ++routeSerial });
}
/** A place in Computer Care, for the tray, a system message and a warning in the window. */
function openCare(section: string) {
  openTool('system-care', [], { section, routeSerial: ++routeSerial });
}
export function openSearched(query: string, toolId?: string): void {
  if (toolId === 'batch' && runningRequest(query)) return showRunning();
  if (toolId === 'add-content' && visualRequest(query)) return openTool(toolId, [], { visualSignature: true });
  const direct = directAction(query);
  // Another row that was chosen on purpose wins over what the words name.
  if (direct && (!toolId || toolId === direct.tool)) {
    openTool(direct.tool, [], { ...direct.values, routeSerial: ++routeSerial });
    return;
  }
  if (toolId) openTool(toolId);
}
export function togglePin(id: string): void {
  const pins = settings.pins.includes(id) ? settings.pins.filter((x) => x !== id) : [...settings.pins, id];
  void saveSettings({ pins });
}

/** Shows the steps of a typed request together with the files it will work on. */
export function openCommand(text: string, option: number, files: OpenedFile[]): void {
  if (locked.value || closing.value || savedImage(files, (file) => openCommand(text, option, [file])) || editedImage(files))
    return;
  const launch = (current: OpenedFile[]) => {
    const id = `tool-${++next}`;
    tabs.push({ id, kind: 'tool', title: text, tool: 'command', files: current, values: { text, option } });
    activeId.value = id;
  };
  if (!prepareSources(files, launch)) launch(preferSessions(files));
}

/** Tabs holding work outside the native document: unapplied form entries, unsaved results. */
export const unsaved = shallowReactive(new Map<string, () => boolean>());
export const hasUnsaved = (t: Tab): boolean =>
  (t.kind === 'document' && (t.session.dirty || !!t.task?.dirty?.())) || !!unsaved.get(t.id)?.();

/** Reviewed tables waiting for the Data Studio tab that was opened for them. */
export const reviewedTables = new Map<string, DataTable>();
/** Opens Data Studio on reviewed cells. An existing studio keeps its own work. */
export function openReviewedTable(table: DataTable, file?: OpenedFile, asSheet = false): void {
  const id = `tool-${++next}`;
  const origin = activeId.value;
  reviewedTables.set(id, table);
  tabs.push({
    id,
    kind: 'tool',
    title: table.sheetName || 'Spreadsheet Studio',
    tool: 'data-studio',
    files: file ? [file] : [],
    ...(asSheet ? { values: { asSheet: true } } : {}),
  });
  activeId.value = id;
  rememberOrigin({ id: origin });
}
/** Comparisons that came back from a crash and wait for their tab. */
export const recoveredReviews = new Map<string, RecoveredReview>();
export function openReview(review: RecoveredReview): void {
  const id = `tool-${++next}`;
  recoveredReviews.set(id, review);
  tabs.push({ id, kind: 'tool', title: 'Spreadsheet Studio', tool: 'data-studio', files: [] });
  activeId.value = id;
}
/** Edits of a picture and fields of a form that came back from a crash and wait for their tab. */
export const recoveredPictures = new Map<string, { id: string; settings: Studio }>();
export const recoveredForms = new Map<string, { id: string; file: string; data: string }>();
/** Said when nothing of a kept entry could be used. It stays on Home until it is discarded. */
export const unreadable = { code: 'invalidRequest', detail: "the kept changes can't be read" } as const;
async function openWork(w: RecoveredWork): Promise<void> {
  if (w.kind === 'form') {
    const id = `tool-${++next}`;
    recoveredForms.set(id, { id: w.id, file: w.file.handle, data: w.data });
    tabs.push({ id, kind: 'tool', title: 'Build a form', tool: 'build-form', files: [w.file] });
    activeId.value = id;
    return;
  }
  const { session } = w;
  if (!session) throw unreadable;
  try {
    const extras: OpenedFile[] = [];
    for (const f of w.extras) {
      const known = await identify(f);
      if (known.error) throw known.error;
      extras.push(known);
    }
    const { unpackPicture } = await import('./imageDraft');
    const edits = session.info.type === 'image' ? unpackPicture(w.data, extras, session.info) : null;
    if (!edits) throw unreadable;
    recoveredPictures.set(`doc-${session.session}`, { id: w.id, settings: edits });
    adopt(w.file, session);
  } catch (e) {
    await call('close', { session: session.session }).catch(() => undefined);
    throw e;
  }
}
/** Markdown documents that are already open and wait for their tab, by its name. */
export const written = new Map<string, MarkdownOpened>();
/** Opens a tab for a Markdown document that came from a crash or from another tab. */
export function openMarkdown(o: MarkdownOpened): void {
  // A retry returns the same session. Only its original editor may close it.
  const id = `markdown-${o.session}`;
  if (tabs.some((tab) => tab.id === id)) {
    activeId.value = id;
    return;
  }
  written.set(id, o);
  if (!o.saved) unsaved.set(id, () => true);
  tabs.push({ id, kind: 'tool', title: o.name, tool: 'markdown-studio', files: [] });
  activeId.value = id;
}
/** What other programs did to the files of open Markdown documents. */
export const outside = shallowReactive(new Map<string, MarkdownChange>());
/** Saves the work of a tab before it closes. Tells whether it did. */
export const savers = shallowReactive(new Map<string, () => Promise<boolean>>());
export interface Action {
  label: string;
  words?: string;
  icon: IconName;
  run: () => void;
}
/** What the tab in front can do, for the box that finds tools. */
export const actions = shallowReactive(new Map<string, Action[]>());

/** The file whose password is being asked for. */
export const locked = ref<{ file: OpenedFile; error: FfError; done: (f: OpenedFile | null) => void } | null>(null);
let prompts: Promise<unknown> = Promise.resolve();
/** Asks for one password at a time, however many protected files arrive together. */
function askPassword(file: OpenedFile, error: FfError): Promise<OpenedFile | null> {
  const answer = prompts.then(async () => {
    while (dialogPending()) await waitForDialog();
    const f = await new Promise<OpenedFile | null>((done) => {
      locked.value = { file, error, done };
    });
    locked.value = null;
    return f;
  });
  prompts = answer;
  return answer;
}
/** Reads facts about a file, asking for its password when needed. */
export async function identify(f: OpenedFile): Promise<OpenedFile> {
  if (!f.handle || f.info) return f;
  let r = await call('inspect', { handle: f.handle });
  while (r.error?.code === 'passwordRequired' || r.error?.code === 'wrongPassword') {
    const answer = await askPassword(r, r.error);
    if (!answer) break;
    r = answer;
  }
  return r;
}

/** Files that are being read, by their handle, with the name to show. */
export const opening = shallowReactive(new Map<string, string>());
/** Shows that a file is being read. A second request for it, such as from a double click, does nothing. */
export async function whileOpening(key: string, name: string, work: () => Promise<void>): Promise<void> {
  if (opening.has(key)) return;
  opening.set(key, name);
  try {
    await work();
  } finally {
    opening.delete(key);
  }
}

/** A system request can arrive while a different file is asking for a password or permission to close. */
function dialogPending(): boolean {
  return !!(locked.value || closing.value || leaving.value || several.value);
}
function waitForDialog(): Promise<void> {
  return new Promise((resolve) => {
    const stop = watch(dialogPending, (pending) => {
      if (pending) return;
      stop();
      resolve();
    });
  });
}

export const several = shallowRef<{ count: number; done: (choice: 'all' | 'batch' | 'cancel') => void } | null>(null);
export const batchFiles = shallowRef<OpenedFile[]>([]);
export async function openFiles(files: OpenedFile[], mode = '', again = false, visual = false): Promise<void> {
  if (
    !mode &&
    active.value.kind === 'tool' &&
    active.value.tool === 'pdf-studio' &&
    files.length > 1 &&
    files.every((f) => f.info?.type === 'pdf' || /\.pdf$/i.test(f.name))
  ) {
    const owner = activeId.value;
    const identified: OpenedFile[] = [];
    await whileOpening('pdf-choices', 'PDFs', async () => {
      for (const file of files) {
        while (dialogPending()) await waitForDialog();
        if (activeId.value !== owner) return;
        try {
          identified.push(await identify(file));
        } catch (error) {
          report(error);
          return;
        }
      }
      if (activeId.value === owner) pdfChoices.value = identified;
    });
    return;
  }
  if (files.length > 5) {
    while (dialogPending()) await waitForDialog();
    const choice = await new Promise<'all' | 'batch' | 'cancel'>((done) => {
      several.value = { count: files.length, done };
    });
    several.value = null;
    if (choice === 'cancel') return;
    if (choice === 'batch') {
      batchPane.value = 'setup';
      batchFiles.value = files;
      show('batch');
      return;
    }
  }
  const documents: OpenedFile[] = [],
    video: OpenedFile[] = [],
    audio: OpenedFile[] = [];
  const opened: { kind: 'pdf' | 'image' | 'video' | 'audio' | 'other'; file: OpenedFile }[] = [];
  for (const raw of files) {
    while (dialogPending()) await waitForDialog();
    try {
      // The same handle is the document already open, including unsaved edits.
      // `again` is the explicit "open the file on disk" action.
      if (!again && raw.handle) {
        const opened = tabs.find(
          (t) =>
            t.kind === 'tool' && (t.tool === 'document-studio' || t.tool === 'data-studio') && t.files[0]?.handle === raw.handle,
        );
        if (opened) {
          activeId.value = opened.id;
          continue;
        }
        const existing = tabs.find((t) => t.kind === 'document' && t.file.handle === raw.handle);
        if (existing?.kind === 'document') {
          focusMode(existing, mode, visual);
          continue;
        }
      }
      await whileOpening(raw.handle || raw.name, raw.name, async () => {
        // The workbook reader detects its own encoding and handles sparse sheets.
        if (raw.handle && isSpreadsheet(raw.name) && !raw.error) {
          documents.push(raw);
          return;
        }
        const f = await identify(raw);
        if (f.error) {
          const x = explain(f.error);
          if (f.error.code !== 'passwordRequired')
            notify(
              `${f.name}: ${x.title}`,
              x.next,
              'error',
              f.error.code === 'damaged' && /\.pdf$/i.test(f.name)
                ? { label: 'Repair', run: () => openTool('repair-pdf', [raw]) }
                : undefined,
            );
        } else if (f.info?.type === 'media') {
          const hasVideo = !!f.info.details.videoTracks;
          (hasVideo ? video : audio).push(f);
          opened.push({ kind: hasVideo ? 'video' : 'audio', file: f });
        } else if (f.info?.type === 'document') {
          documents.push(f);
          opened.push({ kind: 'other', file: f });
        } else {
          await openDocument(f, mode, visual);
          if (f.info?.type === 'pdf') opened.push({ kind: 'pdf', file: f });
          else if (f.info?.type === 'image') opened.push({ kind: 'image', file: f });
          else opened.push({ kind: 'other', file: f });
        }
      });
    } catch (e) {
      report(e);
    }
  }
  // Only direct conversion commands open a conversion form for a readable document.
  while (dialogPending()) await waitForDialog();
  if (video.length) openTool('convert-video', video);
  if (audio.length) openTool('convert-audio', audio);
  const markdown = (f: OpenedFile) => f.info?.type === 'document' && f.info.format === 'md',
    office = documents.filter((f) => !markdown(f));
  for (const f of documents.filter(markdown)) openTool('markdown-studio', [f]);
  for (const f of office.filter((f) => isDocument(f.name))) openTool('document-studio', [f]);
  for (const f of office.filter((f) => isSpreadsheet(f.name))) openTool('data-studio', [f]);
  const other = office.filter((f) => !isDocument(f.name) && !isSpreadsheet(f.name));
  if (other.length) openTool('office-to-pdf', other);
  if (video.length || audio.length || office.length) void refreshHistory();
  if (settings.suggestOpenActions && opened.length >= 2) {
    const kind = opened[0]!.kind;
    if (kind !== 'other' && opened.every((x) => x.kind === kind)) {
      const files = opened.map((x) => x.file);
      const n = files.length;
      if (kind === 'pdf' && !mode)
        notify(`${n} PDFs opened.`, '', 'info', { label: 'Merge them', run: () => openTool('merge', files) }, false, 10000);
      else if (kind === 'image')
        notify(
          `${n} photos opened.`,
          '',
          'info',
          { label: 'Same change for all', run: () => openTool('batch', files) },
          false,
          10000,
        );
      else if (kind === 'video')
        notify(
          `${n} videos opened.`,
          '',
          'info',
          { label: 'Join them', run: () => openTool('merge-video', files) },
          false,
          10000,
        );
    }
  }
}
async function openSession(f: OpenedFile): Promise<Session> {
  const session = await call('open', { handle: f.handle });
  while (dialogPending()) await waitForDialog();
  return session;
}
export async function openDocument(f: OpenedFile, mode = '', visual = false): Promise<void> {
  adopt(f, await openSession(f), mode, visual);
}
function adopt(f: OpenedFile, session: Session, mode = '', visual = false): void {
  const id = `doc-${session.session}`;
  tabs.push({ id, kind: 'document', title: f.name, session, file: f, mode, ...(visual ? { visualSignature: true } : {}) });
  activeId.value = id;
  if (session.warnings.length) notify(f.name, session.warnings.map(note).join('. '), 'error');
  void refreshHistory();
}
/** Documents whose changes were not saved when the application last ended unexpectedly. */
export const leftovers = ref<Unsaved[]>([]);
let recoveryRead = 0;
export async function refreshLeftovers(): Promise<void> {
  const read = ++recoveryRead;
  const before = leftovers.value;
  const list = await call('unsaved');
  if (read !== recoveryRead || !settings.keepUnsaved) return;
  // A manual recovery or discard may have finished during the read.
  if (before !== leftovers.value) return refreshLeftovers();
  leftovers.value = list;
}
export async function recover(u: Unsaved): Promise<void> {
  try {
    await whileOpening(`recover:${u.id}`, u.name, async () => {
      const r = await call('recover', { id: u.id });
      if ('media' in r && r.media.name.endsWith('.png')) {
        try {
          const file = await identify(r.media);
          if (file.error) throw file.error;
          if (file.info?.type !== 'image') throw { code: 'damaged', detail: 'Scanned page' };
          // A restored scan has no original outside this run, even before its first edit.
          adopt(file, { ...(await openSession(file)), dirty: true });
        } catch (e) {
          await call('forget', { handles: [r.media.handle] }).catch(report);
          throw e;
        }
      } else if ('media' in r) await openFiles([r.media]);
      else if ('markdown' in r) openMarkdown(r.markdown);
      else if ('review' in r) openReview(r.review);
      else if ('work' in r) await openWork(r.work);
      else adopt(r.file, r.session);
      leftovers.value = leftovers.value.filter((x) => x.id !== u.id);
    });
  } catch (e) {
    report(e);
  }
}
export async function forgetUnsaved(u: Unsaved): Promise<void> {
  try {
    await call('forgetUnsaved', { id: u.id });
    leftovers.value = leftovers.value.filter((x) => x.id !== u.id);
  } catch (e) {
    report(e);
  }
}
export async function pickAndOpen(): Promise<void> {
  try {
    await openFiles(await call('pickFiles', { many: true, kinds: [] }));
  } catch (e) {
    report(e);
  }
}

/** Tabs with work under way that closing them would stop or lose sight of. */
export const running = shallowReactive(new Map<string, () => boolean>());
export const isRunning = (t: Tab): boolean => !!running.get(t.id)?.() || (t.kind === 'document' && !!t.task?.busy?.());
/** True while a job has not come to an end. */
export function underWay(job: string): boolean {
  const s = jobs.get(job);
  return !!s && !ended(s.state);
}

// A pending reading position needs the session until the write finishes.
async function closeDocument(session: string, flushPosition?: () => Promise<void>) {
  try {
    if (flushPosition) await flushPosition();
  } finally {
    await call('close', { session });
  }
}

export const closing = ref<Tab | null>(null);
export function closeTab(id: string, sure = false): void {
  const i = tabs.findIndex((t) => t.id === id),
    t = tabs[i];
  if (!t || t.id === 'home') return;
  if ((hasUnsaved(t) || isRunning(t)) && !sure) {
    activeId.value = id;
    closing.value = t;
    return;
  }
  // The tab goes first, so a second click can't reach its neighbour while the engine closes the file.
  tabs.splice(i, 1);
  unlisted.delete(id);
  unsaved.delete(id);
  running.delete(id);
  savers.delete(id);
  actions.delete(id);
  modeSetters.delete(id);
  const flushPosition = handovers.get(id)?.flushPosition;
  handovers.delete(id);
  reviewedTables.delete(id);
  recoveredReviews.delete(id);
  recoveredPictures.delete(id);
  recoveredForms.delete(id);
  if (receiving && id.startsWith('markdown-')) closedDuringHandoff.add(id);
  written.delete(id);
  if (originId.value === id) {
    originId.value = '';
    offerCurrent.value = false;
  }
  if (t.kind === 'document') {
    forget(t.session.session);
    void closeDocument(t.session.session, flushPosition).catch(report);
  }
  if (activeId.value === id) activeId.value = (tabs[i] ?? tabs[i - 1] ?? home).id;
}

/** Keep the generated copy independent of the job that created it. */
const openingResults = new Set<string>();
export function compressResult(handle: string, current: () => boolean) {
  return openResult(handle, current, (f) => {
    if (f.info?.type !== 'pdf' || f.info.signed) {
      notify('Check the PDF before compressing');
      return false;
    }
    openTool('compress-pdf', [f]);
    return true;
  });
}
async function openResult(handle: string, current: () => boolean, accept: (file: OpenedFile) => boolean) {
  if (openingResults.has(handle) || !current()) return;
  openingResults.add(handle);
  let unused = '';
  try {
    const raw = await call('useOutput', { handle, keep: true });
    unused = raw.handle;
    if (!current()) return;
    const f = await identify(raw);
    if (!current() || locked.value || closing.value) return;
    if (f.error) {
      const x = explain(f.error);
      notify(x.title, x.next, 'error');
      return;
    }
    if (raw.revision !== f.revision) {
      notify('The saved file changed', 'Choose the file again to check the latest version.', 'error');
      return;
    }
    if (accept(f)) unused = '';
  } catch (e) {
    report(e);
  } finally {
    openingResults.delete(handle);
    if (unused) void call('forget', { handles: [unused] }).catch(report);
  }
}
/** Shows a transfer in the tab it belongs to. */
export function openTransfer(id: string): void {
  const t = tabs.find((t) => t.kind === 'tool' && t.values?.transfer === id);
  if (t) activeId.value = t.id;
  else openTool('copy-files', [], { transfer: id });
}

/** Files that were opened and saved, from the newest. */
export const history = ref<HistoryItem[]>([]);
let reading: Promise<void> | null = null,
  stale = false;
/** Reads the list again. Requests that arrive meanwhile share one more reading, so an older answer never wins. */
export function refreshHistory(): Promise<void> {
  stale = true;
  return (reading ??= readHistory());
}
async function readHistory(): Promise<void> {
  while (stale) {
    stale = false;
    const list = await (settings.keepRecents ? call('history').catch(() => []) : []);
    // The setting may have been turned off while the answer was on its way.
    if (!stale) history.value = settings.keepRecents ? list : [];
  }
  reading = null;
}
/** Studios whose start page lists recent files. The page stays in memory while another tab is in front. */
const startPages = ['data-studio', 'document-studio', 'markdown-studio'];
/** Shows a file of the history: here when there is an editor for it, otherwise in the computer's own program. */
export async function reopen(h: HistoryItem): Promise<void> {
  if (!h.file) return;
  // The comparison says what can be done with the old Excel format.
  if (/\.xls$/i.test(h.name)) return openTool('data-studio', [h.file]);
  if (
    isSpreadsheet(h.name) ||
    isDocument(h.name) ||
    /\.(pdf|jpe?g|jfif|png|webp|avif|hei[cf]|tiff?|bmp|gif|ico|svg|psd|md|markdown|mdown|mkd)$/i.test(h.name)
  )
    await openFiles([h.file]);
  else {
    const f = h.file;
    try {
      await whileOpening(f.handle, h.name, async () => void (await call('openFile', { handle: f.handle })));
    } catch (e) {
      // Only some kinds may be handed to another program. The others open here.
      if (asError(e).code === 'unsupportedFormat') await openFiles([f]);
      else report(e);
    }
  }
}

/** Tabs of the last day that QuireHut was used, until they are brought back or forgotten. */
export const earlierTabs = ref<EarlierTab[]>([]);
/** The local date, as the person sees it. */
function today(): string {
  const now = new Date();
  return [now.getFullYear(), now.getMonth() + 1, now.getDate()].map((n) => String(n).padStart(2, '0')).join('-');
}
let asked: Promise<unknown> = Promise.resolve();
/** One request after the other, so an older list never replaces a newer one. */
function lastTabs(ask: LastTabsAsk): Promise<unknown> {
  // A list that can't be read or written must not stop anybody's work.
  const answer = asked.then(() => call('lastTabs', { ask })).catch(() => null);
  asked = answer;
  return answer;
}
/** Tabs that were open when the history was cleared. They stay out, like the files in them. */
const unlisted = new Set<string>();
let clearings = 0;
/** The ones that come back when the last clearing is undone. */
const aside = new Set<string>();
/** What is open now: the tool, and the file it was opened with. Typed text and unsaved work are never named. */
function openNow(): OpenTab[] {
  return tabs.flatMap((t): OpenTab[] => {
    if (unlisted.has(t.id)) return [];
    if (t.kind === 'document') return [{ kind: 'document', title: t.file.name, handle: t.file.handle }];
    const tool = t.kind === 'tool' && t.tool !== 'command' ? toolById(t.tool) : undefined;
    if (t.kind !== 'tool' || !tool) return [];
    // Several files can't be found again through one place.
    if (t.files.length > 1) return [];
    const file = t.files[0];
    // A studio with a name and no file holds something that was only written here.
    if (!file)
      return startPages.includes(t.tool) && t.title !== tool.name ? [] : [{ kind: 'tool', tool: t.tool, title: tool.name }];
    const handle = sourceOf(file)?.file.handle ?? file.handle;
    return handle ? [{ kind: 'tool', tool: t.tool, title: file.name, handle }] : [];
  });
}
let keeping: ReturnType<typeof setTimeout> | undefined;
function keepTabs(): void {
  clearTimeout(keeping);
  keeping = undefined;
  if (settings.keepRecents) void lastTabs({ act: 'keep', day: today(), tabs: openNow() });
}
/** Takes the names of tabs away after the list of files was cleared. */
export function leaveTabsOut(): void {
  clearings++;
  clearTimeout(keeping);
  earlierTabs.value = [];
  aside.clear();
  for (const t of tabs) {
    if (unlisted.has(t.id)) continue;
    unlisted.add(t.id);
    aside.add(t.id);
  }
  // A list on its way when the history was cleared would otherwise stay.
  void lastTabs({ act: 'forget' });
}
/** Offers tabs of an earlier day. With `only`, those that are still in the kept list. */
export async function offerEarlierTabs(only = false): Promise<void> {
  const generation = clearings;
  const list = await lastTabs({ act: 'list', day: today() });
  if (!Array.isArray(list) || generation !== clearings) return;
  const ids = new Set((list as EarlierTab[]).map((t) => t.id));
  earlierTabs.value = only ? earlierTabs.value.filter((t) => ids.has(t.id)) : (list as EarlierTab[]);
}
/** The clearing was undone, so the tabs from before it are named again. */
export async function listTabsAgain(): Promise<void> {
  for (const id of aside) unlisted.delete(id);
  aside.clear();
  await offerEarlierTabs();
  keepTabs();
}
/** Notes which tabs are open, and offers those of an earlier day. Nothing opens by itself. */
function rememberTabs(): void {
  watch(
    () => JSON.stringify(openNow()),
    () => {
      clearTimeout(keeping);
      keeping = setTimeout(keepTabs, 400);
    },
  );
  watch(clearedHistory, leaveTabsOut, { flush: 'sync' });
  if (settings.keepRecents) void offerEarlierTabs();
}
/** Takes the offer away. What is open now is noted again, because one list holds both days. */
export async function forgetEarlierTabs(): Promise<void> {
  earlierTabs.value = [];
  await lastTabs({ act: 'forget' });
  keepTabs();
}
/** Opens tabs of an earlier day again. A file that is gone is named and does not stop the others. */
export async function openEarlierTabs(chosen: EarlierTab[]): Promise<void> {
  const ids = new Set(chosen.map((t) => t.id));
  const gone = chosen.filter((t) => t.missing).map((t) => t.title);
  earlierTabs.value = earlierTabs.value.filter((t) => !ids.has(t.id));
  for (const t of chosen) {
    if (t.missing) continue;
    while (dialogPending()) await waitForDialog();
    try {
      if (t.file && (t.kind === 'document' || !t.tool || startPages.includes(t.tool))) await openFiles([t.file]);
      else if (t.tool && toolById(t.tool)) {
        const file = t.file && (await identify(t.file));
        if (file?.error) {
          const x = explain(file.error);
          if (file.error.code !== 'passwordRequired') notify(`${file.name}: ${x.title}`, x.next, 'error');
        } else openTool(t.tool, file ? [file] : []);
      }
    } catch (e) {
      report(e);
    }
  }
  if (gone.length)
    notify(
      gone.length === 1 ? 'One file wasn’t found' : `${gone.length} files weren’t found`,
      `${gone.slice(0, 5).join(', ')}${gone.length > 5 ? ` and ${gone.length - 5} more` : ''}. Moved, renamed or deleted since. Use Open files to choose ${gone.length === 1 ? 'it' : 'them'} again.`,
      'error',
      undefined,
      true,
    );
  if (!earlierTabs.value.length) await forgetEarlierTabs();
}

/** Live state of every job started in this window, updated from events. */
export const jobs = shallowReactive(new Map<string, JobSnapshot>());
const seen = new Map<string, number>();
export async function track(job: string): Promise<JobSnapshot> {
  const s = await call('snapshot', { job });
  if (!jobs.has(job)) jobs.set(job, s);
  return s;
}
const waiting = new Map<string, (() => void)[]>();
export const ended = (s: string) => s === 'completed' || s === 'failed' || s === 'cancelled';
/** Resolves when a job has stopped, whatever the outcome. */
export async function finished(job: string): Promise<JobSnapshot> {
  // Listen before asking: a quick job may end while the first answer is on its way.
  const end = new Promise<void>((r) => waiting.set(job, [...(waiting.get(job) ?? []), r]));
  const s = await track(job);
  if (!ended(s.state)) await end;
  else {
    waiting.get(job)?.forEach((f) => f());
    waiting.delete(job);
  }
  const last = await call('snapshot', { job });
  fresh.delete(job);
  jobs.set(job, last);
  return last;
}

/** Stops a job if it still runs, then releases its unsaved results. */
export async function dropJob(job: string): Promise<void> {
  try {
    await call('cancel', { job });
    await finished(job);
    await call('forgetJob', { job });
  } catch {
    // Already gone.
  }
  jobs.delete(job);
  seen.delete(job);
}

export const dropped = ref<((f: OpenedFile[]) => void) | null>(null);
export const palette = ref(false);

/** Tasks and transfers that go on or wait. */
const activeJobs = computed(() => [...jobs.values()].filter((j) => !ended(j.state)));
const activeTransfers = computed(() => [...transfers.values()].filter((t) => moving(t.state)));
export const working = computed(() => activeJobs.value.length + activeTransfers.value.length);
/** Closing the window: at once when nothing would be lost, otherwise after a question. */
export const leaving = ref<{ unsaved: string[]; working: boolean; snapshot: string; background?: boolean } | null>(null);
let receiving = 0;
const closedDuringHandoff = new Set<string>();
const leaveWork = new Map<string, () => boolean>();
/** Registers work with no tab of its own, such as a recording that outlives its tab. */
export function watchLeaveWork(id: string, check: (() => boolean) | null): () => void {
  if (check) leaveWork.set(id, check);
  else leaveWork.delete(id);
  return () => {
    if (leaveWork.get(id) === check) leaveWork.delete(id);
  };
}
function leaveQuestion() {
  const pages = tabs.map((t) => ({
    id: t.id,
    title: t.title,
    unsaved: hasUnsaved(t),
    running: isRunning(t),
    version: t.kind === 'document' ? t.session.version : undefined,
  }));
  const extra = [...leaveWork.values()].some((check) => check());
  const titles = pages.filter((p) => p.unsaved).map((p) => p.title);
  if (extra && !tabs.some((t) => t.kind === 'tool' && t.tool === 'capture')) titles.push('Capture & Record');
  return {
    unsaved: [...new Set(titles)],
    working: working.value > 0 || pages.some((p) => p.running),
    snapshot: JSON.stringify([pages, activeJobs.value.map((j) => j.job), activeTransfers.value.map((t) => t.id), extra]),
  };
}
function canLeave() {
  if ('quireHutLeaveReady' in window) return false;
  if (receiving) notify('Wait for Markdown Studio to finish opening your text.', '', 'info');
  else if (opening.size || openingResults.size) notify('Wait for your files to finish opening.', '', 'info');
  else return true;
  return false;
}
function watchLeaveEdits(events: string[], revoke: () => void) {
  for (const event of events) document.addEventListener(event, revoke, true);
  return () => {
    for (const event of events) document.removeEventListener(event, revoke, true);
  };
}
export async function confirmLeave() {
  const question = leaving.value;
  if (!question) return;
  leaving.value = null;
  if (!canLeave()) return;
  if (dialogPending() || leaveQuestion().snapshot !== question.snapshot) {
    notify('QuireHut stayed open', 'Check your work before closing.');
    return;
  }
  await finishLeave(question.snapshot);
}
async function finishLeave(approved: string) {
  const page = window as Window & { quireHutLeaveReady?: () => boolean };
  // The Browser question may stay open while the person returns here to edit.
  let changed = false;
  const stop = watchLeaveEdits(['input', 'pointerdown', 'keydown', 'drop'], () => (changed = true));
  page.quireHutLeaveReady = () =>
    !changed && !receiving && !opening.size && !openingResults.size && !dialogPending() && leaveQuestion().snapshot === approved;
  try {
    await windowDo('leave');
  } catch (error) {
    if (error === 'note') {
      notify(
        'QuireHut is still open',
        'A quick note couldn’t be saved. Save or discard it in its window, then close again.',
        'error',
      );
    } else notify('QuireHut stayed open', String(error));
  } finally {
    stop();
    delete page.quireHutLeaveReady;
  }
}
function leave() {
  if (leaving.value || !canLeave()) return;
  const question = leaveQuestion();
  if (!question.unsaved.length && !question.working) {
    if (!dialogPending()) void finishLeave(question.snapshot);
    return;
  }
  leaving.value = question;
  // Typing in an already unsaved tool need not change its dirty flag.
  const stop = watchLeaveEdits(['input', 'drop'], () => (question.snapshot = ''));
  watch(leaving, stop, { once: true, flush: 'sync' });
  void windowStays().then((can) => {
    if (leaving.value && toRaw(leaving.value) === question) leaving.value.background = can && question.working;
  }, report);
}

/** Many small steps arrive while a batch runs; the table takes them in once per frame. */
const fresh = new Map<string, { state: JobSnapshot['state']; items: Map<number, JobSnapshot['items'][number]> }>();
function later(job: string, index: number, item: JobSnapshot['items'][number], state: JobSnapshot['state']) {
  if (!fresh.size) setTimeout(takeIn, 16);
  const f = fresh.get(job) ?? { state, items: new Map() };
  f.state = state;
  f.items.set(index, item);
  fresh.set(job, f);
}
function takeIn() {
  for (const [job, f] of fresh) {
    const old = jobs.get(job);
    if (!old) continue;
    const items = [...old.items];
    for (const [i, x] of f.items) items[i] = x;
    jobs.set(job, { job, state: f.state, items });
  }
  fresh.clear();
}

/** The view that waits for pages from a scanner. */
export const scanned = shallowRef<((file: OpenedFile, blank: boolean) => void) | null>(null);
/** Email Sandbox changes from the local SMTP capture service. */
export const mailEvents = shallowReactive(new Map<string, number>());

export async function start(): Promise<void> {
  void refreshFeatures();
  const listening = listen((e) => {
    if (e.type === 'job') {
      const { job, index, item, state, sequence } = e.data,
        old = jobs.get(job);
      if ((seen.get(job) ?? 0) > sequence) return;
      seen.set(job, sequence);
      if (old) later(job, index, item, state);
      if (ended(state)) {
        waiting.get(job)?.forEach((f) => f());
        waiting.delete(job);
        // Other screens read the list when they come to the front.
        if (active.value.kind === 'history' || active.value.kind === 'home') void refreshHistory();
      }
    } else if (e.type === 'opened' || e.type === 'dropped') {
      if (e.type === 'dropped' && dropped.value) dropped.value(e.data);
      else void openFiles(e.data);
    } else if (e.type === 'scanned') scanned.value?.(e.data.file, e.data.blank);
    else if (e.type === 'markdown') outside.set(e.data.session, e.data.change);
    else if (e.type === 'transfer') transfers.set(e.data.id, e.data);
    else if (e.type === 'careProgress') careProgress.value = e.data;
    else if (e.type === 'quickNote') openTool('notes', [], { action: 'quick', routeSerial: ++routeSerial });
    else if (e.type === 'openReminders') openTool('notes');
    else if (e.type === 'notebookChanged') window.dispatchEvent(new CustomEvent('notebook-changed'));
    else if (e.type === 'careOpen') {
      if (['overview', 'monitor', 'cleanup', 'maintenance', 'storage', 'performance'].includes(e.data)) openCare(e.data);
    } else if (e.type === 'careMonitor') {
      const previous = background.value;
      if (acceptMonitor(e.data)) {
        const temporary = e.data.lowSpace && !previous?.lowSpace;
        const home = !!e.data.homeLowSpace && !previous?.homeLowSpace;
        const space = temporary || home;
        const place = home ? 'Your home drive is low on space.' : 'Temporary space is low.';
        const cpu = e.data.highCpu && !previous?.highCpu;
        if (space || cpu)
          notify('Computer Care', [space && place, cpu && 'Sustained high CPU use.'].filter(Boolean).join(' '), 'info', {
            label: 'Review',
            run: () => openCare('monitor'),
          });
      }
    } else if (e.type === 'mail') {
      mailEvents.set(e.data.project, (mailEvents.get(e.data.project) ?? 0) + 1);
    } else Object.assign(settings, e.data);
  }, leave);
  try {
    Object.assign(settings, await call('settings'));
  } catch (e) {
    report(e);
  }
  watchEffect(() => {
    const r = document.documentElement;
    r.dataset.theme = settings.theme;
    r.dataset.motion = settings.motion;
  });
  void listenStudioHandoff(async ({ title, markdown, transfer }) => {
    receiving++;
    try {
      const opened = (await call('markdown', {
        ask: { act: 'new', name: title, text: markdown, received: true, transfer },
      })) as MarkdownOpened;
      // A question can appear while the document is made. It keeps its place in front.
      while (dialogPending()) await waitForDialog();
      // A retry can return the very session the person just discarded.
      if (closedDuringHandoff.has(`markdown-${opened.session}`)) return;
      openMarkdown(opened);
      // A retry can claim an earlier run's draft without going through Home.
      await refreshLeftovers();
    } catch (e) {
      report(e);
    } finally {
      receiving--;
      if (!receiving) closedDuringHandoff.clear();
    }
  });
  onVisit(() => void refreshHistory());
  watch(active, (t) => {
    if (t.kind === 'tool' && startPages.includes(t.tool) && !t.files.length) void refreshHistory();
  });
  await listening;
  void loadMonitor();
  void windowDo('ready');
  void globalKeysTaken().then(
    (taken) =>
      taken.length &&
      notify(
        'Some shortcuts from other programs don’t work',
        `${taken.slice(0, 3).join(', ')}${taken.length > 3 ? ' and more' : ''} could not be used. Another program has them now, or this computer doesn’t allow them. Choose others in Settings.`,
        'info',
        { label: 'Open Settings', run: () => show('settings') },
      ),
  );
  void refreshHistory().then(() => greet());
  rememberTabs();
  await refreshLeftovers().catch(report);
  await tellRestoredNames();
  await refreshTransfers().catch(report);
  capabilities.value = await call('capabilities').catch(() => null);
}
/** The welcome of a new installation on a Mac. The other systems show theirs in their setup. */
export const welcome = ref(false);
/** Shows the welcome once, unless a file was opened at the same time or the app has been used before. */
export async function greet(here = native && mac): Promise<void> {
  if (!here || settings.welcomeSeen) return;
  welcome.value = !occupied() && !history.value.length;
  // Nobody asked for this to be saved, so a failure is no news. The welcome can then come back once more.
  await saveSettings({ welcomeSeen: true }, undefined, () => {});
}
/** A file is on its way, a question waits, or something else than Home is in front. */
const occupied = () => active.value.kind !== 'home' || opening.size > 0 || dialogPending();
watch(occupied, (now) => {
  if (now) welcome.value = false;
});
/** Says what a rename that was cut off got back at this start. It stays until it is dismissed. */
export async function tellRestoredNames(): Promise<void> {
  const names = await call('restoredNames').catch(() => null);
  if (!names || (!names.restored && !names.left.length)) return;
  const count = names.restored === 1 ? '1 file has its old name' : `${names.restored} files have their old names`;
  const back = names.restored ? `${count} again.` : '';
  notify(
    names.left.length ? 'An interrupted rename needs a look' : 'An interrupted rename was undone',
    [back, ...names.left.slice(0, 5).map((line) => `${line}.`), names.left.length > 5 ? `And ${names.left.length - 5} more.` : '']
      .filter(Boolean)
      .join(' '),
    names.left.length ? 'error' : 'info',
    undefined,
    true,
  );
}
export const careProgress = ref<{ item: string; status: string }>();
export const savingSettings = ref(0);
/** Counts how often the history was deleted, for open files that still know what went with it. */
export const clearedHistory = ref(0);
export async function saveSettings(patch: Partial<Settings>, review?: PlaceReview, failed = report): Promise<void> {
  savingSettings.value++;
  const old = { ...settings };
  Object.assign(settings, patch);
  try {
    await call('setSettings', { settings: { ...settings }, review });
    if (patch.keepUnsaved === false) leftovers.value = [];
    if (patch.keepRecents === false) clearedHistory.value++;
  } catch (e) {
    Object.assign(settings, old);
    failed(e);
  } finally {
    savingSettings.value--;
  }
}

/** First settings of a tool, with the recognition languages chosen last time. */
export function firstValues(fields: Field[]): Values {
  const v = first(fields);
  if ('languages' in v && settings.ocrLanguages.length) v.languages = [...settings.ocrLanguages];
  if ('profile' in v) v.profile = settings.ocrProfile;
  if ('mailLimit' in v)
    Object.assign(v, {
      mailLimit: settings.clipEmail.bytes,
      mailHeight: settings.clipEmail.height,
      chatLimit: settings.clipMessaging.bytes,
      chatHeight: settings.clipMessaging.height,
    });
  return v;
}
/** Remembers what was chosen for recognition, installed or not. */
export async function rememberLanguages(v: Values): Promise<void> {
  if (!Array.isArray(v.languages) || !v.languages.length || v.ocr === false) return;
  const now = v.languages.slice(0, 16);
  const profile = typeof v.profile === 'string' ? (v.profile as Settings['ocrProfile']) : settings.ocrProfile;
  if (now.join() === settings.ocrLanguages.join() && profile === settings.ocrProfile) return;
  await saveSettings({ ocrLanguages: now, ocrRecent: remembered(now, settings.ocrRecent), ocrProfile: profile });
}

/** Remembers the limits for email and messages when they were used. */
export async function rememberClips(v: Values): Promise<void> {
  if (v.preset === 'email')
    await saveSettings({ clipEmail: { bytes: v.mailLimit as number | null, height: Number(v.mailHeight) } });
  if (v.preset === 'messaging')
    await saveSettings({ clipMessaging: { bytes: v.chatLimit as number | null, height: Number(v.chatHeight) } });
}

/** Steps prepared elsewhere for the batch view to pick up. */
export const handoff = ref<{ steps: Operation[]; pattern: string; files: OpenedFile[]; extras?: OpenedFile[] } | null>(null);
