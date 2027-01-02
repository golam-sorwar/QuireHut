import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Values } from './tools';
import { isSpreadsheet } from '@/spreadsheet/open';

export interface PdfTask {
  tool: string;
  files: OpenedFile[];
  values: Values;
  serial: number;
  guard?: (leave: () => void) => void;
  dirty?: () => boolean;
  busy?: () => boolean;
}

export function createFrom(file: OpenedFile): string {
  if (file.info?.type === 'image') return 'images-to-pdf';
  if (isSpreadsheet(file.name)) return 'sheets-to-pdf';
  if (/\.(pptx?|odp)$/i.test(file.name)) return 'slides-to-pdf';
  if (/\.(md|markdown)$/i.test(file.name)) return 'markdown-to-pdf';
  if (/\.(html?|txt)$/i.test(file.name)) return 'text-to-pdf';
  return 'office-to-pdf';
}
