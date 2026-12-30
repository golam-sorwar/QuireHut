import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Block } from './review';
import type { Place } from '@/notes/links/place';

export interface WordInput {
  name: string;
  rows?: string[][];
  place?: Place;
  markdown?: string;
  /** A ready start, such as a letter. */
  blocks?: Block[];
  picture?: string;
  lettersFrom?: OpenedFile;
  letterScope?: { sheet?: string; rows?: number[] };
  back?: () => void;
}
/** Consumed once by a newly opened tab. No contents in history or settings. */
export const incoming = new Map<string, WordInput>();
