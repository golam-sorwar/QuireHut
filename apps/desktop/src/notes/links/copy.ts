import type { OpenedFile } from '@/bindings/OpenedFile';
import { call } from '@/lib/bridge';
import { notebook } from '../notebook';
import type { Place } from './place';

/** For a link that only leads to a copy in the notebook. No file ever has this id. */
export const noOriginal = '0'.repeat(32);
/** Copies a file into the notebook, beside the notes, and says how a link names it there. */
export const keepCopy = (handle: string) => notebook<string>({ act: 'keepAttachment', handle });
/** The file that a link opens: its copy in the notebook, or else the original on this computer. */
export const fileOf = (place: Place): Promise<OpenedFile> =>
  place.copy ? notebook<OpenedFile>({ act: 'openAttachment', reference: place.copy }) : call('openPlace', { id: place.id });
