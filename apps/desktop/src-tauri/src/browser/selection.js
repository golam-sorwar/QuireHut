// Runs on demand in a named WebKit world. No IPC, page-world globals or
// continuous selection access. A document replacement destroys the closure.
(() => {
  globalThis.qhFinish?.(null);
  const field = document.activeElement;
  const eligible = () => {
    if (!(field instanceof HTMLTextAreaElement || (field instanceof HTMLInputElement && field.type === "text"))) return false;
    const hint = [field.name, field.id, field.autocomplete, field.placeholder, field.getAttribute("aria-label"), ...Array.from(field.labels ?? [], label => label.textContent), ...(field.getAttribute("aria-labelledby") ?? "").split(/\s+/).map(id => document.getElementById(id)?.textContent)].join(" ");
    return field.isConnected && !field.disabled && !field.readOnly &&
      !/pass(?:word|code)?|credit|debit|card|cc-|cvv|cvc|secret|token|payment|otp|one.time|pin\b|verification|security.code|iban|bank|account|auth/i.test(hint) &&
      !field.form?.querySelector('input[type=password],input[autocomplete^="cc-"],input[autocomplete="one-time-code"]') &&
      !field.closest('[inert],[hidden]') && field.getClientRects().length > 0;
  };
  if (!eligible() || field.value.length > 1048576) return "";
  const start = field.selectionStart;
  const end = field.selectionEnd;
  if (end <= start || end - start > 16384) return "";
  const original = field.value;
  if (!original.slice(start, end).trim()) return "";
  const url = location.href;
  let changed = false;
  const invalidate = () => { changed = true; };
  field.addEventListener("input", invalidate);
  const clear = () => {
    field.removeEventListener("input", invalidate);
    window.removeEventListener("pagehide", clear);
    delete globalThis.qhFinish;
  };
  window.addEventListener("pagehide", clear);
  globalThis.qhFinish = (text) => {
    clear();
    if (typeof text !== "string" || !text || changed || !eligible() ||
        field !== document.activeElement || url !== location.href ||
        field.selectionStart !== start || field.selectionEnd !== end ||
        field.value !== original || (field instanceof HTMLInputElement && /[\r\n]/.test(text))) return false;
    const result = original.slice(0,start) + text + original.slice(end);
    if (field.maxLength >= 0 && result.length > field.maxLength) return false;
    return document.execCommand("insertText", false, text) && field.value === result;
  };
  return original.slice(start, end);
})()
