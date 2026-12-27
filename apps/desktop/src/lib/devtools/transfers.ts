/** Developer workspaces exchange selected text. JSON tables use a separate typed handoff. */
import type { DataTable } from '@/bindings/DataTable';
import type { Table } from '@/lib/studio/transform';
import { ref } from 'vue';
import type { DevToolId } from '@/lib/devtools/catalogue';

export type TransferKind = 'text' | 'lines' | 'timestamp' | 'code-payload' | 'color-pair' | 'batch-rows';

export interface TransferPayload {
  id: string;
  sourceTool: Exclude<DevToolId, 'structured' | 'codegen' | 'email'>;
  sourceLabel: string;
  destinationTool: Exclude<DevToolId, 'structured' | 'codegen' | 'email'>;
  destinationMode: string;
  kind: TransferKind;
  summary: string;
  content: string;
  sensitive: boolean;
  createdAt: number;
}

const MAX_TRANSFER_CHARS = 128_000;
const ALLOWED_TOOLS = new Set<DevToolId>(['text', 'utilities', 'logs-env', 'http-jwt', 'design', 'codes']);

export const pendingTransfer = ref<TransferPayload | null>(null);

let transferSeq = 1;

/** Prepares a bounded in-memory transfer. Never touches clipboard, URLs, history, or localStorage. */
export function prepareTransfer(input: {
  sourceTool: DevToolId;
  sourceLabel: string;
  destinationTool: DevToolId;
  destinationMode: string;
  kind: TransferKind;
  summary: string;
  content: string;
  sensitive?: boolean;
}): { ok: true; payload: TransferPayload } | { ok: false; error: string } {
  if (!ALLOWED_TOOLS.has(input.sourceTool) || !ALLOWED_TOOLS.has(input.destinationTool)) {
    return { ok: false, error: 'Transfers are available only between the redesigned developer workspaces.' };
  }
  if (!input.content) {
    return { ok: false, error: 'Select content before opening it in another tool.' };
  }
  if (input.content.length > MAX_TRANSFER_CHARS) {
    return {
      ok: false,
      error: `Selection exceeds the ${MAX_TRANSFER_CHARS.toLocaleString('en-US')}-character transfer limit. Select a smaller excerpt.`,
    };
  }
  const payload: TransferPayload = {
    id: `xfer-${transferSeq++}`,
    sourceTool: input.sourceTool as TransferPayload['sourceTool'],
    sourceLabel: input.sourceLabel,
    destinationTool: input.destinationTool as TransferPayload['destinationTool'],
    destinationMode: input.destinationMode,
    kind: input.kind,
    summary: input.summary,
    content: input.content,
    sensitive: Boolean(input.sensitive),
    createdAt: Date.now(),
  };
  return { ok: true, payload };
}

export function clearPendingTransfer() {
  pendingTransfer.value = null;
}

export function acceptPendingTransfer(id: string): TransferPayload | null {
  const cur = pendingTransfer.value;
  if (!cur || cur.id !== id) return null;
  pendingTransfer.value = null;
  return cur;
}

/** Data Studio gets its own copy. A CSV round trip would risk changing identifiers and formula-like text. */
export function tableToDataStudio({ columns, rows }: Table, sample: boolean): DataTable {
  const sheetName = sample ? 'Sample data' : 'JSON table';
  return {
    sourceName: 'JSON Studio',
    sourceKind: 'json',
    sheetName,
    availableSheets: [sheetName],
    delimiter: null,
    encoding: 'utf-8',
    dateConvention: 'ymd',
    headers: [...columns],
    columns: columns.map((name, index) => ({
      index,
      name,
      inferred: 'text',
      emptyCount: rows.filter((r) => !r[index]).length,
      hasLeadingZeros: rows.some((r) => /^0\d+$/.test(r[index]!)),
      hasLongDigits: rows.some((r) => /^-?\d{15,}$/.test(r[index]!)),
    })),
    rows: rows.map((row, index) => ({ sourceRow: index + 1, cells: [...row] })),
    warnings: [],
  };
}
