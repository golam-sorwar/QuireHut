/** What the small card for a new picture shows and offers. */
import type { IconName } from '@/lib/icons';

export type CardCorner = 'top-left' | 'top-right' | 'bottom-left' | 'bottom-right';

export interface CardItem {
  take: string;
  title: string;
  width?: number;
  height?: number;
}

export const CARD_ACTIONS: readonly {
  id: string;
  label: string;
  title: string;
  icon: IconName;
  primary?: boolean;
  danger?: boolean;
}[] = [
  { id: 'copy', label: 'Copy', title: 'Copy picture', icon: 'copy', primary: true },
  { id: 'save', label: 'Save', title: 'Save picture…', icon: 'save' },
  { id: 'mark', label: 'Mark', title: 'Mark picture', icon: 'pen' },
  { id: 'pin', label: 'Pin', title: 'Pin picture on screen', icon: 'pin' },
  { id: 'text', label: 'Text', title: 'Read text from picture', icon: 'scan-text' },
  { id: 'discard', label: 'Discard', title: 'Discard picture', icon: 'trash', danger: true },
];

/** The card a window was opened for. Nothing when its address names no capture. */
export function cardFromSearch(search: string): CardItem | null {
  const query = new URLSearchParams(search);
  const take = query.get('take') ?? '';
  if (!/^[0-9a-fA-F]{32}$/.test(take)) return null;
  const side = (name: string) => Number(query.get(name)) || undefined;
  return { take, title: query.get('title') || 'Picture', width: side('width'), height: side('height') };
}
