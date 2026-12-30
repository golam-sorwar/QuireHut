<script setup lang="ts">
import SendTo from '@/components/work/SendTo.vue';
import AppIcon from '@/components/AppIcon.vue';
import type { IconName } from '@/lib/icons';
/** Offline table preparation, column mapping, comparison review, and export. */
import { computed, nextTick, onBeforeUnmount, reactive, ref, shallowRef, watch } from 'vue';
import type { OpenedFile } from '@/bindings/OpenedFile';
import ModalDialog from '@/components/ModalDialog.vue';
import { asError, call } from '@/lib/bridge';
import { comparisonNote, credentialField, credentialValue, privateComparison, sourceLabel } from '@/lib/comparisonNote';
import { compareWork, comparisonFits } from '@/lib/comparisonSize';
import { literalNote } from '@/lib/sendTo';
import { tables } from '@/spreadsheet/open';
import {
  addStep,
  canRedoDecision,
  canRedoStep,
  canUndoDecision,
  canUndoStep,
  comparisonWarning,
  comparisonReason,
  phoneCountryCode,
  createDecisionStack,
  createTransformStack,
  defaultImportOptions,
  defaultReconcileOptions,
  describeTransformStep,
  filterEntries,
  formatDecisionAction,
  formatRowLocations,
  invokeDataCommand,
  pushDecision,
  reconcileSummaryInvariant,
  redoDecision,
  redoStep,
  removeStep,
  reviewCheck,
  reviewKeeper,
  sameTableContent,
  sliceWindow,
  suggestMappings,
  undoDecision,
  undoStep,
  validateRequiredHeaders,
  type ColumnMapping,
  type ComparedFrom,
  type ComparedSide,
  type DataImportOptions,
  type DataTable,
  type DecisionAction,
  type DecisionStack,
  type FilterOp,
  type JoinKind,
  type MatchStatus,
  type ReconcileEntry,
  type ReconcileOptions,
  type ReconcileProfile,
  type ReconcileReport,
  type RecoveredReview,
  type TransformStack,
  type TransformStep,
} from '@/lib/data';
import { notify, recoveredReviews, report, settings, unsaved } from '@/lib/store';

type StepId = 'open' | 'match' | 'review' | 'save';
type Side = 'left' | 'right';
type TransformOpKind = TransformStep['op'];

const props = defineProps<{
  embedded?: boolean;
  id?: string;
  files?: OpenedFile[];
  compare?: boolean;
  initialLeft?: DataTable | null;
  initialRight?: DataTable | null;
  initialReport?: ReconcileReport | null;
}>();

const emit = defineEmits<{ back: [] }>();

const STEPS: Array<{ id: StepId; label: string; icon: IconName }> = [
  { id: 'open', label: '1. Open', icon: 'open' },
  { id: 'match', label: '2. Match columns', icon: 'link' },
  { id: 'review', label: '3. Review', icon: 'checklist' },
  { id: 'save', label: '4. Save', icon: 'save' },
];

const ROW_HEIGHT = 32;
const ENTRY_HEIGHT = 148;
const COLUMN_WIDTH = 180;
const ROW_NUMBER_WIDTH = 56;
const MAPPING_HEIGHT = 46;

const step = ref<StepId>('open');
const busy = ref('');
const statusNote = ref('');
const checking = shallowRef<AbortController | null>(null);
const sizeProblem = ref('');
const pasteText = ref('');
const pasteOpen = ref(false);
const pasteSide = ref<Side>('left');

// A table handed over ready, such as reviewed PDF cells, is not read again from the file it came from.
const leftFile = ref<OpenedFile | null>(props.initialLeft ? null : (props.files?.[0] ?? null));
const rightFile = ref<OpenedFile | null>(props.initialRight ? null : (props.files?.[1] ?? null));
const leftOptions = reactive<DataImportOptions>(defaultImportOptions());
const rightOptions = reactive<DataImportOptions>(defaultImportOptions());
const leftTable = shallowRef<DataTable | null>(props.initialLeft ?? null);
const rightTable = shallowRef<DataTable | null>(props.initialRight ?? null);
/** Each table as it was opened, which is what its steps start from. */
const opened: Record<Side, DataTable | null> = { left: leftTable.value, right: rightTable.value };

const names = computed(() => {
  function source(table: DataTable | null, position: Side) {
    if (!table) return position === 'left' ? 'First table' : 'Second table';
    const original = opened[position] ?? table;
    return original.sourceKind === 'clipboard' ? 'Pasted cells' : original.sourceName;
  }
  const left = source(leftTable.value, 'left'),
    right = source(rightTable.value, 'right');
  if (left !== right) return { left, right };
  const first = leftTable.value?.sheetName,
    second = rightTable.value?.sheetName;
  if (first && second && first !== second) return { left: left + ' · ' + first, right: right + ' · ' + second };
  return { left: left + ' (1)', right: right + ' (2)' };
});
function countLabel(value: number, label: string) {
  return value.toLocaleString() + ' ' + label + (value === 1 ? '' : 's');
}
const ordinal = { left: 'first', right: 'second' };

const inspectSide = ref<Side>('left');
const openMode = ref<'preview' | 'transform'>('preview');

const localPrefix = phoneCountryCode();
const reconcileOptions = reactive<ReconcileOptions>({ ...defaultReconcileOptions(), defaultCountryCode: localPrefix || null });
const profileName = ref('Standard comparison');

const decisionStack = shallowRef<DecisionStack | null>(props.initialReport ? createDecisionStack(props.initialReport) : null);
type Page = { index: number; count: number; start: number; total: number };
type ReportPage = ReconcileReport & { page: Page };
const paged = shallowRef<{ comparison: string; report: ReportPage } | null>(null);
const statusFilter = ref<MatchStatus | 'all'>('all');
const searchQuery = ref('');
const decisionNote = ref('');

const transformStacks = shallowRef<Record<Side, TransformStack>>({
  left: createTransformStack(),
  right: createTransformStack(),
});
const transformStack = computed<TransformStack>({
  get: () => transformStacks.value[inspectSide.value],
  set: (stack) => (transformStacks.value = { ...transformStacks.value, [inspectSide.value]: stack }),
});
// A join or append also depends on the right table as it was when Apply was pressed.
const applied = shallowRef({ left: transformStacks.value.left.steps, right: transformStacks.value.right.steps });
const saved = shallowRef<Record<Side, TransformStep[] | null>>(applied.value);
const joinedWith = shallowRef<DataTable | null>(null);
const sides = ['left', 'right'] as const;
function sameSteps(a: TransformStep[], b: TransformStep[]) {
  return a === b || (a.length === b.length && a.every((step, i) => step === b[i]));
}
function queued(side: Side) {
  return (
    !sameSteps(transformStacks.value[side].steps, applied.value[side]) ||
    (side === 'left' && joinedWith.value !== null && joinedWith.value !== rightTable.value)
  );
}
const pendingSides = computed(() => sides.filter(queued));
function unsavedSteps(side: Side) {
  const steps = transformStacks.value[side].steps;
  const last = saved.value[side];
  return !last || !sameSteps(steps, last) || (!steps.length && applied.value[side].length > 0);
}
const transformOp = ref<TransformOpKind>('sort');
const draftTransform = reactive({
  column: '',
  descending: false,
  numeric: false,
  filterOp: 'equals' as FilterOp,
  filterValue: '',
  matchAll: true,
  dedupeColumns: '',
  keepLast: false,
  delimiter: ',',
  splitInto: 'Part 1, Part 2',
  mergeColumns: '',
  separator: ' ',
  mergeInto: 'Combined',
  find: '',
  replace: '',
  caseSensitive: false,
  regex: false,
  dateConvention: 'ymd',
  countryCode: localPrefix,
  leftKey: '',
  rightKey: '',
  joinKind: 'left' as JoinKind,
  joinPrefix: 'right_',
});

const previewScroller = ref<HTMLElement | null>(null);
const previewScrollTop = ref(0);
const previewScrollLeft = ref(0);
const previewViewportHeight = ref(280);
const previewViewportWidth = ref(600);

const reviewScroller = ref<HTMLElement | null>(null);
const reviewScrollTop = ref(0);
const reviewViewportHeight = ref(340);

const mappingScroller = ref<HTMLElement | null>(null);
const mappingScrollTop = ref(0);
const mappingViewportHeight = ref(320);

const resizeObserver =
  typeof ResizeObserver !== 'undefined'
    ? new ResizeObserver((entries) => {
        for (const entry of entries) {
          if (entry.target === previewScroller.value) {
            if (entry.contentRect.height > 0) previewViewportHeight.value = entry.contentRect.height;
            if (entry.contentRect.width > 0) previewViewportWidth.value = entry.contentRect.width;
          } else if (entry.target === reviewScroller.value && entry.contentRect.height > 0) {
            reviewViewportHeight.value = entry.contentRect.height;
          } else if (entry.target === mappingScroller.value && entry.contentRect.height > 0) {
            mappingViewportHeight.value = entry.contentRect.height;
          }
        }
      })
    : null;

watch(previewScroller, (el, prev) => {
  if (prev) resizeObserver?.unobserve(prev);
  if (el) {
    resizeObserver?.observe(el);
    if (el.clientHeight > 0) previewViewportHeight.value = el.clientHeight;
    if (el.clientWidth > 0) previewViewportWidth.value = el.clientWidth;
  }
});

watch(reviewScroller, (el, prev) => {
  if (prev) resizeObserver?.unobserve(prev);
  if (el) {
    resizeObserver?.observe(el);
    if (el.clientHeight > 0) reviewViewportHeight.value = el.clientHeight;
  }
});

watch(mappingScroller, (el, prev) => {
  if (prev) resizeObserver?.unobserve(prev);
  if (el) {
    resizeObserver?.observe(el);
    if (el.clientHeight > 0) mappingViewportHeight.value = el.clientHeight;
  }
});

onBeforeUnmount(() => resizeObserver?.disconnect());

const activeTable = computed<DataTable | null>(() => (inspectSide.value === 'left' ? leftTable.value : rightTable.value));
const activeImportOptions = computed<DataImportOptions>(() => (inspectSide.value === 'left' ? leftOptions : rightOptions));

const previewWindow = computed(() =>
  sliceWindow(activeTable.value?.rows.length ?? 0, previewScrollTop.value, previewViewportHeight.value, ROW_HEIGHT, 5),
);
const visiblePreviewRows = computed(() =>
  (activeTable.value?.rows ?? []).slice(previewWindow.value.start, previewWindow.value.end),
);
const previewBottomSpacer = computed(() =>
  Math.max(0, previewWindow.value.totalHeight - previewWindow.value.offsetY - visiblePreviewRows.value.length * ROW_HEIGHT),
);
const previewColumnWindow = computed(() =>
  sliceWindow(
    activeTable.value?.headers.length ?? 0,
    previewScrollLeft.value,
    Math.max(COLUMN_WIDTH, previewViewportWidth.value - ROW_NUMBER_WIDTH),
    COLUMN_WIDTH,
    2,
  ),
);
const visibleColumns = computed(() =>
  (activeTable.value?.headers ?? []).slice(previewColumnWindow.value.start, previewColumnWindow.value.end).map((header, at) => {
    const index = previewColumnWindow.value.start + at;
    return { index, header, meta: activeTable.value?.columns[index] };
  }),
);
const previewLeadingWidth = computed(() => previewColumnWindow.value.offsetY);
const previewTrailingWidth = computed(() =>
  Math.max(
    0,
    previewColumnWindow.value.totalHeight - previewColumnWindow.value.offsetY - visibleColumns.value.length * COLUMN_WIDTH,
  ),
);
const previewTableWidth = computed(() => ROW_NUMBER_WIDTH + (activeTable.value?.headers.length ?? 0) * COLUMN_WIDTH);
const previewColumnSpan = computed(
  () => 1 + visibleColumns.value.length + (previewLeadingWidth.value > 0 ? 1 : 0) + (previewTrailingWidth.value > 0 ? 1 : 0),
);

const bothLoaded = computed(() => Boolean(leftTable.value && rightTable.value));

const mappingErrors = computed(() => {
  if (!leftTable.value || !rightTable.value) return ['Open both tables before matching columns.'];
  return validateRequiredHeaders(reconcileOptions.mappings, leftTable.value.headers, rightTable.value.headers, names.value);
});

// A comparison counts only while the tables and rules it was made from are the ones on screen.
const rules = computed(() => JSON.stringify(reconcileOptions));
const inputs = () => ({ left: leftTable.value, right: rightTable.value, rules: rules.value });
const compared = shallowRef<ReturnType<typeof inputs> | null>(null);
watch([leftTable, rightTable, rules], releasePages, { flush: 'sync' });
// Recovery starts a new comparison in the same turn as restoring the inputs. Invalidate only
// the work that was running at the time of the change, not the new comparison.
watch(
  [leftTable, rightTable, rules, decisionStack],
  () => {
    sizeProblem.value = '';
    if (checking.value) cancelCheck();
  },
  { flush: 'sync' },
);
const transferNames = computed(() => ({
  left: sourceLabel(names.value.left, 'First table'),
  right: sourceLabel(names.value.right, 'Second table'),
}));
function comparisonText() {
  const r = currentReport.value;
  if (!r) return '';
  const s = r.summary;
  return [
    '## Comparison results',
    '',
    literalNote(transferNames.value.left + ' and ' + transferNames.value.right),
    '',
    '- Matched ' + s.matched,
    '- Changed ' + s.changed,
    '- Only in the first table ' + s.leftOnly,
    '- Only in the second table ' + s.rightOnly,
    '- Groups to review ' + s.ambiguousGroups,
    '- Invalid rows ' + (s.invalidLeftRows + s.invalidRightRows),
  ].join('\n');
}
const currentReport = computed<ReconcileReport | null>(() => {
  if (pendingSides.value.length) return null;
  const from = compared.value;
  const current = from && from.left === leftTable.value && from.right === rightTable.value && from.rules === rules.value;
  return current ? (paged.value?.report ?? decisionStack.value?.report ?? null) : null;
});
const outdated = computed(() => Boolean(decisionStack.value) && !currentReport.value);

watch(currentReport, (now) => {
  if (!now && (step.value === 'review' || step.value === 'save')) step.value = bothLoaded.value ? 'match' : 'open';
});

/** The decisions as last written to a report file. */
const savedStack = shallowRef<DecisionStack | null>(null);
let recoveredDecisions: DecisionStack['decisions'] | null = null;
const unsavedDecisions = computed(() => {
  const stack = decisionStack.value;
  if (!stack) return false;
  // Undo and redo reuse the decision list, but create a new history wrapper.
  // Removing the final saved decision is also a change to the report.
  const baseline = savedStack.value;
  return baseline?.base === stack.base
    ? stack.decisions !== baseline.decisions
    : stack.decisions.length > 0 || stack.decisions === recoveredDecisions;
});
const hasUnsavedChanges = () => unsavedDecisions.value || sides.some(unsavedSteps);
if (props.id) unsaved.set(props.id, hasUnsavedChanges);

// A draft needs its original rows. Replaying a recipe on its preview would apply it twice.
const keeper = reviewKeeper(crypto.randomUUID().replaceAll('-', ''));
const keepTab = ref(true);
let restoring = false;
let closed = false;
// Opened rows are immutable. Recheck a replacement once, never the entire table for each step or note.
const sensitiveRows = new WeakMap<DataTable, boolean>();
function hasSensitiveRows(table: DataTable | null) {
  if (!table) return false;
  const known = sensitiveRows.get(table);
  if (known !== undefined) return known;
  // A PDF table warning can quote text outside the cells.
  const found =
    table.warnings.some((warning) => credentialValue.test(warning.detail)) ||
    table.rows.some(
      (row) =>
        row.cells.some((cell) => credentialValue.test(cell)) ||
        row.formulas?.some((formula) => formula && credentialValue.test(formula)),
    );
  sensitiveRows.set(table, found);
  return found;
}
const sensitive = computed(() => {
  if (decisionStack.value?.decisions.some((d) => credentialValue.test(d.note))) return true;
  return sides.some((side) => {
    const table = side === 'left' ? leftTable.value : rightTable.value;
    const containsSecret = (step: TransformStep) => credentialField.test(JSON.stringify(step));
    return (
      table?.headers.some((h) => credentialField.test(h)) ||
      opened[side]?.headers.some((h) => credentialField.test(h)) ||
      hasSensitiveRows(opened[side]) ||
      transformStacks.value[side].steps.some(containsSecret) ||
      applied.value[side].some(containsSecret)
    );
  });
});
const canRecover = computed(() => settings.keepUnsaved && keepTab.value && !sensitive.value);
const decisionBase = computed(() => (unsavedDecisions.value ? decisionStack.value!.base : null));
const checkpoint = computed<ComparedFrom | null>(() => {
  if (!canRecover.value || (!unsavedDecisions.value && !sides.some(unsavedSteps))) return null;
  const draft = (side: Side) => ({
    steps: transformStacks.value[side].steps,
    // A changed right table needs a new, explicit Apply before a join.
    applied: side === 'left' && joinedWith.value && joinedWith.value !== rightTable.value ? [] : applied.value[side],
    saved: !unsavedSteps(side),
  });
  const hasSteps = sides.some(
    (side) => unsavedSteps(side) || applied.value[side].length || transformStacks.value[side].steps.length,
  );
  return {
    left: comparedSide('left'),
    right: comparedSide('right'),
    origins: origins(),
    base: decisionBase.value,
    transforms: hasSteps ? { left: draft('left'), right: draft('right') } : undefined,
  };
});
const keepChanges = () => keeper(unsavedDecisions.value ? decisionStack.value!.decisions : [], checkpoint.value);
watch([decisionStack, checkpoint], () => {
  if (!restoring) void keepChanges().catch(report);
});
onBeforeUnmount(() => {
  if (props.id && unsaved.get(props.id) === hasUnsavedChanges) unsaved.delete(props.id);
  closed = true;
  checking.value?.abort();
  releasePages();
  void keeper([], null).catch(report);
});

const discard = shallowRef<{ go: () => void; stay?: () => void; side?: Side; stepsOnly?: boolean; leaving?: boolean } | null>(
  null,
);
/** Runs `go` at once, or after a question when it would lose review decisions. */
function mayDiscard(go: () => void, side?: Side, stay?: () => void) {
  if (side && unsavedSteps(side)) discard.value = { go, stay, side };
  else if (unsavedDecisions.value) discard.value = { go, stay };
  else go();
}
function backToSheet() {
  const go = () => emit('back');
  const side = sides.find(unsavedSteps);
  if (side || unsavedDecisions.value) discard.value = { go, side, leaving: true };
  else go();
}
async function answerDiscard(yes: boolean) {
  const asked = discard.value;
  discard.value = null;
  // The question closes and hands the focus back before anything else opens.
  await nextTick();
  if (yes) asked?.go();
  else asked?.stay?.();
}

const filteredEntries = computed<ReconcileEntry[]>(() => {
  if (!currentReport.value) return [];
  return filterEntries(currentReport.value.entries, {
    status: statusFilter.value,
    query: searchQuery.value,
  });
});

const sendScope = ref<'summary' | 'exceptions'>('summary');
// Changing the review also unmounts the detail sender, invalidating any pending note selection.
watch([step, currentReport, statusFilter, searchQuery], () => (sendScope.value = 'summary'));
const exceptionPreview = computed(() => {
  if (sendScope.value !== 'exceptions') return;
  if (paged.value) return { problem: 'This comparison spans several pages. Save the CSV exceptions to include all pages.' };
  if (sensitive.value) return privateComparison;
  // Workbook imports do not carry row and column visibility into the comparison.
  const locationsOnly = leftTable.value?.sourceKind === 'xlsx' || rightTable.value?.sourceKind === 'xlsx';
  return comparisonNote(filteredEntries.value, transferNames.value, locationsOnly);
});
const exceptionText = computed(() => {
  const preview = exceptionPreview.value;
  if (preview && 'text' in preview) return () => preview.text;
});

const reviewWindow = computed(() =>
  sliceWindow(filteredEntries.value.length, reviewScrollTop.value, reviewViewportHeight.value, ENTRY_HEIGHT, 4),
);
const visibleEntries = computed(() => filteredEntries.value.slice(reviewWindow.value.start, reviewWindow.value.end));
const reviewBottomSpacer = computed(() =>
  Math.max(0, reviewWindow.value.totalHeight - reviewWindow.value.offsetY - visibleEntries.value.length * ENTRY_HEIGHT),
);
const mappingWindow = computed(() =>
  sliceWindow(reconcileOptions.mappings.length, mappingScrollTop.value, mappingViewportHeight.value, MAPPING_HEIGHT, 3),
);
const visibleMappings = computed(() =>
  reconcileOptions.mappings.slice(mappingWindow.value.start, mappingWindow.value.end).map((mapping, at) => ({
    mapping,
    index: mappingWindow.value.start + at,
  })),
);
// A wide sheet can have thousands of columns. Keep one full native menu while the user chooses.
const openColumn = ref('');
function columnChoices(headers: string[] | undefined, current: string, key: string) {
  if (!headers) return [];
  if (headers.length <= 64 || openColumn.value === key) return headers;
  return current && headers.includes(current) ? [current] : [];
}
const mappingBottomSpacer = computed(() =>
  Math.max(0, mappingWindow.value.totalHeight - mappingWindow.value.offsetY - visibleMappings.value.length * MAPPING_HEIGHT),
);

const summaryBalanced = computed(() => (currentReport.value ? reconcileSummaryInvariant(currentReport.value.summary) : true));

const statusCounts = computed<Record<MatchStatus | 'all', number>>(() => {
  const s = currentReport.value?.summary;
  if (!s) {
    return { all: 0, matched: 0, changed: 0, 'left-only': 0, 'right-only': 0, ambiguous: 0, invalid: 0 };
  }
  return {
    all: currentReport.value?.entries.length ?? 0,
    matched: s.matched,
    changed: s.changed,
    'left-only': s.leftOnly,
    'right-only': s.rightOnly,
    ambiguous: s.ambiguousGroups,
    invalid: s.invalidLeftRows + s.invalidRightRows,
  };
});

function refreshSuggestedMappings() {
  if (!leftTable.value || !rightTable.value) return;
  reconcileOptions.mappings = suggestMappings(leftTable.value.headers, rightTable.value.headers);
}

watch(
  [leftTable, rightTable],
  ([l, r]) => {
    if (!l?.headers.includes(draftTransform.leftKey)) draftTransform.leftKey = l?.headers[0] ?? '';
    if (!r?.headers.includes(draftTransform.rightKey)) draftTransform.rightKey = r?.headers[0] ?? '';
    if (l && r && !reconcileOptions.mappings.length) {
      refreshSuggestedMappings();
    }
  },
  { immediate: true },
);

watch(
  [activeTable, transformOp],
  ([table, op], [previous]) => {
    // A new table may not have the selected column. Only Find and replace can target them all.
    if (op === 'find-replace' && previous === table && !draftTransform.column) return;
    if (!table?.headers.includes(draftTransform.column)) draftTransform.column = table?.headers[0] ?? '';
  },
  { immediate: true },
);

if (props.initialReport) compared.value = inputs();

/** Sides whose file no longer reads as it did when it was opened. */
const changedFiles = ref<Side[]>([]);

/** Reads each file again, only to say whether it still holds the rows that are on screen. */
async function checkFiles() {
  const found: Side[] = [];
  for (const side of ['left', 'right'] as const) {
    const file = side === 'left' ? leftFile.value : rightFile.value;
    const was = opened[side];
    if (!file || !was) continue;
    try {
      const options = { ...(side === 'left' ? leftOptions : rightOptions) };
      const now = await invokeDataCommand<DataTable>('dataLoad', { handle: file.handle, options });
      if (!sameTableContent(now, was)) found.push(side);
    } catch {
      found.push(side);
    }
  }
  changedFiles.value = found;
}

function reloadChanged(side: Side) {
  const file = side === 'left' ? leftFile.value : rightFile.value;
  if (file && !busy.value) mayDiscard(() => void loadSide(side, file), side);
}

/** Takes a newly read table as one side. Decisions about the old one cannot apply to it. */
function setTable(side: Side, table: DataTable, file: OpenedFile | null) {
  const fresh = createTransformStack();
  transformStacks.value = { ...transformStacks.value, [side]: fresh };
  applied.value = { ...applied.value, [side]: fresh.steps };
  saved.value = { ...saved.value, [side]: fresh.steps };
  if (side === 'left') joinedWith.value = null;
  if (!file) Object.assign(side === 'left' ? leftOptions : rightOptions, defaultImportOptions());
  opened[side] = table;
  decisionStack.value = null;
  changedFiles.value = changedFiles.value.filter((s) => s !== side);
  if (side === 'left') {
    leftTable.value = table;
    leftFile.value = file;
  } else {
    rightTable.value = table;
    rightFile.value = file;
  }
}

async function loadSide(side: Side, file: OpenedFile): Promise<boolean> {
  const opts = side === 'left' ? leftOptions : rightOptions;
  busy.value = `Opening ${file.name}`;
  try {
    const loaded = await invokeDataCommand<DataTable>('dataLoad', {
      handle: file.handle,
      options: { ...opts },
    });
    setTable(side, loaded, file);
    inspectSide.value = side;
    previewScrollTop.value = 0;
    previewScrollLeft.value = 0;
    mappingScrollTop.value = 0;
    if (previewScroller.value) {
      previewScroller.value.scrollTop = 0;
      previewScroller.value.scrollLeft = 0;
    }
    if (mappingScroller.value) mappingScroller.value.scrollTop = 0;
    if (loaded.sheetName && !opts.sheet) opts.sheet = loaded.sheetName;
    if (loaded.delimiter && !opts.delimiter) opts.delimiter = loaded.delimiter;
    if (loaded.encoding && !opts.encoding) opts.encoding = loaded.encoding;
    if (loaded.dateConvention && !opts.dateConvention) opts.dateConvention = loaded.dateConvention;
    statusNote.value = `Loaded ${loaded.rows.length.toLocaleString()} rows from ${loaded.sourceName}.`;
    return true;
  } catch (e) {
    report(e);
    return false;
  } finally {
    busy.value = '';
  }
}

function openPaste(side: Side) {
  mayDiscard(() => {
    pasteSide.value = side;
    pasteOpen.value = true;
  }, side);
}

async function usePasted(side: Side) {
  const text = pasteText.value;
  if (!text.trim() || busy.value) return;
  busy.value = 'Reading pasted cells';
  try {
    const loaded = await invokeDataCommand<DataTable>('dataPaste', { text });
    setTable(side, loaded, null);
    inspectSide.value = side;
    previewScrollTop.value = 0;
    previewScrollLeft.value = 0;
    if (previewScroller.value) {
      previewScroller.value.scrollTop = 0;
      previewScroller.value.scrollLeft = 0;
    }
    pasteOpen.value = false;
    pasteText.value = '';
    statusNote.value = `Loaded ${loaded.rows.length.toLocaleString()} rows from pasted cells.`;
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}

async function pickSideFile(side: Side) {
  if (busy.value) return;
  busy.value = 'Choosing a file';
  try {
    const picked = await call('pickFiles', { many: false, kinds: ['file'], only: tables });
    const file = picked[0];
    if (!file) return;
    const options = side === 'left' ? leftOptions : rightOptions;
    const before = { ...options };
    Object.assign(options, defaultImportOptions());
    if (!(await loadSide(side, file))) {
      Object.assign(options, before);
    }
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}

type ImportChoice = 'sheet' | 'delimiter' | 'encoding' | 'dateConvention' | 'recordPath';

/** Reads the file again with another choice, and puts the control back if that does not happen. */
function changeImport(choice: ImportChoice, event: Event) {
  const control = event.target as HTMLInputElement | HTMLSelectElement;
  const side = inspectSide.value;
  const file = side === 'left' ? leftFile.value : rightFile.value;
  const options = activeImportOptions.value;
  const previous = options[choice];
  const table = activeTable.value;
  const shown = previous ?? (choice === 'recordPath' ? '' : choice === 'sheet' ? table?.sheetName : table?.[choice]) ?? '';
  const value = control.value.trim() ? control.value : null;
  if (busy.value) {
    control.value = shown;
    return;
  }
  if (!file) {
    options[choice] = value;
    // A pasted or already-reviewed table has no file to read again, so its metadata changes in place.
    if (choice === 'dateConvention' && table) {
      const convention = value ?? table.dateConvention;
      if (convention !== table.dateConvention) {
        const updated = { ...table, dateConvention: convention };
        if (side === 'left') leftTable.value = updated;
        else rightTable.value = updated;
        // Preview and recovery start from the original rows, even after a transform.
        const original = opened[side];
        opened[side] = original && original !== table ? { ...original, dateConvention: convention } : updated;
      }
    }
    return;
  }
  const back = () => (control.value = shown);
  mayDiscard(
    async () => {
      options[choice] = value;
      if (!(await loadSide(side, file))) {
        options[choice] = previous;
        back();
      }
    },
    side,
    back,
  );
}

async function openInitialTables() {
  const recovered = props.id ? recoveredReviews.get(props.id) : undefined;
  if (recovered) return restore(recovered);
  // Only one import owns the busy state. A late reply must not replace newly pasted rows.
  if (leftFile.value && !leftTable.value) await loadSide('left', leftFile.value);
  if (props.compare && leftTable.value && !rightFile.value) statusNote.value = 'Choose a right file to compare with this table.';
  if (rightFile.value && !rightTable.value) await loadSide('right', rightFile.value);
}
void openInitialTables();

function inspectTable(side: Side) {
  inspectSide.value = side;
  previewScrollTop.value = 0;
  previewScrollLeft.value = 0;
  if (previewScroller.value) {
    previewScroller.value.scrollTop = 0;
    previewScroller.value.scrollLeft = 0;
  }
}

function onPreviewScroll(event: Event) {
  const el = event.target as HTMLElement;
  previewScrollTop.value = el.scrollTop;
  previewScrollLeft.value = el.scrollLeft;
}

function onReviewScroll(event: Event) {
  const el = event.target as HTMLElement;
  reviewScrollTop.value = el.scrollTop;
}

function reviewKey(event: KeyboardEvent) {
  if (paged.value) return; // Use the viewport's native scrolling without decision buttons.
  if (event.defaultPrevented || event.isComposing || event.altKey || event.shiftKey) return;
  if (event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement) return;
  if (event.ctrlKey || event.metaKey) {
    if (event.key.toLowerCase() === 'z' && decisionStack.value && canUndoDecision(decisionStack.value)) {
      event.preventDefault();
      undoLastDecision();
    }
    return;
  }
  const viewport = reviewScroller.value;
  if (!viewport || !viewport.contains(event.target as Node) || !filteredEntries.value.length) return;
  const target = event.target as HTMLElement;
  const card = target.closest<HTMLElement>('.entry-card');
  if (event.key === 'Enter' && target instanceof HTMLButtonElement) {
    event.preventDefault();
    if (!event.repeat) target.click();
    return;
  }
  if (!['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight'].includes(event.key)) return;
  event.preventDefault();
  const current = card ? Number(card.dataset.index) : Math.floor(viewport.scrollTop / ENTRY_HEIGHT);
  const delta = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
  const row = Math.min(filteredEntries.value.length - 1, Math.max(0, current + (card ? delta : 0)));
  const button = card ? [...card.querySelectorAll('button')].findIndex((b) => b === target) : 0;
  const choice = button + (event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0);
  if (row < reviewWindow.value.start || row >= reviewWindow.value.end) {
    viewport.scrollTop = row * ENTRY_HEIGHT;
    reviewScrollTop.value = viewport.scrollTop;
  }
  void nextTick(() => {
    const actions = viewport.querySelectorAll<HTMLButtonElement>(`[data-index="${row}"] .decision-bar button`);
    actions[Math.max(0, Math.min(actions.length - 1, choice))]?.focus();
  });
}

function onMappingScroll(event: Event) {
  mappingScrollTop.value = (event.target as HTMLElement).scrollTop;
}

function canOpen(target: StepId): boolean {
  if (target === 'match') return bothLoaded.value && !pendingSides.value.length;
  return target === 'open' || Boolean(currentReport.value);
}

function goStep(target: StepId) {
  if (canOpen(target)) step.value = target;
}

function onStepKeydown(event: KeyboardEvent, index: number) {
  if (event.key !== 'ArrowRight' && event.key !== 'ArrowLeft') return;
  event.preventDefault();
  const delta = event.key === 'ArrowRight' ? 1 : -1;
  const tabs = (event.currentTarget as HTMLElement).parentElement?.querySelectorAll<HTMLElement>('[role="tab"]');
  for (let by = 1; by < STEPS.length; by++) {
    const at = (index + delta * by + STEPS.length * by) % STEPS.length;
    const next = STEPS[at]!;
    if (!canOpen(next.id)) continue;
    goStep(next.id);
    tabs?.[at]?.focus();
    return;
  }
}

function addMappingRow() {
  const nextLeft = leftTable.value?.headers.find((h) => !reconcileOptions.mappings.some((m) => m.left === h)) ?? '';
  const nextRight = rightTable.value?.headers.find((h) => !reconcileOptions.mappings.some((m) => m.right === h)) ?? '';
  reconcileOptions.mappings = [
    ...reconcileOptions.mappings,
    {
      left: nextLeft,
      right: nextRight,
      isKey: !reconcileOptions.mappings.some((m) => m.isKey),
      isAmount: false,
      isDate: false,
      isCurrency: false,
      isPhone: false,
    },
  ];
}

function removeMappingRow(index: number) {
  reconcileOptions.mappings = reconcileOptions.mappings.filter((_, i) => i !== index);
}

function updateMapping(index: number, patch: Partial<ColumnMapping>) {
  reconcileOptions.mappings = reconcileOptions.mappings.map((row, i) => (i === index ? { ...row, ...patch } : row));
}

function setOptionalNumber(raw: string): number | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const parsed = Number.parseInt(trimmed, 10);
  return Number.isFinite(parsed) && parsed >= 0 ? parsed : null;
}

function setOptionalText(raw: string): string | null {
  const trimmed = raw.trim();
  return trimmed ? trimmed : null;
}

/** A file backs the original rows. Pasted cells have no such file. */
function comparedSide(side: Side): ComparedSide {
  const table = opened[side];
  const file = side === 'left' ? leftFile.value : rightFile.value;
  return {
    handle: table && file ? file.handle : null,
    import: { ...(side === 'left' ? leftOptions : rightOptions) },
    table,
  };
}

/** Restore the applied preview first. Queued changes never take part in the recovered comparison. */
async function restore(from: RecoveredReview) {
  restoring = true;
  try {
    Object.assign(reconcileOptions, defaultReconcileOptions(), from.options);
    for (const side of sides) {
      const was = from[side];
      if ('empty' in was) continue;
      if ('table' in was) setTable(side, was.table, null);
      else {
        Object.assign(side === 'left' ? leftOptions : rightOptions, was.options);
        if (!(await loadSide(side, was.file))) return;
      }
    }
    const recipes = from.transforms;
    // A left join depends on the right preview, even if both tables have queued steps.
    if (recipes) {
      for (const side of ['right', 'left'] as const) {
        const steps = recipes[side].applied;
        if (!steps.length) continue;
        inspectSide.value = side;
        transformStack.value = createTransformStack(steps);
        await applyTransforms();
        if (!sameSteps(applied.value[side], steps)) return;
      }
    }
    let verified = true;
    if (from.check) {
      if (!(await runCompare())) return;
      const stack = decisionStack.value;
      if (stack && reviewCheck(stack.base) === from.check) {
        recoveredDecisions = from.decisions;
        decisionStack.value = createDecisionStack(stack.base, recoveredDecisions);
      } else {
        verified = false;
        notify(
          'The earlier decisions were not applied',
          'The comparison no longer comes out the same. They are offered again at the next start.',
          'error',
        );
      }
    }
    if (recipes) {
      for (const side of sides) {
        const recipe = recipes[side];
        const shown = applied.value[side];
        const stack = createTransformStack(recipe.steps);
        if (JSON.stringify(shown) === JSON.stringify(recipe.steps)) stack.steps = shown;
        else stack.past = [shown];
        transformStacks.value = { ...transformStacks.value, [side]: stack };
        saved.value = { ...saved.value, [side]: recipe.saved ? stack.steps : null };
      }
      if (!from.check || pendingSides.value.length || !verified) {
        inspectSide.value = pendingSides.value[0] ?? sides.find(unsavedSteps) ?? inspectSide.value;
        step.value = 'open';
        openMode.value = 'transform';
      }
    }
    await nextTick();
    if (!verified || !checkpoint.value || closed) return;
    restoring = false;
    await keepChanges();
    if (!closed) await call('forgetUnsaved', { id: from.id });
  } catch (e) {
    report(e);
  } finally {
    restoring = false;
  }
}

// Include reviewed PDF sources as well as files chosen inside this tab. The broker
// uses these handles to keep a save destination from replacing any original.
function origins() {
  const files = [...(props.files ?? []), leftFile.value, rightFile.value];
  return [...new Set(files.flatMap((file) => (file?.handle ? [file.handle] : [])))];
}

const smallerTables = 'Remove unneeded columns or split both tables by the same key, then compare again.';
const largeComparison = `This comparison is too large. ${smallerTables}`;

function startCheck(label: string) {
  checking.value = new AbortController();
  busy.value = label;
  sizeProblem.value = '';
  statusNote.value = '';
  return checking.value.signal;
}

function cancelCheck() {
  checking.value?.abort();
  checking.value = null;
  statusNote.value = 'Request cancelled. Compare again to start over.';
  busy.value = '';
}

function closeComparison(comparison: string) {
  void call('runTool', { kind: 'data.closeComparison', handles: [], params: { comparison } }).catch(report);
}

function releasePages() {
  if (paged.value) closeComparison(paged.value.comparison);
  paged.value = null;
}

function choosePage(event: Event) {
  const field = event.target as HTMLInputElement;
  const index = field.valueAsNumber - 1;
  // Keep showing the current page until another one arrives, including for invalid numbers.
  if (paged.value) field.valueAsNumber = paged.value.report.page.index + 1;
  void showPage(index);
}

async function showPage(index: number) {
  const session = paged.value;
  if (!session || busy.value || !Number.isInteger(index) || index < 0 || index >= session.report.page.count) return;
  busy.value = 'Loading results';
  try {
    const { comparison } = session;
    const page = (await call('runTool', { kind: 'data.page', handles: [], params: { comparison, index } })) as Pick<
      ReportPage,
      'entries' | 'page'
    >;
    if (paged.value !== session) return;
    paged.value = { comparison, report: { ...session.report, ...page } };
    reviewScrollTop.value = 0;
    if (reviewScroller.value) reviewScroller.value.scrollTop = 0;
  } catch (e) {
    if (paged.value === session) report(e);
  } finally {
    busy.value = '';
  }
}

async function runCompare() {
  if (!canOpen('match') || mappingErrors.value.length || busy.value) return;
  const from = inputs();
  if (!from.left || !from.right) return;
  const signal = startCheck(`Checking ${compareWork(from.left, from.right)}`);
  try {
    // The rows on screen are sent, so a file that changed since cannot slip into the comparison.
    const request = {
      comparison: crypto.randomUUID(),
      leftTable: from.left,
      rightTable: from.right,
      options: {
        ...reconcileOptions,
        mappings: reconcileOptions.mappings.map((m) => ({ ...m })),
      },
    };
    const fits = await comparisonFits(request, signal);
    if (signal.aborted) return;
    if (!fits) {
      sizeProblem.value = largeComparison;
      return;
    }
    busy.value = 'Comparing tables';
    releasePages();
    signal.addEventListener('abort', () => closeComparison(request.comparison), { once: true });
    const result = await invokeDataCommand<ReconcileReport | ReportPage>('dataReconcile', request);
    if (signal.aborted) {
      // Cancellation can reach the broker before the large request itself.
      if ('page' in result) closeComparison(request.comparison);
      return;
    }
    checking.value = null;
    if ('page' in result) {
      decisionStack.value = null;
      paged.value = { comparison: request.comparison, report: result };
    } else decisionStack.value = createDecisionStack(result);
    compared.value = from;
    statusFilter.value = 'all';
    searchQuery.value = '';
    reviewScrollTop.value = 0;
    if (currentReport.value) step.value = 'review';
    statusNote.value = `Compared ${result.summary.leftTotalRows.toLocaleString()} rows from ${names.value.left} and ${result.summary.rightTotalRows.toLocaleString()} from ${names.value.right}.`;
    await checkFiles();
    return true;
  } catch (e) {
    if (signal.aborted) return;
    const error = asError(e);
    if (error.code === 'invalidRequest' && error.detail.startsWith('this comparison is too large')) {
      sizeProblem.value = largeComparison;
    } else report(e);
  } finally {
    if (!signal.aborted) {
      checking.value = null;
      busy.value = '';
    }
  }
}

// A decision can remove the focused row from a filtered list. Keep undo and the arrows available.
watch(decisionStack, async () => {
  if (!reviewScroller.value?.contains(document.activeElement)) return;
  await nextTick();
  if (document.activeElement === document.body) reviewScroller.value?.focus({ preventScroll: true });
});

function applyManualDecision(entryId: string, action: DecisionAction) {
  if (!decisionStack.value) return;
  decisionStack.value = pushDecision(decisionStack.value, {
    entryId,
    action,
    note: decisionNote.value.trim(),
  });
}

function undoLastDecision() {
  if (!decisionStack.value || !canUndoDecision(decisionStack.value)) return;
  decisionStack.value = undoDecision(decisionStack.value);
}

function redoLastDecision() {
  if (!decisionStack.value || !canRedoDecision(decisionStack.value)) return;
  decisionStack.value = redoDecision(decisionStack.value);
}

function buildDraftTransformStep(): TransformStep | null {
  const col = draftTransform.column || activeTable.value?.headers[0] || '';
  switch (transformOp.value) {
    case 'sort':
      return col ? { op: 'sort', column: col, descending: draftTransform.descending, numeric: draftTransform.numeric } : null;
    case 'filter':
      return col
        ? {
            op: 'filter',
            conditions: [{ column: col, op: draftTransform.filterOp, value: draftTransform.filterValue }],
            matchAll: draftTransform.matchAll,
          }
        : null;
    case 'remove-duplicates': {
      const cols = draftTransform.dedupeColumns
        .split(',')
        .map((c) => c.trim())
        .filter(Boolean);
      const chosen = cols.length ? cols : col ? [col] : [];
      return chosen.length ? { op: 'remove-duplicates', columns: chosen, keepLast: draftTransform.keepLast } : null;
    }
    case 'split-column': {
      const into = draftTransform.splitInto
        .split(',')
        .map((c) => c.trim())
        .filter(Boolean);
      return col && into.length ? { op: 'split-column', column: col, delimiter: draftTransform.delimiter, into } : null;
    }
    case 'merge-columns': {
      const cols = draftTransform.mergeColumns
        .split(',')
        .map((c) => c.trim())
        .filter(Boolean);
      return cols.length >= 2 && draftTransform.mergeInto.trim()
        ? { op: 'merge-columns', columns: cols, separator: draftTransform.separator, into: draftTransform.mergeInto.trim() }
        : null;
    }
    case 'find-replace':
      return draftTransform.find
        ? {
            op: 'find-replace',
            column: draftTransform.column || null,
            find: draftTransform.find,
            replace: draftTransform.replace,
            caseSensitive: draftTransform.caseSensitive,
            regex: draftTransform.regex,
          }
        : null;
    case 'normalize-date':
      return col ? { op: 'normalize-date', column: col, inputConvention: draftTransform.dateConvention } : null;
    case 'normalize-phone':
      return col ? { op: 'normalize-phone', column: col, defaultCountryCode: draftTransform.countryCode.trim() } : null;
    case 'join':
      return draftTransform.leftKey && draftTransform.rightKey
        ? {
            op: 'join',
            leftKey: draftTransform.leftKey,
            rightKey: draftTransform.rightKey,
            kind: draftTransform.joinKind,
            prefix: draftTransform.joinPrefix,
          }
        : null;
    case 'append':
      return { op: 'append' };
  }
}

function queueTransformStep() {
  const built = buildDraftTransformStep();
  if (!built) {
    notify('Incomplete step', 'Fill in the required columns before adding a transform step.', 'error');
    return;
  }
  transformStack.value = addStep(transformStack.value, built);
}

function dropTransformStep(index: number) {
  transformStack.value = removeStep(transformStack.value, index);
}

function undoTransform() {
  transformStack.value = undoStep(transformStack.value);
}

function redoTransform() {
  transformStack.value = redoStep(transformStack.value);
}

async function applyTransforms() {
  const side = inspectSide.value;
  const current = side === 'left' ? leftTable.value : rightTable.value;
  if (!current || busy.value) return;
  const original = opened[side];
  const steps = transformStack.value.steps;
  const right = rightTable.value;
  busy.value = 'Applying transforms';
  try {
    const transformed = await invokeDataCommand<DataTable>('dataTransform', {
      table: original,
      // Adding the right table to itself starts from the opened one too.
      rightTable: side === 'right' ? original : right,
      steps,
    });
    applied.value = { ...applied.value, [side]: steps };
    if (side === 'left') joinedWith.value = steps.some((s) => s.op === 'join' || s.op === 'append') ? right : null;
    decisionStack.value = null;
    if (side === 'left') leftTable.value = transformed;
    else rightTable.value = transformed;
    previewScrollTop.value = 0;
    previewScrollLeft.value = 0;
    if (previewScroller.value) {
      previewScroller.value.scrollTop = 0;
      previewScroller.value.scrollLeft = 0;
    }
    statusNote.value = `Preview updated (${transformed.rows.length.toLocaleString()} rows).`;
    await checkFiles();
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}

async function saveSteps() {
  if (busy.value) return;
  const side = inspectSide.value;
  const steps = transformStacks.value[side].steps;
  busy.value = 'Saving transform steps';
  try {
    const grant = await call('pickSave', { name: side + '-steps.json' });
    if (!grant) return;
    await invokeDataCommand('dataSaveProfile', { origins: origins(), grant: grant.grant, profile: { version: 1, steps } });
    saved.value = { ...saved.value, [side]: steps };
    notify('Steps saved', 'You can load these steps on another table.');
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}

function chooseSteps() {
  const side = inspectSide.value;
  if (unsavedSteps(side)) discard.value = { go: loadSteps, side, stepsOnly: true };
  else void loadSteps();
}

async function loadSteps() {
  if (busy.value) return;
  const side = inspectSide.value;
  busy.value = 'Opening transform steps';
  try {
    const [file] = await call('pickFiles', { many: false, kinds: ['file'], only: ['json'] });
    if (!file) return;
    const profile = await invokeDataCommand<{ steps?: TransformStep[] }>('dataLoadProfile', { handle: file.handle });
    if (!Array.isArray(profile?.steps) || !profile.steps.length) {
      notify('No transform steps', 'Choose a file made with Save steps.', 'error');
      return;
    }
    const before = transformStacks.value[side];
    const stack = createTransformStack(profile.steps);
    stack.past = [...before.past, before.steps];
    transformStacks.value = { ...transformStacks.value, [side]: stack };
    saved.value = { ...saved.value, [side]: stack.steps };
    inspectSide.value = side;
    statusNote.value = 'Steps loaded. Check them before applying the preview.';
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}

async function loadProfile() {
  if (busy.value) return;
  busy.value = 'Loading profile';
  try {
    const picked = await call('pickFiles', { many: false, kinds: ['file'], only: ['json'] });
    const file = picked[0];
    if (!file) return;
    const loaded = await invokeDataCommand<ReconcileProfile>('dataLoadProfile', { handle: file.handle });
    if (loaded?.options) {
      Object.assign(reconcileOptions, defaultReconcileOptions(), loaded.options);
      if (loaded.name) profileName.value = loaded.name;
      notify('Profile loaded', loaded.name || file.name);
    } else notify('No column mapping', 'Choose a mapping profile. For transform steps, use Load steps on the Open tab.', 'error');
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}

async function saveProfile() {
  if (busy.value) return;
  busy.value = 'Saving profile';
  try {
    const grant = await call('pickSave', { name: 'comparison-profile.json' });
    if (!grant) return;
    const profile: ReconcileProfile = {
      version: 1,
      name: profileName.value.trim() || 'Comparison profile',
      options: {
        ...reconcileOptions,
        mappings: reconcileOptions.mappings.map((m) => ({ ...m })),
      },
    };
    await invokeDataCommand('dataSaveProfile', { origins: origins(), grant: grant.grant, profile });
    notify('Profile saved', 'Reusable column mapping and rules were saved.');
  } catch (e) {
    report(e);
  } finally {
    busy.value = '';
  }
}

async function exportResult(format: 'xlsx' | 'csv' | 'json') {
  const shown = currentReport.value;
  const stack = decisionStack.value;
  const session = paged.value;
  if (!shown || busy.value) return;
  let signal = startCheck('Checking report size');
  const defaultName =
    format === 'xlsx' ? 'comparison-report.xlsx' : format === 'csv' ? 'comparison-exceptions.csv' : 'comparison-report.json';
  try {
    const fits = session || (await comparisonFits({ report: shown, format }, signal));
    if (signal.aborted) return;
    if (!fits) {
      sizeProblem.value = `This report is too large to save. ${smallerTables}`;
      return;
    }
    checking.value = null;
    busy.value = 'Choosing a destination';
    const grant = await call('pickSave', { name: defaultName });
    if (!grant || closed) return;
    // The tables or rules can change while the file name is being chosen.
    if (currentReport.value !== shown) {
      notify('Nothing was saved', 'The comparison changed. Compare again, then save.', 'error');
      return;
    }
    const saving = `Saving ${format.toUpperCase()}`;
    if (session) {
      // Only the worker holds the full result. Stopping its export also closes that result.
      signal = startCheck(`${saving}. Cancelling closes these results.`);
      signal.addEventListener('abort', releasePages, { once: true });
    } else busy.value = saving;
    await invokeDataCommand('dataExport', {
      origins: origins(),
      grant: grant.grant,
      format,
      ...(session ? { comparison: session.comparison } : { report: shown }),
    });
    // The exceptions file leaves matched rows out, so it does not hold every decision.
    if (!signal.aborted && format !== 'csv') {
      savedStack.value = stack;
    }
    notify('Saved', `${grant.name} was written.`);
  } catch (e) {
    if (!signal.aborted) report(e);
  } finally {
    if (!signal.aborted) {
      checking.value = null;
      busy.value = '';
    }
  }
}

function summarizeValues(rows: Array<Record<string, string>>): string {
  if (!rows.length) return 'No row';
  return rows
    .map((row) =>
      Object.entries(row)
        .map(([k, v]) => `${k}: ${v === '' ? '—' : v}`)
        .join(' · '),
    )
    .join(' | ');
}

const statusLabels = computed<Record<MatchStatus | 'all', string>>(() => ({
  all: 'All',
  matched: 'Matched',
  changed: 'Changed',
  'left-only': 'Only in ' + names.value.left,
  'right-only': 'Only in ' + names.value.right,
  ambiguous: 'Needs your decision',
  invalid: 'Invalid',
}));
</script>

<template>
  <section class="studio" aria-label="Compare tables">
    <header class="topbar fit-760">
      <div class="row title-row">
        <button v-if="embedded" class="btn" type="button" :disabled="!!busy" @click="backToSheet">
          <AppIcon name="left" :size="16" />Back to sheet
        </button>
        <h1>Compare tables</h1>
        <span v-if="busy" class="pill busy-pill" role="status" aria-live="polite">{{ busy }}</span>
        <span v-else-if="statusNote" class="hint clip" role="status" aria-live="polite">{{ statusNote }}</span>
        <button v-if="checking" type="button" class="btn" @click="cancelCheck">Cancel</button>
        <span v-if="pendingSides.length" role="status" class="badge warn"
          >Apply preview to {{ pendingSides.map((side) => names[side]).join(' and ') }} before comparing.</span
        >
        <span v-else-if="outdated" class="badge warn" role="status">Compare again to include your changes</span>
      </div>
      <nav class="steps" role="tablist" aria-label="Comparison steps">
        <button
          v-for="(item, index) in STEPS"
          :key="item.id"
          type="button"
          role="tab"
          class="step-btn"
          :aria-selected="step === item.id"
          :aria-current="step === item.id ? 'step' : undefined"
          :aria-label="item.label"
          :title="item.label"
          :disabled="!canOpen(item.id)"
          @click="goStep(item.id)"
          @keydown="onStepKeydown($event, index)"
        >
          <AppIcon :name="item.icon" :size="18" /><span class="bar-word">{{ item.label }}</span>
        </button>
      </nav>
      <p v-if="sizeProblem" class="warning-item" role="alert">{{ sizeProblem }}</p>
      <p v-if="sensitive && settings.keepUnsaved" class="hint" role="status">
        This table or recipe may contain credentials. Recovery is off. Save your work separately.
      </p>
      <ul v-if="changedFiles.length" class="warning-list" role="alert">
        <li v-for="side in changedFiles" :key="side" class="warning-item row between wrap">
          <span>
            {{ (side === 'left' ? leftFile : rightFile)?.name }} has changed, or can no longer be read, since it was opened. The
            rows here are the ones that were opened.
          </span>
          <button type="button" class="btn" :disabled="!!busy" @click="reloadChanged(side)">Reload {{ names[side] }}</button>
        </li>
      </ul>
    </header>

    <!-- Step 1: Open & Transform -->
    <div v-if="step === 'open'" class="stage" role="tabpanel" aria-label="Open tables">
      <div class="source-grid">
        <article class="card">
          <div class="row between card-head">
            <div class="grow">
              <h2 class="clip" :title="names.left">{{ names.left }}</h2>
              <p class="hint" v-if="!leftTable">CSV, TSV, Excel, JSON, XML, HTML or Markdown</p>
            </div>
            <div class="row wrap card-actions">
              <button
                type="button"
                class="btn"
                :class="{ primary: !leftTable }"
                :disabled="!!busy"
                @click="mayDiscard(() => pickSideFile('left'), 'left')"
              >
                {{ leftTable ? 'Change file' : 'Choose first file' }}
              </button>
              <button
                type="button"
                class="btn"
                :disabled="!!busy"
                aria-label="Paste cells into first table"
                @click="openPaste('left')"
              >
                Paste cells
              </button>
            </div>
          </div>
          <div v-if="leftTable" class="meta-strip">
            <span class="badge">{{ leftTable.sourceKind.toUpperCase() }}</span>
            <span class="num">{{ countLabel(leftTable.rows.length, 'row') }}</span>
            <span class="num">{{ countLabel(leftTable.headers.length, 'column') }}</span>
            <span v-if="leftTable.warnings.length" class="badge warn">{{
              countLabel(leftTable.warnings.length, 'warning')
            }}</span>
          </div>
        </article>

        <article class="card">
          <div class="row between card-head">
            <div class="grow">
              <h2 class="clip" :title="names.right">{{ names.right }}</h2>
              <p class="hint" v-if="!rightTable">CSV, TSV, Excel, JSON, XML, HTML or Markdown</p>
            </div>
            <div class="row wrap card-actions">
              <button
                type="button"
                class="btn"
                :class="{ primary: leftTable && !rightTable }"
                :disabled="!!busy"
                @click="mayDiscard(() => pickSideFile('right'), 'right')"
              >
                {{ rightTable ? 'Change file' : 'Choose second file' }}
              </button>
              <button
                type="button"
                class="btn"
                :disabled="!!busy"
                aria-label="Paste cells into second table"
                @click="openPaste('right')"
              >
                Paste cells
              </button>
            </div>
          </div>
          <div v-if="rightTable" class="meta-strip">
            <span class="badge">{{ rightTable.sourceKind.toUpperCase() }}</span>
            <span class="num">{{ countLabel(rightTable.rows.length, 'row') }}</span>
            <span class="num">{{ countLabel(rightTable.headers.length, 'column') }}</span>
            <span v-if="rightTable.warnings.length" class="badge warn">{{
              countLabel(rightTable.warnings.length, 'warning')
            }}</span>
          </div>
        </article>
      </div>

      <div class="workspace-card">
        <div class="toolbar">
          <div class="seg compact" role="tablist" aria-label="Choose a table">
            <button
              type="button"
              role="tab"
              :title="names.left"
              :aria-selected="inspectSide === 'left'"
              :disabled="!leftTable"
              @click="inspectTable('left')"
            >
              {{ names.left }}
            </button>
            <button
              type="button"
              role="tab"
              :title="names.right"
              :aria-selected="inspectSide === 'right'"
              :disabled="!rightTable"
              @click="inspectTable('right')"
            >
              {{ names.right }}
            </button>
          </div>

          <div class="seg compact" role="tablist" aria-label="Table mode">
            <button type="button" role="tab" :aria-selected="openMode === 'preview'" @click="openMode = 'preview'">
              Preview
            </button>
            <button type="button" role="tab" :aria-selected="openMode === 'transform'" @click="openMode = 'transform'">
              Transform ({{ transformStack.steps.length }})
            </button>
          </div>

          <div v-if="activeTable" class="import-controls">
            <label v-if="activeTable.availableSheets.length > 1" class="inline-field">
              <span class="hint">Sheet</span>
              <select
                class="select compact-input"
                aria-label="Sheet"
                :value="activeImportOptions.sheet ?? activeTable.sheetName ?? ''"
                @change="changeImport('sheet', $event)"
              >
                <option v-for="sheet in activeTable.availableSheets" :key="sheet" :value="sheet">{{ sheet }}</option>
              </select>
            </label>

            <label v-if="inspectSide === 'left' ? leftFile : rightFile" class="inline-field">
              <span class="hint">Delimiter</span>
              <select
                class="select compact-input"
                aria-label="Delimiter"
                :value="activeImportOptions.delimiter ?? ''"
                @change="changeImport('delimiter', $event)"
              >
                <option value="">Auto</option>
                <option value=",">Comma (,)</option>
                <option value=";">Semicolon (;)</option>
                <option value="	">Tab</option>
                <option value="|">Pipe (|)</option>
              </select>
            </label>

            <label v-if="inspectSide === 'left' ? leftFile : rightFile" class="inline-field">
              <span class="hint">Encoding</span>
              <select
                class="select compact-input"
                aria-label="Encoding"
                :value="activeImportOptions.encoding ?? activeTable.encoding"
                @change="changeImport('encoding', $event)"
              >
                <option value="utf-8">UTF-8</option>
                <option value="utf-16">UTF-16</option>
                <option value="windows-1252">Windows-1252</option>
                <option value="iso-8859-1">ISO-8859-1</option>
              </select>
            </label>

            <label class="inline-field">
              <span class="hint">Dates</span>
              <select
                class="select compact-input"
                aria-label="Date convention"
                :value="activeImportOptions.dateConvention ?? activeTable.dateConvention"
                @change="changeImport('dateConvention', $event)"
              >
                <option value="auto">Auto (unambiguous only)</option>
                <option value="ymd">YYYY-MM-DD</option>
                <option value="dmy">DD/MM/YYYY</option>
                <option value="mdy">MM/DD/YYYY</option>
                <option value="1900">Excel 1900</option>
                <option value="1904">Excel 1904</option>
              </select>
            </label>

            <label v-if="activeTable.sourceKind === 'json' || activeTable.sourceKind === 'xml'" class="inline-field">
              <span class="hint">Records are under</span>
              <input
                class="compact-input"
                aria-label="Records are under"
                :value="activeImportOptions.recordPath ?? ''"
                @change="changeImport('recordPath', $event)"
              />
            </label>
          </div>
        </div>

        <ul v-if="activeTable?.warnings.length" class="warning-list" aria-label="Import warnings">
          <li v-for="(warning, idx) in activeTable.warnings" :key="`${warning.code}-${idx}`" class="warning-item">
            {{ comparisonWarning(warning, names) }}
          </li>
        </ul>

        <!-- Virtualized Preview Grid -->
        <div
          v-if="openMode === 'preview'"
          ref="previewScroller"
          class="grid-viewport scroll"
          tabindex="0"
          role="region"
          aria-label="Table preview"
          @scroll="onPreviewScroll"
        >
          <p v-if="!activeTable" class="empty-note muted">Choose a file above to inspect rows and column types.</p>
          <table
            v-else
            class="data-table"
            :style="{ width: `${previewTableWidth}px`, minWidth: '100%' }"
            :aria-colcount="activeTable.headers.length + 1"
          >
            <thead>
              <tr>
                <th scope="col" class="row-num" :style="{ width: `${ROW_NUMBER_WIDTH}px` }">#</th>
                <th
                  v-if="previewLeadingWidth > 0"
                  class="col-spacer"
                  aria-hidden="true"
                  :style="{ width: `${previewLeadingWidth}px` }"
                ></th>
                <th
                  v-for="col in visibleColumns"
                  :key="col.index"
                  scope="col"
                  class="data-col"
                  :style="{ width: `${COLUMN_WIDTH}px` }"
                >
                  <div class="col-head">
                    <span class="col-name" :title="col.header">{{ col.header || `Column ${col.index + 1}` }}</span>
                    <span v-if="col.meta" class="type-pill">{{ col.meta.inferred }}</span>
                    <span v-if="col.meta?.hasLeadingZeros" class="type-pill">0-padded</span>
                    <span v-if="col.meta?.hasLongDigits" class="type-pill">long ID</span>
                  </div>
                </th>
                <th
                  v-if="previewTrailingWidth > 0"
                  class="col-spacer"
                  aria-hidden="true"
                  :style="{ width: `${previewTrailingWidth}px` }"
                ></th>
              </tr>
            </thead>
            <tbody>
              <tr v-if="previewWindow.offsetY > 0" class="spacer-row" aria-hidden="true">
                <td :colspan="previewColumnSpan" :style="{ height: `${previewWindow.offsetY}px` }"></td>
              </tr>
              <tr v-for="row in visiblePreviewRows" :key="row.sourceRow" class="data-row">
                <th scope="row" class="row-num num" :style="{ width: `${ROW_NUMBER_WIDTH}px` }">{{ row.sourceRow }}</th>
                <td
                  v-if="previewLeadingWidth > 0"
                  class="col-spacer"
                  aria-hidden="true"
                  :style="{ width: `${previewLeadingWidth}px` }"
                ></td>
                <td
                  v-for="col in visibleColumns"
                  :key="col.index"
                  class="data-col"
                  :class="{ doubtful: row.doubtful?.includes(col.index) }"
                  :title="row.cells[col.index] ?? ''"
                  :style="{ width: `${COLUMN_WIDTH}px` }"
                >
                  {{ row.cells[col.index] ?? '' }}
                </td>
                <td
                  v-if="previewTrailingWidth > 0"
                  class="col-spacer"
                  aria-hidden="true"
                  :style="{ width: `${previewTrailingWidth}px` }"
                ></td>
              </tr>
              <tr v-if="previewBottomSpacer > 0" class="spacer-row" aria-hidden="true">
                <td :colspan="previewColumnSpan" :style="{ height: `${previewBottomSpacer}px` }"></td>
              </tr>
            </tbody>
          </table>
        </div>

        <!-- D05 Transform Drawer -->
        <div v-else class="transform-pane scroll" aria-label="Transform table">
          <div class="transform-form">
            <label class="field">
              <span class="label">Operation</span>
              <select v-model="transformOp" class="select" aria-label="Transform operation">
                <option value="sort">Sort</option>
                <option value="filter">Filter</option>
                <option value="remove-duplicates">Remove duplicates</option>
                <option value="split-column">Split column</option>
                <option value="merge-columns">Merge columns</option>
                <option value="find-replace">Find and replace</option>
                <option value="normalize-date">Normalize date</option>
                <option value="normalize-phone">Normalize phone</option>
                <option value="join">Join with {{ names.right }}</option>
                <option value="append">Append {{ names.right }}</option>
              </select>
            </label>

            <label
              v-if="
                transformOp !== 'merge-columns' &&
                transformOp !== 'join' &&
                transformOp !== 'append' &&
                transformOp !== 'remove-duplicates'
              "
              class="field"
            >
              <span class="label">Column</span>
              <select v-model="draftTransform.column" class="select" aria-label="Target column">
                <option v-if="transformOp === 'find-replace'" value="">All columns</option>
                <option v-for="h in activeTable?.headers ?? []" :key="h" :value="h">{{ h }}</option>
              </select>
            </label>

            <template v-if="transformOp === 'sort'">
              <label class="check-label"> <input v-model="draftTransform.descending" type="checkbox" /> Descending </label>
              <label class="check-label"> <input v-model="draftTransform.numeric" type="checkbox" /> Numeric order </label>
            </template>

            <template v-else-if="transformOp === 'filter'">
              <label class="field">
                <span class="label">Condition</span>
                <select v-model="draftTransform.filterOp" class="select" aria-label="Filter operator">
                  <option value="equals">Equals</option>
                  <option value="not-equals">Does not equal</option>
                  <option value="contains">Contains</option>
                  <option value="starts-with">Starts with</option>
                  <option value="ends-with">Ends with</option>
                  <option value="greater-than">Greater than</option>
                  <option value="less-than">Less than</option>
                  <option value="empty">Is empty</option>
                  <option value="not-empty">Is not empty</option>
                </select>
              </label>
              <label class="field">
                <span class="label">Value</span>
                <input v-model="draftTransform.filterValue" type="text" class="input" placeholder="Match value" />
              </label>
            </template>

            <template v-else-if="transformOp === 'remove-duplicates'">
              <label class="field">
                <span class="label">Columns (comma-separated)</span>
                <input v-model="draftTransform.dedupeColumns" type="text" class="input" placeholder="Invoice ID, Date" />
              </label>
              <label class="check-label"> <input v-model="draftTransform.keepLast" type="checkbox" /> Keep last duplicate </label>
            </template>

            <template v-else-if="transformOp === 'split-column'">
              <label class="field">
                <span class="label">Delimiter</span>
                <input v-model="draftTransform.delimiter" type="text" class="input" />
              </label>
              <label class="field">
                <span class="label">New column names</span>
                <input v-model="draftTransform.splitInto" type="text" class="input" placeholder="First, Last" />
              </label>
            </template>

            <template v-else-if="transformOp === 'merge-columns'">
              <label class="field">
                <span class="label">Columns (comma-separated)</span>
                <input v-model="draftTransform.mergeColumns" type="text" class="input" placeholder="First, Last" />
              </label>
              <label class="field">
                <span class="label">Separator</span>
                <input v-model="draftTransform.separator" type="text" class="input" />
              </label>
              <label class="field">
                <span class="label">Target column</span>
                <input v-model="draftTransform.mergeInto" type="text" class="input" />
              </label>
            </template>

            <template v-else-if="transformOp === 'find-replace'">
              <label class="field">
                <span class="label">Find</span>
                <input v-model="draftTransform.find" type="text" class="input" />
              </label>
              <label class="field">
                <span class="label">Replace</span>
                <input v-model="draftTransform.replace" type="text" class="input" />
              </label>
              <label class="check-label"> <input v-model="draftTransform.caseSensitive" type="checkbox" /> Match case </label>
              <label class="check-label"> <input v-model="draftTransform.regex" type="checkbox" /> Regular expression </label>
            </template>

            <template v-else-if="transformOp === 'normalize-date'">
              <label class="field">
                <span class="label">Input format</span>
                <select v-model="draftTransform.dateConvention" class="select">
                  <option value="ymd">YYYY-MM-DD</option>
                  <option value="dmy">DD/MM/YYYY</option>
                  <option value="mdy">MM/DD/YYYY</option>
                </select>
              </label>
            </template>

            <template v-else-if="transformOp === 'normalize-phone'">
              <label class="field">
                <span class="label">Default country code</span>
                <input v-model="draftTransform.countryCode" type="text" class="input" placeholder="Country code" />
              </label>
            </template>

            <template v-else-if="transformOp === 'join'">
              <label class="field">
                <span class="label">Identifies a row in {{ names.left }}</span>
                <select v-model="draftTransform.leftKey" class="select">
                  <option v-for="h in leftTable?.headers ?? []" :key="h" :value="h">
                    {{ h }}
                  </option>
                </select>
              </label>
              <label class="field">
                <span class="label">Identifies a row in {{ names.right }}</span>
                <select v-model="draftTransform.rightKey" class="select">
                  <option v-for="h in rightTable?.headers ?? []" :key="h" :value="h">
                    {{ h }}
                  </option>
                </select>
              </label>
              <label class="field">
                <span class="label">Join kind</span>
                <select v-model="draftTransform.joinKind" class="select">
                  <option value="left">Keep every row in {{ names.left }}</option>
                  <option value="inner">Keep matched rows</option>
                  <option value="full">Keep all rows</option>
                </select>
              </label>
            </template>

            <div class="row transform-actions">
              <button type="button" class="btn" :disabled="!activeTable || !!busy" @click="queueTransformStep">Add step</button>
              <button type="button" class="btn quiet" :disabled="!!busy || !canUndoStep(transformStack)" @click="undoTransform">
                Undo
              </button>
              <button type="button" class="btn quiet" :disabled="!!busy || !canRedoStep(transformStack)" @click="redoTransform">
                Redo
              </button>
              <button type="button" class="btn primary" :disabled="!activeTable || !!busy" @click="mayDiscard(applyTransforms)">
                Apply preview
              </button>
              <button type="button" class="btn" :disabled="!activeTable || !!busy" @click="chooseSteps">Load steps</button>
              <button type="button" class="btn" :disabled="!transformStack.steps.length || !!busy" @click="saveSteps">
                Save steps
              </button>
            </div>
          </div>

          <label v-if="settings.keepUnsaved && !sensitive" class="row wrap">
            <input v-model="keepTab" type="checkbox" aria-label="Keep recovery copies for this tab" />
            Keep local recovery copies for this tab, including pasted rows, filters and replacements.
          </label>
          <p v-else-if="!settings.keepUnsaved" class="hint" role="status">
            Recovery is off in Settings. Save your steps separately.
          </p>
          <p v-if="transformStack.steps.length || queued(inspectSide)" class="hint" role="status">
            {{ queued(inspectSide) ? 'Changes queued. Apply preview to update the table.' : 'Steps applied to the preview.' }}
            {{ unsavedSteps(inspectSide) ? 'Steps are unsaved. Reports do not include them.' : 'Steps saved.' }} Save steps
            includes filter and replacement values.
          </p>
          <ol
            v-if="transformStack.steps.length"
            class="step-list"
            :aria-label="queued(inspectSide) ? 'Queued transform steps' : 'Applied transform steps'"
          >
            <li v-for="(item, idx) in transformStack.steps" :key="idx" class="step-item">
              <span>{{ idx + 1 }}. {{ describeTransformStep(item, names) }}</span>
              <button
                type="button"
                class="btn quiet"
                :aria-label="`Remove step ${idx + 1}`"
                :disabled="!!busy"
                @click="dropTransformStep(idx)"
              >
                Remove
              </button>
            </li>
          </ol>
          <p v-else-if="!queued(inspectSide)" class="hint">No transform steps queued. Original files are never altered.</p>
        </div>
      </div>

      <footer class="footer-bar">
        <span class="hint">Original files stay untouched.</span>
        <button
          type="button"
          class="btn"
          :class="{ primary: bothLoaded && openMode === 'preview' }"
          :disabled="!canOpen('match')"
          @click="goStep('match')"
        >
          Match columns
        </button>
      </footer>
    </div>

    <!-- Step 2: Match columns -->
    <div v-else-if="step === 'match'" class="stage" role="tabpanel" aria-label="Match columns">
      <div class="workspace-card scroll">
        <div class="toolbar between">
          <div>
            <h2>Column mapping</h2>
            <p class="hint">
              Choose at least one column that identifies a row. Values must match exactly unless you change the rules.
            </p>
          </div>
          <div class="row">
            <button type="button" class="btn" @click="refreshSuggestedMappings">Auto-match</button>
            <button type="button" class="btn" @click="addMappingRow">Add mapping</button>
          </div>
        </div>

        <ul v-if="mappingErrors.length" class="error-list" role="alert">
          <li v-for="err in mappingErrors" :key="err">{{ err }}</li>
        </ul>

        <div
          ref="mappingScroller"
          class="mapping-viewport scroll"
          tabindex="0"
          role="region"
          aria-label="Column mappings"
          @scroll="onMappingScroll"
        >
          <table class="mapping-table" aria-label="Column mappings">
            <thead>
              <tr>
                <th scope="col" :title="names.left">{{ names.left }}</th>
                <th scope="col" :title="names.right">{{ names.right }}</th>
                <th scope="col">Identifies a row</th>
                <th scope="col">Amount</th>
                <th scope="col">Date</th>
                <th scope="col">Currency</th>
                <th scope="col">Phone</th>
                <th scope="col"><span class="sr">Remove</span></th>
              </tr>
            </thead>
            <tbody>
              <tr v-if="mappingWindow.offsetY > 0" class="spacer-row" aria-hidden="true">
                <td colspan="8" :style="{ height: `${mappingWindow.offsetY}px` }"></td>
              </tr>
              <tr v-for="{ mapping, index: idx } in visibleMappings" :key="idx">
                <td>
                  <select
                    class="select"
                    :aria-label="`${names.left} column for row ${idx + 1}`"
                    :value="mapping.left"
                    @pointerdown="openColumn = 'left' + idx"
                    @focus="openColumn = 'left' + idx"
                    @blur="openColumn = ''"
                    @change="updateMapping(idx, { left: ($event.target as HTMLSelectElement).value })"
                  >
                    <option value="">Choose column</option>
                    <option v-for="h in columnChoices(leftTable?.headers, mapping.left, 'left' + idx)" :key="h" :value="h">
                      {{ h }}
                    </option>
                  </select>
                </td>
                <td>
                  <select
                    class="select"
                    :aria-label="`${names.right} column for row ${idx + 1}`"
                    :value="mapping.right"
                    @pointerdown="openColumn = 'right' + idx"
                    @focus="openColumn = 'right' + idx"
                    @blur="openColumn = ''"
                    @change="updateMapping(idx, { right: ($event.target as HTMLSelectElement).value })"
                  >
                    <option value="">Choose column</option>
                    <option v-for="h in columnChoices(rightTable?.headers, mapping.right, 'right' + idx)" :key="h" :value="h">
                      {{ h }}
                    </option>
                  </select>
                </td>
                <td class="center">
                  <input
                    type="checkbox"
                    :aria-label="`Identifies a row, mapping ${idx + 1}`"
                    :checked="mapping.isKey"
                    @change="updateMapping(idx, { isKey: ($event.target as HTMLInputElement).checked })"
                  />
                </td>
                <td class="center">
                  <input
                    type="checkbox"
                    :aria-label="`Amount toggle for row ${idx + 1}`"
                    :checked="mapping.isAmount"
                    @change="updateMapping(idx, { isAmount: ($event.target as HTMLInputElement).checked })"
                  />
                </td>
                <td class="center">
                  <input
                    type="checkbox"
                    :aria-label="`Date toggle for row ${idx + 1}`"
                    :checked="mapping.isDate"
                    @change="updateMapping(idx, { isDate: ($event.target as HTMLInputElement).checked })"
                  />
                </td>
                <td class="center">
                  <input
                    type="checkbox"
                    :aria-label="`Currency toggle for row ${idx + 1}`"
                    :checked="mapping.isCurrency"
                    @change="updateMapping(idx, { isCurrency: ($event.target as HTMLInputElement).checked })"
                  />
                </td>
                <td class="center">
                  <input
                    type="checkbox"
                    :aria-label="`Phone toggle for row ${idx + 1}`"
                    :checked="mapping.isPhone"
                    @change="updateMapping(idx, { isPhone: ($event.target as HTMLInputElement).checked })"
                  />
                </td>
                <td>
                  <button
                    type="button"
                    class="btn quiet"
                    :aria-label="`Remove mapping ${idx + 1}`"
                    @click="removeMappingRow(idx)"
                  >
                    Remove
                  </button>
                </td>
              </tr>
              <tr v-if="mappingBottomSpacer > 0" class="spacer-row" aria-hidden="true">
                <td colspan="8" :style="{ height: `${mappingBottomSpacer}px` }"></td>
              </tr>
            </tbody>
          </table>
        </div>

        <details class="advanced">
          <summary>Advanced matching rules</summary>
          <div class="advanced-body">
            <div class="rules-grid">
              <label class="check-label"> <input v-model="reconcileOptions.trim" type="checkbox" /> Trim outer spaces </label>
              <label class="check-label">
                <input v-model="reconcileOptions.ignoreCase" type="checkbox" /> Ignore letter case
              </label>
              <label class="check-label">
                <input v-model="reconcileOptions.normalizePhone" type="checkbox" /> Normalize phone numbers
              </label>
              <label class="check-label">
                <input v-model="reconcileOptions.requireMatchingCurrency" type="checkbox" /> Require matching currency
              </label>
            </div>

            <div class="inputs-grid">
              <label class="field">
                <span class="label">Default country code</span>
                <input
                  type="text"
                  class="input"
                  placeholder="Country code"
                  :value="reconcileOptions.defaultCountryCode ?? ''"
                  @input="reconcileOptions.defaultCountryCode = setOptionalText(($event.target as HTMLInputElement).value)"
                />
              </label>
              <label class="field">
                <span class="label">Date window (days)</span>
                <input
                  type="number"
                  min="0"
                  class="input"
                  placeholder="Exact"
                  :value="reconcileOptions.dateWindowDays ?? ''"
                  @input="reconcileOptions.dateWindowDays = setOptionalNumber(($event.target as HTMLInputElement).value)"
                />
              </label>
              <label class="field">
                <span class="label">Amount tolerance (inclusive)</span>
                <input
                  type="text"
                  class="input"
                  placeholder="0.00"
                  :value="reconcileOptions.amountTolerance ?? ''"
                  @input="reconcileOptions.amountTolerance = setOptionalText(($event.target as HTMLInputElement).value)"
                />
              </label>
              <label class="field">
                <span class="label">Default currency</span>
                <input
                  type="text"
                  class="input"
                  placeholder="EUR"
                  :value="reconcileOptions.defaultCurrency ?? ''"
                  @input="reconcileOptions.defaultCurrency = setOptionalText(($event.target as HTMLInputElement).value)"
                />
              </label>
            </div>

            <div class="row between profile-bar">
              <label class="inline-field grow">
                <span class="label">Profile name</span>
                <input v-model="profileName" type="text" class="input" />
              </label>
              <div class="row">
                <button type="button" class="btn" :disabled="!!busy" @click="loadProfile">Load profile</button>
                <button type="button" class="btn" :disabled="!!busy" @click="saveProfile">Save profile</button>
              </div>
            </div>
          </div>
        </details>
      </div>

      <footer class="footer-bar">
        <button type="button" class="btn" @click="goStep('open')">Back</button>
        <span v-if="reconcileOptions.mappings.some((m) => m.isDate)" class="hint"
          >For dates like 03/04/2026, choose the order for each table in Open.</span
        >
        <button type="button" class="btn primary" :disabled="mappingErrors.length > 0 || !!busy" @click="mayDiscard(runCompare)">
          Compare tables
        </button>
      </footer>
    </div>

    <!-- Step 3: Review -->
    <div
      v-else-if="step === 'review' && currentReport"
      class="stage"
      role="tabpanel"
      aria-label="Review differences"
      @keydown="reviewKey"
    >
      <div class="row wrap">
        <label class="inline-field"
          >What to send
          <select v-model="sendScope" class="select" aria-label="What to send" :disabled="!!busy">
            <option value="summary">Summary only</option>
            <option value="exceptions">Filtered exceptions</option>
          </select>
        </label>
        <SendTo v-if="sendScope === 'summary'" title="Comparison summary (counts only)" :text="comparisonText" />
        <template v-else-if="exceptionText">
          <SendTo title="Comparison exceptions" :literal-text="exceptionText" />
          <span class="hint">Check the copy below for private information before sending.</span>
        </template>
        <span v-else-if="exceptionPreview && 'problem' in exceptionPreview" class="hint" role="status">{{
          exceptionPreview.problem
        }}</span>
      </div>
      <pre
        v-if="exceptionText"
        class="exception-preview scroll selectable"
        tabindex="0"
        role="region"
        aria-label="Exception preview"
        >{{ exceptionText() }}</pre>
      <div class="summary-strip" aria-label="Comparison summary">
        <div class="stat">
          <span class="hint">Matched</span>
          <strong class="num">{{ currentReport.summary.matched.toLocaleString() }}</strong>
        </div>
        <div class="stat">
          <span class="hint">Changed</span>
          <strong class="num">{{ currentReport.summary.changed.toLocaleString() }}</strong>
        </div>
        <div class="stat">
          <span class="hint clip" :title="names.left">Only in {{ names.left }}</span>
          <strong class="num">{{ currentReport.summary.leftOnly.toLocaleString() }}</strong>
        </div>
        <div class="stat">
          <span class="hint clip" :title="names.right">Only in {{ names.right }}</span>
          <strong class="num">{{ currentReport.summary.rightOnly.toLocaleString() }}</strong>
        </div>
        <div class="stat">
          <span class="hint">Needs your decision</span>
          <strong class="num">{{ currentReport.summary.ambiguousGroups.toLocaleString() }}</strong>
        </div>
        <div class="stat">
          <span class="hint">Invalid</span>
          <strong class="num">
            {{ (currentReport.summary.invalidLeftRows + currentReport.summary.invalidRightRows).toLocaleString() }}
          </strong>
        </div>
        <div class="stat">
          <span class="hint">Accounted</span>
          <strong class="num" :class="{ bad: !summaryBalanced }">
            {{ currentReport.summary.leftAccountedRows }}/{{ currentReport.summary.leftTotalRows }} ·
            {{ currentReport.summary.rightAccountedRows }}/{{ currentReport.summary.rightTotalRows }}
          </strong>
        </div>
      </div>

      <div v-if="currentReport.summary.currencyTotals.length" class="currency-strip" aria-label="Currency totals">
        <div v-for="tot in currentReport.summary.currencyTotals" :key="tot.currency" class="currency-chip">
          <strong>{{ tot.currency === 'UNSPECIFIED' ? 'No currency' : tot.currency }}</strong>
          <span class="num">{{ names.left }} {{ tot.leftTotal }}</span>
          <span class="num">{{ names.right }} {{ tot.rightTotal }}</span>
          <span class="num">Difference {{ tot.difference }}</span>
        </div>
      </div>

      <ul v-if="currentReport.warnings.length" class="warning-list" aria-label="Comparison notes">
        <li v-for="(warning, idx) in currentReport.warnings" :key="`${warning.code}-${idx}`" class="warning-item">
          {{ comparisonWarning(warning, names) }}
        </li>
      </ul>

      <div class="workspace-card">
        <div v-if="paged" class="toolbar wrap fit-1280">
          <span class="hint">Large comparison. Read only. Reports include all pages.</span>
          <button
            type="button"
            class="btn"
            :disabled="!!busy || !paged.report.page.index"
            @click="showPage(paged.report.page.index - 1)"
          >
            Previous page
          </button>
          <label class="inline-field">
            Page
            <input
              type="number"
              class="input compact-input"
              min="1"
              :max="paged.report.page.count"
              :value="paged.report.page.index + 1"
              :disabled="!!busy"
              aria-label="Results page"
              @change="choosePage"
            />
            of {{ paged.report.page.count }}
          </label>
          <span role="status"
            >Entries {{ (paged.report.page.start + 1).toLocaleString() }}–{{
              (paged.report.page.start + paged.report.entries.length).toLocaleString()
            }}
            of {{ paged.report.page.total.toLocaleString() }}</span
          >
          <button
            type="button"
            class="btn"
            :disabled="!!busy || paged.report.page.index + 1 >= paged.report.page.count"
            @click="showPage(paged.report.page.index + 1)"
          >
            Next page
          </button>
        </div>
        <div v-else class="toolbar wrap fit-1280">
          <div class="pill-group" role="group" aria-label="Filter by status">
            <button
              v-for="key in ['all', 'matched', 'changed', 'left-only', 'right-only', 'ambiguous', 'invalid'] as const"
              :key="key"
              type="button"
              class="btn quiet pill-btn"
              :title="statusLabels[key]"
              :aria-pressed="statusFilter === key"
              @click="statusFilter = key"
            >
              {{ statusLabels[key] }} ({{ statusCounts[key] }})
            </button>
          </div>

          <span class="hint">Arrows to move, Enter to choose, Ctrl+Z to undo</span>
          <div class="row filter-right">
            <input
              v-model="searchQuery"
              type="search"
              class="input search-input"
              aria-label="Filter entries"
              placeholder="Find a value or row"
            />
            <input
              v-model="decisionNote"
              type="text"
              class="input note-input"
              aria-label="Decision note"
              placeholder="Optional note"
            />
            <button
              type="button"
              class="btn"
              :disabled="!decisionStack || !canUndoDecision(decisionStack)"
              aria-label="Undo"
              aria-keyshortcuts="Control+z Meta+z"
              title="Undo"
              @click="undoLastDecision"
            >
              <AppIcon name="undo" :size="18" /><span class="bar-word">Undo</span>
            </button>
            <button
              type="button"
              class="btn"
              :disabled="!decisionStack || !canRedoDecision(decisionStack)"
              aria-label="Redo"
              title="Redo"
              @click="redoLastDecision"
            >
              <AppIcon name="redo" :size="18" /><span class="bar-word">Redo</span>
            </button>
          </div>
        </div>

        <div
          ref="reviewScroller"
          class="entries-viewport scroll"
          tabindex="0"
          role="region"
          aria-label="Comparison entries"
          @scroll="onReviewScroll"
        >
          <p v-if="!filteredEntries.length" class="empty-note muted">No entries match the current filter.</p>
          <div v-else class="entries-canvas">
            <div v-if="reviewWindow.offsetY > 0" :style="{ height: `${reviewWindow.offsetY}px` }" aria-hidden="true"></div>
            <article
              v-for="(entry, offset) in visibleEntries"
              :key="entry.id"
              :data-index="reviewWindow.start + offset"
              class="entry-card"
            >
              <div class="row between">
                <div class="row wrap">
                  <span class="badge" :class="`status-${entry.status}`">{{ statusLabels[entry.status] }}</span>
                  <strong>{{ entry.keyValues.join(' / ') || 'No identifier' }}</strong>
                  <span class="hint">{{ formatRowLocations(entry.leftRows, entry.rightRows, names) }}</span>
                </div>
                <span v-if="entry.decision && !(entry.split && entry.status !== 'matched')" class="badge resolved">
                  {{ formatDecisionAction(entry.decision.action, names) }}
                </span>
              </div>

              <p class="reason">{{ comparisonReason(entry, names) }}</p>

              <div class="values-grid">
                <div>
                  <span class="hint">{{ names.left }}</span>
                  <span class="selectable">{{ summarizeValues(entry.leftValues) }}</span>
                </div>
                <div>
                  <span class="hint">{{ names.right }}</span>
                  <span class="selectable">{{ summarizeValues(entry.rightValues) }}</span>
                </div>
              </div>

              <ul v-if="entry.diffs.length" class="diff-list">
                <li v-for="(diff, idx) in entry.diffs" :key="idx">
                  <strong>{{ diff.leftColumn }}:</strong>
                  <span class="selectable">{{ diff.leftValue || '—' }}</span> →
                  <span class="selectable">{{ diff.rightValue || '—' }}</span>
                  <span v-if="diff.delta" class="hint num"> (delta {{ diff.delta }})</span>
                </li>
              </ul>

              <div v-if="!paged" class="row decision-bar">
                <button type="button" :title="names.left" class="btn quiet" @click="applyManualDecision(entry.id, 'accept-left')">
                  Use {{ names.left }}
                </button>
                <button
                  type="button"
                  :title="names.right"
                  class="btn quiet"
                  @click="applyManualDecision(entry.id, 'accept-right')"
                >
                  Use {{ names.right }}
                </button>
                <button type="button" class="btn quiet" @click="applyManualDecision(entry.id, 'mark-matched')">
                  Mark matched
                </button>
                <button type="button" class="btn quiet" @click="applyManualDecision(entry.id, 'ignore')">Ignore</button>
              </div>
            </article>
            <div v-if="reviewBottomSpacer > 0" :style="{ height: `${reviewBottomSpacer}px` }" aria-hidden="true"></div>
          </div>
        </div>
      </div>

      <footer class="footer-bar">
        <button type="button" class="btn" @click="goStep('match')">Back</button>
        <button type="button" class="btn primary" @click="goStep('save')">Save results</button>
      </footer>
    </div>

    <!-- Step 4: Save -->
    <div v-else-if="step === 'save' && currentReport" class="stage" role="tabpanel" aria-label="Save results">
      <div v-if="unsavedDecisions || sides.some(unsavedSteps)" role="status" class="stack">
        <p v-if="unsavedDecisions">Review decisions are unsaved. Save an Excel or JSON report to keep them.</p>
        <p v-if="sides.some(unsavedSteps)">Transform steps are unsaved. Save them separately under Open.</p>
      </div>
      <div class="save-grid">
        <article class="card stack">
          <h2>Excel workbook (.xlsx)</h2>
          <p class="hint">Multi-sheet report with summary, matched rows, changes, and exceptions.</p>
          <button type="button" class="btn primary" :disabled="!!busy" @click="exportResult('xlsx')">Save Excel workbook</button>
        </article>

        <article class="card stack">
          <h2>CSV exceptions (.csv)</h2>
          <p class="hint">Changed, missing and invalid rows, plus those needing a decision, with their original row numbers.</p>
          <p class="hint">Exceptions only. Save Excel or JSON to keep all review decisions.</p>
          <button type="button" class="btn" :disabled="!!busy" @click="exportResult('csv')">Save CSV exceptions</button>
        </article>

        <article class="card stack">
          <h2>Structured JSON report (.json)</h2>
          <p class="hint">Complete summary, entries, and review decisions for offline audits.</p>
          <button type="button" class="btn" :disabled="!!busy" @click="exportResult('json')">Save JSON report</button>
        </article>

        <article class="card stack">
          <h2>Reusable profile (.json)</h2>
          <p class="hint">Column mappings and rules to repeat this comparison later.</p>
          <button type="button" class="btn" :disabled="!!busy" @click="saveProfile">Save mapping profile</button>
        </article>
      </div>

      <footer class="footer-bar">
        <button type="button" class="btn" @click="goStep('review')">Back</button>
        <span class="hint">Exports contain only your table data and decisions.</span>
      </footer>
    </div>

    <ModalDialog
      v-if="discard"
      :title="discard.side ? 'Discard your transform steps?' : 'Discard your review decisions?'"
      @close="answerDiscard(false)"
    >
      <p v-if="discard.side" class="muted">
        Continuing will discard unsaved steps for
        {{
          discard.leaving
            ? sides
                .filter(unsavedSteps)
                .map((side) => names[side])
                .join(' and ')
            : names[discard.side]
        }}. A report does not save these steps.
      </p>
      <p v-if="unsavedDecisions && !discard.stepsOnly" class="muted">
        Review changes have not been saved in an Excel or JSON report. Continuing replaces the comparison they belong to.
      </p>
      <div class="actions">
        <button type="button" class="btn danger" @click="answerDiscard(true)">Discard and continue</button>
        <button type="button" class="btn primary" autofocus @click="answerDiscard(false)">Keep reviewing</button>
      </div>
    </ModalDialog>

    <ModalDialog v-if="pasteOpen" :title="`Paste cells into ${ordinal[pasteSide]} table`" @close="pasteOpen = false">
      <p class="hint">Paste from a spreadsheet. The other table stays as it is.</p>
      <label class="paste-label" for="pasted-cells">Pasted cells</label>
      <textarea id="pasted-cells" v-model="pasteText" rows="8" spellcheck="false"></textarea>
      <div class="actions">
        <button type="button" class="btn" @click="pasteOpen = false">Cancel</button>
        <button type="button" class="btn primary" :disabled="!!busy || !pasteText.trim()" @click="usePasted(pasteSide)">
          Use as {{ ordinal[pasteSide] }} table
        </button>
      </div>
    </ModalDialog>
  </section>
</template>

<style scoped>
.studio {
  height: 100%;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  grid-template-rows: auto minmax(0, 1fr);
  gap: 12px;
  padding: 16px 20px;
  min-height: 0;
  overflow: hidden;
  overflow-wrap: anywhere;
}

.topbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.title-row {
  gap: 8px;
  max-width: 100%;
}
.title-row h1 {
  font-size: 20px;
  flex: none;
}
.title-row .hint {
  max-width: min(250px, 25vw);
}
.stat,
.entry-card,
.entries-canvas,
.card,
.card-head {
  min-width: 0;
}
.card-head {
  flex-wrap: wrap;
}
.card-head .grow {
  min-width: min(160px, 100%);
}
.entries-canvas {
  grid-template-columns: minmax(0, 1fr);
}
.entry-card:focus-within {
  border-color: var(--action);
}
.decision-bar button,
.pill-btn,
.seg.compact button,
.mapping-table th {
  max-width: 220px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.currency-chip,
.entry-card > .row,
.entry-card .row {
  flex-wrap: wrap;
  max-width: 100%;
}
.seg.compact button {
  flex: 0 1 auto;
}
.decision-bar button,
.pill-btn {
  display: block;
}
.values-grid > div {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  column-gap: 8px;
}
.diff-list strong {
  margin-right: 4px;
}

.steps {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  padding: 3px;
  border-radius: var(--r);
  background: var(--sunken);
  max-width: 100%;
  min-width: 0;
}

.step-btn {
  display: flex;
  align-items: center;
  gap: 7px;
  min-height: 30px;
  padding: 0 12px;
  border-radius: 7px;
  color: var(--muted);
  white-space: nowrap;
}

.step-btn[aria-selected='true'] {
  background: var(--raised);
  color: var(--ink);
  box-shadow: var(--shadow-1);
}

.step-btn:disabled {
  opacity: 0.45;
}

.stage {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-height: 0;
  min-width: 0;
  overflow: auto;
}

.source-grid,
.save-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
  min-width: 0;
}

.card,
.workspace-card {
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: var(--r-l);
  padding: 14px 16px;
}

.workspace-card {
  flex: 1 1 0%;
  min-height: 280px;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.between {
  justify-content: space-between;
}

.wrap {
  flex-wrap: wrap;
}

.meta-strip {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
  margin-top: 10px;
  font-size: 13px;
  color: var(--muted);
}

.badge,
.pill,
.type-pill {
  display: inline-flex;
  align-items: center;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 12px;
  font-weight: 550;
  background: var(--sunken);
  color: var(--ink);
}

.busy-pill,
.badge.resolved {
  background: var(--tint);
  color: var(--tint-ink);
}

.badge.warn,
.badge.status-ambiguous,
.badge.status-changed {
  background: var(--warn-tint);
  color: var(--warn);
}

.badge.status-matched {
  background: var(--tint);
  color: var(--tint-ink);
}

.badge.status-invalid {
  background: var(--danger-tint);
  color: var(--danger);
}

.toolbar {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  min-width: 0;
}

.seg.compact {
  max-width: 100%;
  flex: none;
}

.import-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-left: auto;
  min-width: 0;
  max-width: 100%;
}

.inline-field {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.compact-input {
  width: auto;
  min-height: 30px;
  padding: 4px 26px 4px 8px;
  font-size: 13px;
}

.warning-list,
.error-list {
  display: grid;
  gap: 4px;
  padding: 8px 12px;
  border-radius: var(--r);
  font-size: 13px;
}

.warning-list {
  background: var(--warn-tint);
  color: var(--warn);
}

.error-list {
  background: var(--danger-tint);
  color: var(--danger);
}

.grid-viewport,
.entries-viewport {
  flex: 1;
  contain: size;
  min-height: 120px;
  min-width: 0;
  max-width: 100%;
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--sunken);
}

.entries-viewport {
  min-height: 238px;
}
.workspace-card:not(.scroll) {
  flex: 1 0 auto;
}
.mapping-viewport {
  min-width: 0;
  max-width: 100%;
  max-height: min(360px, 46vh);
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--sunken);
}

.data-table,
.mapping-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 13px;
  background: var(--panel);
}

.data-table th,
.data-table td,
.mapping-table th,
.mapping-table td {
  padding: 6px 10px;
  border-bottom: 1px solid var(--line);
  border-right: 1px solid var(--line);
  text-align: left;
  white-space: nowrap;
}
.data-table th,
.data-table td {
  overflow: hidden;
  text-overflow: ellipsis;
}
.data-table .col-spacer {
  padding: 0;
  border: 0;
}
.data-table .col-head {
  min-width: 0;
  max-width: 100%;
}
.data-table .col-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}

.data-table thead th {
  position: sticky;
  top: 0;
  z-index: 1;
  background: var(--raised);
}
.data-table .row-num {
  position: sticky;
  left: 0;
  z-index: 1;
  background: var(--panel);
}
.data-table thead .row-num {
  z-index: 2;
  background: var(--raised);
}

.data-row {
  height: 32px;
}

.spacer-row td {
  padding: 0;
  border: 0;
}

.row-num {
  width: 56px;
  text-align: right;
  color: var(--muted);
}

.col-head {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  max-width: 100%;
}

.type-pill {
  font-size: 11px;
  color: var(--muted);
}

.doubtful {
  background: var(--warn-tint);
}

.empty-note {
  padding: 24px;
  text-align: center;
}

.transform-pane {
  flex: 1;
  contain: size;
  min-height: 120px;
  display: grid;
  gap: 12px;
  align-content: start;
}

.transform-form {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
  gap: 10px;
  align-items: end;
}

.transform-actions {
  grid-column: 1 / -1;
  flex-wrap: wrap;
}

.step-list {
  display: grid;
  gap: 6px;
}

.step-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 6px 10px;
  border-radius: var(--r);
  background: var(--sunken);
  font-size: 13px;
}

.center {
  text-align: center;
}

.advanced {
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--sunken);
  padding: 10px 12px;
}

.advanced summary {
  cursor: pointer;
  font-weight: 550;
}

.advanced-body {
  display: grid;
  gap: 12px;
  margin-top: 12px;
}

.rules-grid {
  display: flex;
  flex-wrap: wrap;
  gap: 14px;
}

.check-label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
}

.inputs-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
  gap: 10px;
}

.profile-bar {
  padding-top: 8px;
  border-top: 1px solid var(--line);
}

.exception-preview {
  flex: none;
  max-height: 22vh;
  margin: 0;
  padding: 8px;
  background: var(--panel);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.summary-strip {
  display: grid;
  grid-template-columns: repeat(7, minmax(0, 1fr));
  gap: 8px;
}

.stat {
  display: grid;
  gap: 2px;
  padding: 8px 10px;
  border-radius: var(--r);
  background: var(--panel);
  border: 1px solid var(--line);
}

.currency-strip {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.currency-chip {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  padding: 5px 10px;
  border-radius: var(--r);
  background: var(--panel);
  border: 1px solid var(--line);
  font-size: 13px;
}

.pill-group {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}

.pill-btn {
  min-height: 28px;
  padding: 0 6px;
  font-size: 13px;
}

.filter-right {
  margin-left: auto;
  flex-wrap: wrap;
}

.search-input {
  width: 210px;
  min-height: 30px;
}

.note-input {
  width: 150px;
  min-height: 30px;
}

.entries-canvas {
  display: grid;
  gap: 8px;
  padding: 8px;
}

.entry-card {
  display: grid;
  gap: 6px;
  padding: 10px 12px;
  border-radius: var(--r);
  background: var(--panel);
  border: 1px solid var(--line);
}

.reason {
  font-size: 13px;
}

.values-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
  font-size: 13px;
}

.diff-list {
  display: grid;
  gap: 2px;
  font-size: 13px;
  color: var(--muted);
}

.card-head {
  align-items: flex-start;
  gap: 10px;
  min-width: 0;
}
.card-actions {
  flex: none;
  justify-content: flex-end;
  max-width: 100%;
}
.paste-label {
  font-size: 0.85rem;
}
.dialog textarea {
  width: 100%;
  min-height: 160px;
  resize: vertical;
  padding: 10px;
  border: 1px solid var(--line);
  border-radius: var(--r);
  background: var(--panel);
  user-select: text;
}
.decision-bar {
  flex-wrap: wrap;
  padding-top: 4px;
  border-top: 1px solid var(--line);
}

.footer-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

@media (max-width: 1040px) {
  .studio {
    padding: 12px 14px;
  }
  .summary-strip {
    grid-template-columns: repeat(4, minmax(0, 1fr));
  }
  .values-grid {
    grid-template-columns: 1fr;
  }
}
@media (max-width: 860px) {
  .summary-strip {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .topbar {
    align-items: flex-start;
  }
  .footer-bar {
    flex-wrap: wrap;
  }
  .search-input,
  .note-input {
    width: min(100%, 210px);
  }
}
@media (max-width: 720px) {
  .source-grid,
  .save-grid {
    grid-template-columns: 1fr;
  }
}
</style>
