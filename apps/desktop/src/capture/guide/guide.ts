/** Pure editing and Markdown export helpers for step-by-step capture guides. */

export interface GuideHiddenArea {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface GuideStepItem {
  id: string;
  heading: string;
  text: string;
  pictureHandle: string | null;
  hiddenAreas?: GuideHiddenArea[];
}

export type GuideExportFormat = 'markdown' | 'pdf' | 'word' | 'html' | 'note';

export interface GuideExportOption {
  id: GuideExportFormat;
  label: string;
  title: string;
}

export const GUIDE_EXPORT_OPTIONS: readonly GuideExportOption[] = [
  { id: 'markdown', label: 'Markdown', title: 'Export guide as Markdown' },
  { id: 'pdf', label: 'PDF', title: 'Export guide as PDF' },
  { id: 'word', label: 'Word', title: 'Export guide as Word document' },
  { id: 'html', label: 'HTML', title: 'Export guide as HTML page' },
  { id: 'note', label: 'Note', title: 'Export guide as a note' },
];

const MAX_HANDLE_LENGTH = 200;
const SINGLE_HANDLE_PATTERN = /^[A-Za-z0-9][A-Za-z0-9_-]*$/;
const TWO_PART_HANDLE_PATTERN = /^(?:still|take|media|step|frame|shot|preview)\/[A-Za-z0-9][A-Za-z0-9_-]*$/;
const THREE_PART_HANDLE_PATTERN = /^take\/[A-Za-z0-9][A-Za-z0-9_-]*\/(?:preview|thumb|frame|still)$/;

/** Accepts only opaque media handles and rejects file paths, traversal, URLs, and extensions. */
export function isSafePictureHandle(handle: string | null | undefined): handle is string {
  if (typeof handle !== 'string') return false;
  if (handle.length === 0 || handle.length > MAX_HANDLE_LENGTH) return false;
  return SINGLE_HANDLE_PATTERN.test(handle) || TWO_PART_HANDLE_PATTERN.test(handle) || THREE_PART_HANDLE_PATTERN.test(handle);
}

/** Clones a step so callers never mutate source arrays or hidden area lists in place. */
export function cloneStep(step: GuideStepItem): GuideStepItem {
  const copy: GuideStepItem = {
    id: step.id,
    heading: step.heading,
    text: step.text,
    pictureHandle: step.pictureHandle,
  };
  if (step.hiddenAreas) {
    copy.hiddenAreas = step.hiddenAreas.map((area) => ({ x: area.x, y: area.y, w: area.w, h: area.h }));
  }
  return copy;
}

/** Moves a step from `fromIdx` to `toIdx`, returning a new array unchanged if indices are invalid. */
export function moveStep(steps: readonly GuideStepItem[], fromIdx: number, toIdx: number): GuideStepItem[] {
  const next = steps.map(cloneStep);
  if (
    !Number.isInteger(fromIdx) ||
    !Number.isInteger(toIdx) ||
    fromIdx < 0 ||
    toIdx < 0 ||
    fromIdx >= next.length ||
    toIdx >= next.length ||
    fromIdx === toIdx
  ) {
    return next;
  }
  const [moved] = next.splice(fromIdx, 1);
  if (moved) {
    next.splice(toIdx, 0, moved);
  }
  return next;
}

/** Joins the step at `firstIdx` with the following step, preserving pictures and hidden parts. */
export function joinSteps(steps: readonly GuideStepItem[], firstIdx: number): GuideStepItem[] {
  const next = steps.map(cloneStep);
  if (!Number.isInteger(firstIdx) || firstIdx < 0 || firstIdx >= next.length - 1) {
    return next;
  }
  const first = next[firstIdx];
  const second = next[firstIdx + 1];
  if (!first || !second) return next;

  const heading = first.heading.trim() ? first.heading : second.heading;
  const textParts = [first.text.trim(), second.text.trim()].filter((part) => part.length > 0);
  const pictureHandle = first.pictureHandle ?? second.pictureHandle;
  const mergedHidden = [...(first.hiddenAreas ?? []), ...(second.hiddenAreas ?? [])];

  const merged: GuideStepItem = {
    id: first.id,
    heading,
    text: textParts.join('\n\n'),
    pictureHandle,
  };
  if (mergedHidden.length > 0) {
    merged.hiddenAreas = mergedHidden;
  }

  next.splice(firstIdx, 2, merged);
  return next;
}

/** Removes the step matching `id`. */
export function removeStep(steps: readonly GuideStepItem[], id: string): GuideStepItem[] {
  return steps.filter((step) => step.id !== id).map(cloneStep);
}

/** Updates fields on the step matching `id` without ever changing its `id`. */
export function updateStep(
  steps: readonly GuideStepItem[],
  id: string,
  patch: Partial<Omit<GuideStepItem, 'id'>>,
): GuideStepItem[] {
  return steps.map((step) => {
    if (step.id !== id) return cloneStep(step);
    const updated: GuideStepItem = {
      id: step.id,
      heading: patch.heading !== undefined ? patch.heading : step.heading,
      text: patch.text !== undefined ? patch.text : step.text,
      pictureHandle: patch.pictureHandle !== undefined ? patch.pictureHandle : step.pictureHandle,
    };
    const hidden = patch.hiddenAreas !== undefined ? patch.hiddenAreas : step.hiddenAreas;
    if (hidden !== undefined) {
      updated.hiddenAreas = hidden.map((area) => ({ x: area.x, y: area.y, w: area.w, h: area.h }));
    }
    return updated;
  });
}

/** Counts how many steps currently carry unflattened hidden areas. */
export function countUnflattenedHiddenSteps(steps: readonly GuideStepItem[]): number {
  let count = 0;
  for (const step of steps) {
    if (Array.isArray(step.hiddenAreas) && step.hiddenAreas.length > 0) {
      count += 1;
    }
  }
  return count;
}

/** True when any step still has hidden areas that must be flattened before export. */
export function hasUnflattenedHiddenParts(steps: readonly GuideStepItem[]): boolean {
  return countUnflattenedHiddenSteps(steps) > 0;
}

function safeAltText(text: string): string {
  return text
    .replace(/[\r\n[\]]+/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

/** Exports clean, unbranded Markdown using only safe opaque picture handles. */
export function exportGuideMarkdown(title: string, steps: readonly GuideStepItem[]): string {
  const cleanTitle = title.replace(/[\r\n]+/g, ' ').trim() || 'Guide';
  const blocks: string[] = [`# ${cleanTitle}`];

  const hiddenCount = countUnflattenedHiddenSteps(steps);
  if (hiddenCount > 0) {
    const noun = hiddenCount === 1 ? '1 step has' : `${hiddenCount} steps have`;
    blocks.push(`> Note: ${noun} hidden parts that must be flattened before exporting or sharing.`);
  }

  steps.forEach((step, index) => {
    const number = index + 1;
    const rawHeading = step.heading.replace(/[\r\n]+/g, ' ').trim() || `Step ${number}`;
    const lines: string[] = [`## ${number}. ${rawHeading}`];

    const stepHiddenCount = step.hiddenAreas?.length ?? 0;
    if (stepHiddenCount > 0) {
      const partLabel = stepHiddenCount === 1 ? '1 hidden part' : `${stepHiddenCount} hidden parts`;
      lines.push('');
      lines.push(`> Note: This step has ${partLabel}. Flatten before export so covered details cannot be recovered.`);
    }

    if (isSafePictureHandle(step.pictureHandle)) {
      lines.push('');
      lines.push(`![${safeAltText(rawHeading)}](${step.pictureHandle})`);
    }

    const body = step.text.trim();
    if (body.length > 0) {
      lines.push('');
      lines.push(body);
    }

    blocks.push(lines.join('\n'));
  });

  return `${blocks.join('\n\n')}\n`;
}
