/** Shared JSON Schemas kept on this computer, so several checks and documents can use the same one. */

export interface SavedSchema {
  name: string;
  text: string;
}

const store = 'quirehut.shared-schemas';
const maxSchemas = 24;
const maxName = 80;
const maxText = 65536;

function read(): SavedSchema[] {
  try {
    const list = JSON.parse(localStorage.getItem(store) || '[]');
    if (!Array.isArray(list)) return [];
    return list
      .filter((s) => s && typeof s.name === 'string' && typeof s.text === 'string')
      .map(({ name, text }: SavedSchema) => ({ name, text }))
      .slice(0, maxSchemas);
  } catch {
    return [];
  }
}

function write(list: SavedSchema[]) {
  try {
    localStorage.setItem(store, JSON.stringify(list));
  } catch {
    throw Error('The schema could not be kept. Free up space or use fewer saved schemas.');
  }
}

/** The saved schemas, oldest first. Nothing is read from the network. */
export function savedSchemas(): SavedSchema[] {
  return read();
}

/** Saves or replaces a schema under a name. Names are trimmed and kept short. */
export function saveSchema(rawName: string, text: string) {
  const name = rawName.trim();
  if (!name) throw Error('Give the schema a name.');
  if (name.length > maxName) throw Error('Use a name of up to 80 characters.');
  if (!text.trim()) throw Error('Paste the schema to save first.');
  if (text.length > maxText) throw Error('Shorten the schema to 65,536 characters before saving it.');
  const list = read().filter((s) => s.name !== name);
  if (list.length >= maxSchemas) throw Error('The shelf is full. Forget a schema to save another.');
  write([...list, { name, text }]);
}

/** Removes a saved schema by name and says whether it was there. */
export function forgetSchema(name: string): boolean {
  const list = read();
  const next = list.filter((s) => s.name !== name);
  if (next.length === list.length) return false;
  write(next);
  return true;
}
