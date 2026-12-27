import { endsIn } from '@/lib/format';

/** Files that open in Document Studio. The file window offers only these. */
export const documents = ['docx', 'doc', 'odt', 'rtf', 'txt', 'html', 'htm', 'pptx', 'ppt', 'odp', 'xls'];
export const isDocument = (name: string) => endsIn(name, documents);
