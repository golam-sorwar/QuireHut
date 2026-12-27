/** Files that open directly in the read-only sheet view. */
export function isSpreadsheet(name: string) {
  return /\.(csv|tsv|xlsx|xlsm|ods)$/i.test(name);
}
