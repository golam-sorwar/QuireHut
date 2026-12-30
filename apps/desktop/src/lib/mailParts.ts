import { Message, toBytes, type Part } from './spam/message';

/** Describe the Raw display copy using the spam reader, returning only part metadata to the page. */
export function mailParts(raw: string) {
  const message = new Message(toBytes(raw), 12);
  const rows: { path: string; type: string; encoding: string; disposition: string }[] = [];
  let partial = message.faults.size > 0;
  function visit(part: Part, path: string) {
    if (rows.length === 200) {
      partial = true;
      return;
    }
    const type = part.last('content-type').split(';', 1)[0]!.trim().toLowerCase() || part.type;
    if (type.startsWith('multipart/') && !part.parts?.length) partial = true;
    rows.push({
      path,
      type: type.slice(0, 128),
      encoding: part.last('content-transfer-encoding').slice(0, 40),
      disposition: part.last('content-disposition').split(';', 1)[0]!.trim().slice(0, 40),
    });
    part.parts?.forEach((child, i) => visit(child, `${path}.${i + 1}`));
  }
  visit(message, '1');
  return { rows, partial };
}
