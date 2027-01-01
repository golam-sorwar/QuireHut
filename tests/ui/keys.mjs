// On a Mac, Home and End scroll and leave the caret where it is.
const mac = process.platform === 'darwin';
export const lineStart = mac ? 'Meta+ArrowLeft' : 'Home';
export const lineEnd = mac ? 'Meta+ArrowRight' : 'End';
export const textEnd = mac ? 'Meta+ArrowDown' : 'Control+End';
