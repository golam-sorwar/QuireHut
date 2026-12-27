import type { OpenedFile } from '@/bindings/OpenedFile';
import type { Place } from '@/notes/links/place';

export interface WordInput {
  name: string;
  rows?: string[][];
  place?: Place;
  markdown?: string;
  picture?: string;
  lettersFrom?: OpenedFile;
  back?: () => void;
}
/** Consumed once by a newly opened tab. No contents in history or settings. */
export const incoming = new Map<string, WordInput>();
