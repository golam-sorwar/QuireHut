import type { CareActivity } from '@/bindings/CareActivity';
import type { AppsInventory } from '@/bindings/AppsInventory';
import type { SystemCareSnapshot } from '@/bindings/SystemCareSnapshot';
export type { SystemCareSnapshot };

export const sections = ['cleanup', 'storage', 'apps', 'privacy', 'performance', 'maintenance'] as const;
export type InventoryKind = 'app' | 'startup' | 'background';
export type Section = (typeof sections)[number];

export function isSection(value: unknown): value is Section {
  return sections.some((section) => section === value);
}

/** A single tab's review. A change of scope or refresh invalidates prior evidence. */
export interface SystemCareContext {
  readonly tabId: string;
  readonly inventory?: InventoryKind;
  readonly refreshInventory?: boolean;
  readonly checkedApps?: AppsInventory;
  readonly checkedActivity?: CareActivity;
  readonly guidedTask?: string;
  readonly visible: boolean;
  readonly revision: number;
  readonly recursive?: boolean;
  readonly drive?: import('@/bindings/CareFolder').CareFolder | null;
  readonly busy: boolean;
  readonly error: string;
  readonly snapshot: SystemCareSnapshot | null;
  readonly folder: { readonly name: string; readonly grant: string } | null;
}

/** The host attaches the sending panel and revision. Requests never carry native commands or paths. */
export type SystemCareRequest =
  | { type: 'refresh' | 'cancel' | 'choose-folder' | 'clear-folder' }
  | { type: 'navigate'; section: Section; task?: string }
  | { type: 'checked'; apps?: AppsInventory; activity?: CareActivity }
  | { type: 'inventory'; kind: InventoryKind; refresh?: boolean };
