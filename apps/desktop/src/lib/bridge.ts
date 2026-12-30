/** The only door to the native side. It carries typed commands and opaque handles, never paths. */
import { recordChange } from './system-care/timeline';
import type { RecoveredReview } from './data';
import type { AddedModel } from '@/bindings/AddedModel';
import type { Area } from '@/bindings/Area';
import type { Capabilities } from '@/bindings/Capabilities';
import type { Components } from '@/bindings/Components';
import type { Command } from '@/bindings/Command';
import type { DataPreview } from '@/bindings/DataPreview';
import type { DocumentCheck } from '@/bindings/DocumentCheck';
import type { Expected } from '@/bindings/Expected';
import type { MarkdownAsk } from '@/bindings/MarkdownAsk';
import type { MarkdownOpened } from '@/bindings/MarkdownOpened';
import type { NeedsPlan } from '@/bindings/NeedsPlan';
import type { Verdict } from '@/bindings/Verdict';
import type { Event as AppEvent } from '@/bindings/Event';
import type { FfError } from '@/bindings/FfError';
import type { FilePlaces } from '@/bindings/FilePlaces';
import type { PlaceReview } from '@/bindings/PlaceReview';
import type { FileRefStatus } from '@/bindings/FileRefStatus';
import type { FoundTable } from '@/bindings/FoundTable';
import type { AppsInventory } from '@/bindings/AppsInventory';
import type { CareMonitorStatus } from '@/bindings/CareMonitorStatus';
import type { CareDevice } from '@/bindings/CareDevice';
import type { CareAppReview } from '@/bindings/CareAppReview';
import type { CareActivity } from '@/bindings/CareActivity';
import type { CareIcon } from '@/bindings/CareIcon';
import type { CareVitals } from '@/bindings/CareVitals';
import type { CareDuplicates } from '@/bindings/CareDuplicates';
import type { CareScanProgress } from '@/bindings/CareScanProgress';
import type { CareExtraReview } from '@/bindings/CareExtraReview';
import type { CarePlan } from '@/bindings/CarePlan';
import type { CareResult } from '@/bindings/CareResult';
import type { CareRecovery } from '@/bindings/CareRecovery';
import type { CareHistoryReview } from '@/bindings/CareHistoryReview';
import type { SystemCareSnapshot } from '@/bindings/SystemCareSnapshot';
import type { Grant } from '@/bindings/Grant';
import type { HiddenItem } from '@/bindings/HiddenItem';
import type { HistoryItem } from '@/bindings/HistoryItem';
import type { InstalledModel } from '@/bindings/InstalledModel';
import type { Interrupted } from '@/bindings/Interrupted';
import type { JobSnapshot } from '@/bindings/JobSnapshot';
import type { LanguageGuess } from '@/bindings/LanguageGuess';
import type { Languages } from '@/bindings/Languages';
import type { PdfDetails } from '@/bindings/PdfDetails';
import type { Printer } from '@/bindings/Printer';
import type { PrinterDetails } from '@/bindings/PrinterDetails';
import type { SplitPart } from '@/bindings/SplitPart';
import type { NewField } from '@/bindings/NewField';
import type { OcrPage } from '@/bindings/OcrPage';
import type { OpenedFile } from '@/bindings/OpenedFile';
import type { PageContent } from '@/bindings/PageContent';
import type { Point } from '@/bindings/Point';
import type { PageDifference } from '@/bindings/PageDifference';
import type { PictureDifference } from '@/bindings/PictureDifference';
import type { RecipeList } from '@/bindings/RecipeList';
import type { Saved } from '@/bindings/Saved';
import type { Replacement } from '@/bindings/Replacement';
import type { ScannerAbilities } from '@/bindings/ScannerAbilities';
import type { Scanners } from '@/bindings/Scanners';
import type { ScratchPlace } from '@/bindings/ScratchPlace';
import type { SearchHit } from '@/bindings/SearchHit';
import type { SensitiveHit } from '@/bindings/SensitiveHit';
import type { Session } from '@/bindings/Session';
import type { Settings } from '@/bindings/Settings';
import type { SizeReport } from '@/bindings/SizeReport';
import type { TextBlock } from '@/bindings/TextBlock';
import type { TextDraft } from '@/bindings/TextDraft';
import type { TransferPlan } from '@/bindings/TransferPlan';
import type { TransferRow } from '@/bindings/TransferRow';
import type { TransferStatus } from '@/bindings/TransferStatus';
import type { Unfinished } from '@/bindings/Unfinished';
import type { Unsaved } from '@/bindings/Unsaved';
import type { RenamePreviewItem } from '@/bindings/RenamePreviewItem';
import type { RenameUndoManifest } from '@/bindings/RenameUndoManifest';
import type { Warning } from '@/bindings/Warning';
import type { WatchFileStatus } from '@/bindings/WatchFileStatus';
import type { WatchRule } from '@/bindings/WatchRule';
import type { MailAttachmentPreview } from '@/bindings/MailAttachmentPreview';
import type { MailAttempt } from '@/bindings/MailAttempt';
import type { MailCheckpoint } from '@/bindings/MailCheckpoint';
import type { MailComparison } from '@/bindings/MailComparison';
import type { MailImportResult } from '@/bindings/MailImportResult';
import type { MailInboxPage } from '@/bindings/MailInboxPage';
import type { MailInlineImage } from '@/bindings/MailInlineImage';
import type { MailMessageDetail } from '@/bindings/MailMessageDetail';
import type { MailProjectView } from '@/bindings/MailProjectView';
import type { MailRetentionPreview } from '@/bindings/MailRetentionPreview';
import type { MailSendResult } from '@/bindings/MailSendResult';
import type { MailServiceStatus } from '@/bindings/MailServiceStatus';
import type { MailTestResult } from '@/bindings/MailTestResult';
import type { MailWorkspace } from '@/bindings/MailWorkspace';

interface Results {
  capabilities: Capabilities;
  pickFiles: OpenedFile[];
  pickInputFolder: OpenedFile[];
  pickFolder: Grant | null;
  pickSave: Grant | null;
  pasteImage: OpenedFile[];
  inspect: OpenedFile;
  forget: null;
  open: Session;
  close: null;
  unsaved: Unsaved[];
  recover:
    { media: OpenedFile } | { file: OpenedFile; session: Session } | { markdown: MarkdownOpened } | { review: RecoveredReview };
  forgetUnsaved: null;
  keepReview: boolean;
  edit: Session;
  undo: Session;
  redo: Session;
  page: PageContent;
  linked: TextBlock;
  draft: TextDraft | null;
  search: SearchHit[];
  findPage: Point[] | null;
  findThings: Point[][];
  fonts: string[];
  addFont: string[] | null;
  addedFonts: string[];
  removeFont: null;
  replacements: Replacement[];
  compare: PageDifference[];
  comparePictures: PictureDifference;
  details: PdfDetails;
  splitPlan: SplitPart[];
  weigh: SizeReport;
  printers: Printer[];
  printFile: null;
  printerDetails: PrinterDetails;
  check: DocumentCheck;
  hidden: HiddenItem[];
  lookAtMedia: unknown;
  sensitive: SensitiveHit[];
  suggestFields: NewField[];
  previewData: DataPreview;
  addTrusted: string[] | null;
  trusted: string[];
  removeTrusted: null;
  cancelCheck: null;
  forecast: Expected[];
  taken: string[];
  planNeeds: NeedsPlan;
  verify: Verdict[];
  zipDrafts: null;
  sourceState: { changed: boolean; missing: boolean };
  saveSession: Session;
  start: string;
  snapshot: JobSnapshot;
  cancel: null;
  prioritize: null;
  queueOrder: string[];
  unfinished: Unfinished[];
  resume: string | null;
  forgetUnfinished: null;
  pickTransfer: Grant | null;
  planTransfer: TransferPlan;
  startTransfer: string;
  transfers: TransferStatus[];
  transferRows: TransferRow[];
  pauseTransfer: null;
  cancelTransfer: null;
  retryTransfer: null;
  forgetTransfer: null;
  saveTransferReport: boolean;
  interruptedTransfers: Interrupted[];
  resumeTransfer: string;
  forgetInterrupted: null;
  scratch: ScratchPlace;
  chooseScratch: ScratchPlace;
  pause: null;
  retryFailed: number;
  retry: number;
  forgetJob: null;
  saveDrafts: Saved[];
  openOutput: null;
  revealOutput: null;
  copyOutput: null;
  openWebsite: null;
  useOutput: OpenedFile;
  settings: Settings;
  setSettings: null;
  recipes: RecipeList;
  saveRecipe: null;
  deleteRecipe: null;
  importRecipe: string | null;
  exportRecipe: null;
  watches: WatchRule[];
  watchStatuses: WatchFileStatus[];
  retryWatch: null;
  saveWatch: null;
  deleteWatch: null;
  history: HistoryItem[];
  forgetHistory: null;
  clearHistory: null;
  filePlaces: FilePlaces;
  earlierPlaces: FilePlaces;
  resolvePlaces: FilePlaces;
  savePlaces: FilePlaces;
  setLastPlace: null;
  placeStatus: FileRefStatus;
  reviewPlaces: PlaceReview;
  clearPlaces: null;
  openFile: null;
  revealFile: null;
  pickCareFolder: Grant | null;
  careScanProgress: CareScanProgress | null;
  enterCareFolder: Grant;
  careReference: boolean;
  careExtraSources: CareExtraReview;
  forgetCareFolder: null;
  systemCare: SystemCareSnapshot;
  careApps: AppsInventory;
  careActivity: CareActivity;
  careAppFacts: import('@/bindings/CareAppFact').CareAppFact[];
  careSpeed: CareActivity;
  careSpaceDeep: import('@/bindings/CareFolder').CareFolder;
  careIcons: CareIcon[];
  careAppReview: CareAppReview;
  careAppRemove: CareAppReview;
  careAppVerify: CareAppReview;
  careAppDismiss: null;
  careAppBatchRemove: import('@/bindings/CareAppBatchOutcome').CareAppBatchOutcome[];
  careAppRelated: import('@/bindings/CareRelatedReview').CareRelatedReview;
  careAppTrashRelated: import('@/bindings/CareRelatedOutcome').CareRelatedOutcome[];
  careOrphans: import('@/bindings/CareOrphans').CareOrphans;
  careTrashOrphans: import('@/bindings/CareRelatedOutcome').CareRelatedOutcome[];
  careQuitApp: boolean;
  careLoginItems: import('@/bindings/CareLoginItem').CareLoginItem[];
  careSetLoginItem: boolean;
  careRepairs: import('@/bindings/CareRepairTask').CareRepairTask[];
  careRunRepair: import('@/bindings/CareRepairResult').CareRepairResult;
  careLeftovers: CarePlan;
  careMonitor: CareMonitorStatus;
  careSetMonitor: CareMonitorStatus;
  careDevice: CareDevice;
  careManage: null;
  careTrash: import('@/bindings/CareTrash').CareTrash;
  careOpenTrash: null;
  careStorageSettings: null;
  careAppReveal: null;
  careAccessSettings: null;
  careFolderSettings: null;
  careAccess: { id: string; status: string }[];
  careHiddenFolder: null;
  careSelectedFiles: OpenedFile[];
  carePrivacySettings: null;
  careVitals: CareVitals;
  careSpace: import('@/bindings/CareFolder').CareFolder;
  careSavedMap: import('@/bindings/CareSavedMap').CareSavedMap | null;
  careSnapshots: import('@/bindings/CareSnapshots').CareSnapshots;
  careMapBrowse: import('@/bindings/CareMapView').CareMapView;
  careMapAct: null;
  careHomeDuplicates: CareDuplicates;
  careCompareArchive: import('@/bindings/CareArchiveComparison').CareArchiveComparison;
  careCopyReview: CarePlan;
  careVolumeUse: import('@/bindings/CareFileUse').CareFileUse | null;
  careFileUse: import('@/bindings/CareFileUse').CareFileUse | null;
  careBackup: import('@/bindings/CareBackup').CareBackup;
  careTidyPreview: import('@/bindings/CareTidyPreview').CareTidyPreview;
  careTidyHistory: import('@/bindings/CareTidyHistory').CareTidyHistory;
  careTidyApply: import('@/bindings/CareTidyResult').CareTidyResult;
  careTidyUndo: import('@/bindings/CareTidyResult').CareTidyResult;
  careTidyDismiss: null;
  careProjectCaches: CarePlan;
  careDuplicates: CareDuplicates;
  careCaches: CarePlan;
  careFolders: CarePlan;
  careCopies: CarePlan | null;
  careApply: CareResult;
  careDismiss: null;
  careNothingInstalling: null;
  careRecovery: CareRecovery;
  careShowRecovery: null;
  careRestore: CareResult;
  careTrashItems: CareResult;
  careDiscardCache: CareResult;
  careHistory: CareHistoryReview;
  cancelSystemCare: null;
  cacheBytes: number;
  clearCache: number;
  releaseMemory: null;
  languages: Languages;
  addLanguages: AddedModel[];
  removeLanguage: null;
  checkLanguages: InstalledModel[];
  tables: FoundTable[];
  scanners: Scanners;
  scannerAbilities: ScannerAbilities;
  scan: number;
  cancelScan: null;
  components: Components;
  addComponents: AddedModel[];
  removeComponent: null;
  checkComponents: Components;
  recognise: OcrPage;
  readScan: OcrPage;
  guessLanguage: LanguageGuess;
  /** Depends on what is asked, see `lib/markdown/desk`. */
  markdown: unknown;
  linkFile: string;
  rememberTables: null;
  openPlace: OpenedFile;
  findPlace: FileRefStatus;
  notebook: unknown;
  officePreview: unknown;
  reminders: unknown;
  apiStudio: unknown;
  runTool: unknown;
  previewRename: RenamePreviewItem[];
  applyRename: RenameUndoManifest;
  undoRename: number;
  compareFolders: unknown;
  planSync: unknown;
  applySync: unknown;
  archiveSupport: unknown;
  listArchive: unknown;
  extractArchive: unknown;
  createArchive: { files: number };
  buildTransferManifest: {
    version: number;
    sessionId: string;
    totalFiles: number;
    totalBytes: number;
    entries: { relativePath: string; bytes: number; sha256: string }[];
  };
  saveTransferManifest: { bytes: number; files: number };
  restoredNames: { restored: number; left: string[] };
  openTransferManifest: Results['buildTransferManifest'];
  reviewTransfer: unknown;
  receiveTransfer: unknown;
  mailWorkspace: MailWorkspace;
  mailNewProject: MailProjectView;
  mailUpdateProject: MailProjectView;
  mailDeleteProject: null;
  mailStartProject: MailServiceStatus;
  mailStopProject: MailServiceStatus;
  mailStartSmtp: MailServiceStatus;
  mailStopSmtp: MailServiceStatus;
  mailStartApi: MailServiceStatus;
  mailStopApi: MailServiceStatus;
  mailTestConnection: MailTestResult;
  mailTestApi: MailTestResult;
  mailSendSample: MailSendResult;
  mailInbox: MailInboxPage;
  mailMessage: MailMessageDetail;
  mailInlineImages: MailInlineImage[];
  mailAttachmentPreview: MailAttachmentPreview;
  mailAttachmentPdfPage: { pageCount: number; page: number; width: number; height: number; dataUrl: string };
  mailCheckpoint: MailCheckpoint;
  mailRetentionPreview: MailRetentionPreview;
  mailSetFlags: null;
  mailDeleteMessages: number;
  mailClearInbox: number;
  mailClearAttempts: number;
  mailAttempts: MailAttempt[];
  mailSaveMessage: boolean;
  mailSaveAttachment: boolean;
  mailImportMessages: MailImportResult;
  mailExportMbox: boolean;
  mailCompare: MailComparison;
  mailDisableSimulations: MailProjectView;
}
type Args<K extends Command['do']> = Omit<Extract<Command, { do: K }>, 'do'>;
type Drawn = 'thumb' | 'tile' | 'preview';
export interface Pixels {
  width: number;
  height: number;
  full: [number, number];
  warnings: Warning[];
  data: Uint8ClampedArray<ArrayBuffer>;
}

export const native = '__TAURI_INTERNALS__' in window;

/** Failure reported by the application, always one of the typed codes. */
export class AppError extends Error {
  constructor(readonly info: FfError) {
    super(info.code);
  }
}
export function asError(e: unknown): FfError {
  if (e instanceof AppError) return e.info;
  if (typeof e === 'object' && e !== null && 'code' in e && typeof e.code === 'string') return e as FfError;
  return { code: 'workerCrashed' };
}

async function send(command: object, binary: boolean): Promise<unknown> {
  if (native) {
    const { invoke } = await import('@tauri-apps/api/core');
    try {
      return await invoke(binary ? 'pixels' : 'call', { command });
    } catch (e) {
      throw new AppError(asError(e));
    }
  }
  const r = await fetch('/call', { method: 'POST', body: JSON.stringify(command) });
  if (!r.ok) throw new AppError((await r.json()) as FfError);
  return binary ? r.arrayBuffer() : r.json();
}

/** What each system file window answers when nothing is chosen. */
const chosenNothing: Partial<Record<Command['do'], unknown>> = {
  pickFiles: [],
  pickInputFolder: [],
  pickFolder: null,
  pickCareFolder: null,
  careCopies: null,
  careVolumeUse: null,
  careFileUse: null,
  pickSave: null,
  pickTransfer: null,
};
let choosing = false;

/** Tool requests that read a whole file to show it. Scrolling and looking up cells are not on this list. */
const opens = ['table.open', 'words.read', 'data.import', 'devtools.open'];
function visits(c: Command): boolean {
  if (c.do === 'runTool') return !!c.saveGrant || (opens.includes(c.kind) && c.handles.length > 0);
  return c.do === 'saveSession' || c.do === 'saveDrafts' || c.do === 'zipDrafts';
}
let visited = () => {};
/** Calls back after a request that opened or saved a file, so lists of these files can follow. */
export function onVisit(f: () => void): void {
  visited = f;
}

export async function call<K extends Exclude<Command['do'], Drawn>>(
  name: K,
  ...args: object extends Args<K> ? [Args<K>?] : [Args<K>]
): Promise<Results[K]> {
  if (!(name in chosenNothing)) {
    const command = { do: name, ...args[0] } as Command;
    const result = (await send(command, false)) as Results[K];
    recordChange(command, result);
    if (visits(command)) visited();
    return result;
  }
  // A second click while the window is on its way must not put another one behind it.
  if (choosing) return chosenNothing[name] as Results[K];
  choosing = true;
  try {
    return (await send({ do: name, ...args[0] }, false)) as Results[K];
  } finally {
    choosing = false;
  }
}
export async function draw<K extends Drawn>(name: K, args: Args<K>): Promise<Pixels> {
  return unpack((await send({ do: name, ...args }, true)) as ArrayBuffer);
}
/** Pictures and formulas of a Markdown document. */
export async function drawMarkdown(ask: MarkdownAsk): Promise<Pixels> {
  return unpack((await send({ do: 'markdown', ask }, true)) as ArrayBuffer);
}
export function unpack(b: ArrayBuffer): Pixels {
  const v = new DataView(b),
    n = (i: number) => v.getUint32(i * 4, true),
    w = n(4);
  return {
    width: n(0),
    height: n(1),
    full: [n(2), n(3)],
    warnings: JSON.parse(new TextDecoder().decode(new Uint8Array(b, 20, w))) as Warning[],
    data: new Uint8ClampedArray(b, 20 + w),
  };
}

export interface StudioHandoff {
  title: string;
  markdown: string;
  transfer: { id: string; revision: number };
}

export async function listenStudioHandoff(heard: (handoff: StudioHandoff) => void): Promise<void> {
  if (!native) return;
  const { listen: on } = await import('@tauri-apps/api/event');
  await on<StudioHandoff>('browser-studio-handoff', (e) => heard(e.payload));
}

export async function listen(heard: (e: AppEvent) => void, leaving: () => void): Promise<void> {
  if (native) {
    const { listen: on } = await import('@tauri-apps/api/event');
    await Promise.all([on<AppEvent>('app', (e) => heard(e.payload)), on('leave', leaving)]);
    return;
  }
  void (async () => {
    let at = 0;
    for (;;) {
      try {
        const list = (await (await fetch('/events', { method: 'POST', body: String(at) })).json()) as AppEvent[];
        at += list.length;
        list.forEach(heard);
      } catch {
        await new Promise((r) => setTimeout(r, 1000));
      }
    }
  })();
}
/** Window requests: shown and listening, close now, keep open, go on without the window, print this page. */
export async function windowDo(what: 'ready' | 'leave' | 'hide' | 'print'): Promise<void> {
  if (native) await (await import('@tauri-apps/api/core')).invoke(what);
  else if (what === 'print') window.print();
}
/**
 * One step of handing over a screen picture or recording that the page made. Its bytes go as they are,
 * not as text.
 */
export async function take<T>(step: object, bytes: Uint8Array = new Uint8Array()): Promise<T> {
  const headers = { 'x-take': JSON.stringify(step) };
  if (native) {
    const { invoke } = await import('@tauri-apps/api/core');
    try {
      return await invoke<T>('take', bytes, { headers });
    } catch (e) {
      throw new AppError(asError(e));
    }
  }
  const r = await fetch('/take', { method: 'POST', headers, body: bytes as Uint8Array<ArrayBuffer> });
  if (!r.ok) throw new AppError((await r.json()) as FfError);
  return (await r.json()) as T;
}
/** Keeps the window open. Tells whether it could be hidden and found again beside the clock. */
export async function windowStays(): Promise<boolean> {
  return native ? (await import('@tauri-apps/api/core')).invoke<boolean>('stay') : false;
}

/** Only names of actions cross this bridge. Download URLs and signed bytes stay native. */
export interface UpdateOffer {
  version: string;
  notes: string;
  canInstall: boolean;
}
export async function updater(action: 'check' | 'download' | 'cancel' | 'install'): Promise<UpdateOffer | null> {
  if (!native) throw 'desktop';
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<UpdateOffer | null>(action + '_update');
}
export async function updateEvents(open: (check: boolean) => void, progress: (bytes: number, total: number | null) => void) {
  const { listen: on } = await import('@tauri-apps/api/event');
  const stop = await Promise.all([
    on<boolean>('open-updates', (e) => open(e.payload)),
    on<[number, number | null]>('update-progress', (e) => progress(...e.payload)),
  ]);
  return () => stop.forEach((f) => f());
}

/* ── Native capture & floating controller bridge ── */

export interface NativeCaptureCapabilities {
  os: string;
  nativeScreenshot: boolean;
  nativeAreaScreenshot: boolean;
  nativeWindowScreenshot: boolean;
  nativeDisplayScreenshot: boolean;
  nativePointerOption: boolean;
  nativeShadowOption: boolean;
  floatingController: boolean;
  controllerExclusionGuaranteed: boolean;
  clipboardImage: boolean;
  clipboardFile: boolean;
  nativeScreenRecorder: boolean;
  systemAudioNative: boolean;
  globalShortcuts: boolean;
}

export interface NativeMonitor {
  index: number;
  name: string;
  x: number;
  y: number;
  width: number;
  height: number;
  scaleFactor: number;
  primary: boolean;
}

export interface CaptureSessionSnapshot {
  sessionId?: string;
  phase: string;
  elapsedMs: number;
  bytes: number;
  micOn: boolean;
  micMuted: boolean;
  computerAudio: string;
  cameraOn: boolean;
  drawMode: boolean;
  sourceLabel: string;
  controllerOpen: boolean;
  excludedFromCapture: boolean;
  protectionApplied?: boolean;
}

export interface NativeShotAsk {
  mode: 'area' | 'window' | 'display';
  display?: number;
  rect?: { x: number; y: number; w: number; h: number };
  includePointer?: boolean;
  includeShadow?: boolean;
  hideWindow?: boolean;
  delaySeconds?: number;
  label?: string;
}

export interface NativeShotResult {
  take: string;
  file: OpenedFile;
  width: number;
  height: number;
  bytes: number;
}

export async function nativeCaptureCapabilities(): Promise<NativeCaptureCapabilities | null> {
  if (!native) return null;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<NativeCaptureCapabilities>('capture_capabilities').catch(() => null);
}

export async function nativeCaptureMonitors(): Promise<NativeMonitor[]> {
  if (!native) return [];
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<NativeMonitor[]>('capture_monitors').catch(() => []);
}

export async function nativeCaptureShot(request: NativeShotAsk): Promise<NativeShotResult | null> {
  if (!native) return null;
  const { invoke } = await import('@tauri-apps/api/core');
  try {
    return await invoke<NativeShotResult | null>('capture_native_shot', { request });
  } catch (e) {
    throw new AppError(asError(e));
  }
}

export async function nativeCaptureSync(state: CaptureSessionSnapshot): Promise<boolean> {
  if (!native) return true;
  const { invoke } = await import('@tauri-apps/api/core');
  try {
    await invoke('capture_sync_state', { state });
    return true;
  } catch {
    return false;
  }
}

export async function nativeCaptureState(): Promise<CaptureSessionSnapshot | null> {
  if (!native) return null;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<CaptureSessionSnapshot>('capture_state').catch(() => null);
}

export async function nativeCaptureControl(action: string, sessionId?: string): Promise<void> {
  if (!native) return;
  const { invoke } = await import('@tauri-apps/api/core');
  await invoke('capture_control', { action, ...(sessionId ? { sessionId } : {}) }).catch(() => undefined);
}

export async function nativeCaptureController(open: boolean): Promise<boolean> {
  if (!native) return false;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<boolean>('capture_controller', { open }).catch(() => false);
}

export async function nativeCaptureVisibility(visible: boolean): Promise<boolean> {
  if (!native) return false;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<boolean>('capture_window_visibility', { visible }).catch(() => false);
}

export interface CaptureSource {
  id: string;
  kind: 'screen' | 'window' | 'area';
  name: string;
  width: number;
  height: number;
  scale: number;
  x: number;
  y: number;
}

export interface CaptureSoundDevice {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface CaptureLevelAsk {
  microphone?: string;
}

export interface CaptureLevel {
  microphone: number;
  computer: number;
}

export interface CaptureStartAsk {
  mode: string;
  source?: string;
  area?: Area;
  label?: string;
}

export interface CaptureKeysAsk {
  take: string;
}

export interface CaptureKeyEntry {
  ms: number;
  text: string;
  shown: boolean;
}

export interface OverlayOpenAsk {
  mode: string;
  label?: string;
}

export interface OverlayDoneAsk {
  token: string;
  area?: Area;
  cancel?: boolean;
}

export interface CardOpenAsk {
  take?: string;
  token?: string;
}

export interface CardActAsk {
  action: string;
  take?: string;
  token?: string;
  name?: string;
}

export interface PinOpenAsk {
  take: string;
  x?: number;
  y?: number;
  width?: number;
  height?: number;
  label?: string;
}

export interface PinActAsk {
  action: string;
  token?: string;
  dx?: number;
  dy?: number;
  width?: number;
  opacity?: number;
  clickThrough?: boolean;
}

export interface SideWindowAsk {
  window: string;
  open: boolean;
  theme?: string;
}

export interface ScrollActAsk {
  action: string;
}

export interface GuideActAsk {
  action: string;
  take?: string;
}

export async function nativeCaptureSources(): Promise<CaptureSource[]> {
  if (!native) return [];
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<CaptureSource[]>('capture_sources').catch(() => []);
}

export async function nativeCaptureMicrophones(): Promise<CaptureSoundDevice[]> {
  if (!native) return [];
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<CaptureSoundDevice[]>('capture_microphones').catch(() => []);
}

export async function nativeCaptureLevel(ask: CaptureLevelAsk = {}): Promise<CaptureLevel | null> {
  if (!native) return null;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<CaptureLevel>('capture_level', { ask }).catch(() => null);
}

export async function nativeCaptureStart(ask: CaptureStartAsk): Promise<CaptureSessionSnapshot | null> {
  if (!native) return null;
  const { invoke } = await import('@tauri-apps/api/core');
  try {
    return await invoke<CaptureSessionSnapshot>('capture_start', { ask });
  } catch (e) {
    throw new AppError(asError(e));
  }
}

export async function nativeCaptureKeys(ask: CaptureKeysAsk): Promise<CaptureKeyEntry[]> {
  if (!native) return [];
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<CaptureKeyEntry[]>('capture_keys', { ask }).catch(() => []);
}

export async function nativeOverlayOpen(ask: OverlayOpenAsk): Promise<string[]> {
  if (!native) return [];
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<string[]>('overlay_open', { ask }).catch(() => []);
}

export async function nativeOverlayDone(ask: OverlayDoneAsk): Promise<void> {
  if (!native) return;
  const { invoke } = await import('@tauri-apps/api/core');
  await invoke('overlay_done', { ask }).catch(() => undefined);
}

export async function nativeCardOpen(ask: CardOpenAsk): Promise<boolean> {
  if (!native) return false;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<boolean>('card_open', { ask }).catch(() => false);
}

export async function nativeCardAct(ask: CardActAsk): Promise<void> {
  if (!native) return;
  const { invoke } = await import('@tauri-apps/api/core');
  await invoke('card_act', { ask }).catch(() => undefined);
}

export async function nativePinOpen(ask: PinOpenAsk): Promise<boolean> {
  if (!native) return false;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<boolean>('pin_open', { ask }).catch(() => false);
}

export async function nativePinAct(ask: PinActAsk): Promise<void> {
  if (!native) return;
  const { invoke } = await import('@tauri-apps/api/core');
  await invoke('pin_act', { ask }).catch(() => undefined);
}

export async function nativeSideWindow(ask: SideWindowAsk): Promise<boolean> {
  if (!native) return false;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<boolean>('side_window', { ask }).catch(() => false);
}

export async function nativeScrollAct(ask: ScrollActAsk): Promise<void> {
  if (!native) return;
  const { invoke } = await import('@tauri-apps/api/core');
  await invoke('scroll_act', { ask }).catch(() => undefined);
}

export async function nativeGuideAct(ask: GuideActAsk): Promise<void> {
  if (!native) return;
  const { invoke } = await import('@tauri-apps/api/core');
  await invoke('guide_act', { ask }).catch(() => undefined);
}

export async function onCaptureAction(handler: (action: string) => void): Promise<() => void> {
  if (!native) return () => undefined;
  const { listen: on } = await import('@tauri-apps/api/event');
  return on<string>('capture-action', (e) => handler(e.payload));
}

export async function onCaptureState(handler: (state: CaptureSessionSnapshot) => void): Promise<() => void> {
  if (!native) return () => undefined;
  const { listen: on } = await import('@tauri-apps/api/event');
  return on<CaptureSessionSnapshot>('capture-state', (e) => handler(e.payload));
}

/** Only the trusted main window can request these fixed desktop actions. */
export async function featureRequest(id?: import('./features').Feature, action?: import('./features').Change) {
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<import('./features').FeatureStatus>('manage_features', { id, action });
}

export async function rewriteOffline(text: string, action: 'rewrite' | 'shorten') {
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<string>('rewrite_offline', { text, action });
}

export async function openBrowser() {
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<void>('open_browser');
}

export interface GlobalShortcutInfo {
  mode: 'ready' | 'portal' | 'manual' | 'local';
  message: string;
  platform: string;
}

/** Uses these keys for one system-wide action from now on, or none. False when another program has them. */
export async function globalKey(name: string, keys: string | null): Promise<boolean> {
  if (!native) return false;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<boolean>('global_key', { name, keys }).catch(() => false);
}
/** Names of saved shortcuts that another program or this computer did not allow at this start. */
export async function globalKeysTaken(): Promise<string[]> {
  if (!native) return [];
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<string[]>('global_keys_taken').catch(() => []);
}
export async function globalShortcutInfo(): Promise<GlobalShortcutInfo> {
  if (!native) return { mode: 'local', message: '', platform: '' };
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<GlobalShortcutInfo>('global_shortcut_info').catch(() => ({
    mode: 'manual',
    message: 'Set a shortcut for QuireHut in the system settings, or use the Capture menu.',
    platform: '',
  }));
}
type QuickDraft = { revision: string; text: string };
/** No argument reads the single local draft. Null means recovery is off. */
export async function quickDraft(edit?: QuickDraft): Promise<QuickDraft | null> {
  if (!native) return null;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke('quick_note', { request: edit ? { act: 'draft', ...edit } : { act: 'read' } });
}
/** Finish the note. False means the save succeeded but closing needs another try. */
export async function quickNote(title: string, text: string, show: boolean, revision: string): Promise<boolean> {
  if (!native) return true;
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke('quick_note', { request: { act: 'finish', title, text, show, revision } });
}
export async function onQuickClose(handler: () => void): Promise<() => void> {
  if (!native) return () => undefined;
  const { listen: on } = await import('@tauri-apps/api/event');
  return on('quick-close', handler);
}

export async function onReminderTick(handler: () => void): Promise<() => void> {
  if (native) {
    const { listen } = await import('@tauri-apps/api/event');
    return listen('reminder-tick', handler);
  }
  const timer = window.setInterval(handler, 30000);
  return () => window.clearInterval(timer);
}

export async function onReminderAction(handler: (id: number, action: string) => void): Promise<() => void> {
  if (!native) return () => undefined;
  const { listen } = await import('@tauri-apps/api/event');
  return listen<[number, string]>('reminder-action', ({ payload }) => handler(...payload));
}

/** A read has no argument. Only the installed application knows its login item. */
export async function quietStart(enabled?: boolean): Promise<{ enabled: boolean; available: boolean }> {
  if (!native) return { enabled: false, available: false };
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke('quiet_start', { enabled: enabled ?? null });
}
