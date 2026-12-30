<script setup lang="ts">
import { computed, nextTick, ref, useTemplateRef, watch } from 'vue';
import { settings } from '@/lib/store';
import type { WordEditor } from './editor';
import { paragraph } from './layout';
import { resolve, type Cut, type Tracked } from './review';

const props = defineProps<{ editor: WordEditor; tracked?: Tracked }>();
const emit = defineEmits<{ close: [] }>();
const { blocks, loaded, index, busy, draft, selected, mode, message, change, replace, focus } = props.editor;
const position = ref(0);
watch(
  () => props.tracked,
  () => (position.value = 0),
);
const move = computed(() => props.tracked?.moves[position.value]);
const aside = useTemplateRef<HTMLElement>('aside');
const heading = useTemplateRef<HTMLElement>('heading');
const commentInput = useTemplateRef<HTMLTextAreaElement>('commentInput');
defineExpose({ focus: () => heading.value?.focus(), comment: () => commentInput.value?.focus() });
async function restoreReviewFocus(pos: number) {
  await nextTick();
  const titles = aside.value?.querySelectorAll<HTMLButtonElement>('section.card button.card-title');
  if (titles && titles.length > 0) {
    titles[Math.min(Math.max(pos, 0), titles.length - 1)]?.focus();
  } else if (commentInput.value) {
    commentInput.value.focus();
  } else {
    heading.value?.focus();
  }
}
const changes = computed(() =>
  blocks.value.map((block, i) => ({ block, i })).filter(({ block }) => block.before !== undefined || block.comment),
);
const pending = computed(() => changes.value.filter(({ block }) => block.before !== undefined).length);
function initials(name?: string) {
  return (name?.trim() || 'Reviewer')
    .split(/\s+/u)
    .slice(0, 2)
    .map((part) => Array.from(part)[0])
    .join('')
    .toLocaleUpperCase();
}
function moment(value: string) {
  const date = new Date(value);
  return Number.isNaN(date.valueOf()) ? '' : date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false });
}
function resolveSome(accept: boolean, i?: number) {
  const pos = i === undefined ? 0 : changes.value.findIndex((c) => c.i === i);
  change(blocks.value.map((b, n) => (b.before !== undefined && (i === undefined || i === n) ? resolve(b, accept) : b)));
  message.value =
    i === undefined
      ? accept
        ? 'Accepted all suggestions.'
        : 'Refused all suggestions.'
      : accept
        ? 'Suggestion accepted.'
        : 'Suggestion refused.';
  void restoreReviewFocus(pos);
}
function addComment() {
  const b = selected.value;
  if (!b || b.locked || !draft.value.trim()) return;
  replace(index.value, {
    ...b,
    author: b.author ?? settings.author,
    date: b.date ?? new Date().toISOString(),
    comment: (b.comment ? b.comment + '\nReply — ' : '') + draft.value.trim(),
  });
  draft.value = '';
  message.value = b.comment ? 'Reply added.' : 'Comment added.';
  void restoreReviewFocus(changes.value.findIndex((c) => c.i === index.value));
}
function done(i: number) {
  const pos = changes.value.findIndex((c) => c.i === i);
  const b = { ...blocks.value[i]! };
  delete b.comment;
  if (b.before === undefined) {
    delete b.date;
    delete b.author;
  }
  replace(i, b);
  message.value = 'Comment removed.';
  void restoreReviewFocus(pos);
}
/** The words of a missing paragraph come back as their own paragraph, in one step that Undo takes back. */
function restore(cut: Cut) {
  if (busy.value || mode.value === 'suggest') {
    message.value = 'Switch to Editing to add the paragraph back.';
    return;
  }
  const next = blocks.value.slice();
  const encoder = new TextEncoder();
  if (
    next.length > 9999 ||
    next.reduce((n, b) => n + encoder.encode(b.text).length, 0) > 2 << 20 ||
    next.reduce((n, b) => n + (b.runs?.length ?? 0), 0) > 100_000
  ) {
    message.value = 'This copy cannot hold the earlier text. Nothing changed.';
    return;
  }
  next.splice(cut.at, 0, { text: cut.text, locked: false });
  change(next);
  message.value = `Restored the missing paragraph ${cut.at + 1}. Undo to go back.`;
  void restoreReviewFocus(changes.value.findIndex((c) => c.i === cut.at));
  focus(cut.at);
}
</script>
<template>
  <aside ref="aside" class="review scroll" aria-label="Review" @keydown.esc.stop.prevent="emit('close')">
    <h2 ref="heading" tabindex="-1">
      Review <small>{{ pending }} pending</small>
      <button type="button" class="close" aria-label="Close review" @click="emit('close')">Close</button>
    </h2>
    <section v-if="move && tracked" class="card">
      <strong>Moved text</strong>
      <small>Earlier → now. Positions only, not suggestions.</small>
      <div aria-live="polite">
        <button class="decision" :title="'Go to paragraph ' + (move.to + 1)" @click="focus(move.to)">
          Paragraph {{ move.from + 1 }} → {{ move.to + 1 }}
        </button>
        <p dir="auto" class="moved scroll">{{ blocks[move.to]!.text }}</p>
        <small>{{ position + 1 }} of {{ tracked.moves.length }}</small>
      </div>
      <div class="row">
        <button class="decision" :disabled="!position" @click="position--">Previous move</button>
        <button class="decision" :disabled="position + 1 === tracked.moves.length" @click="position++">Next move</button>
      </div>
    </section>
    <section v-for="i of tracked?.added ?? []" :key="'new' + i" class="card">
      <strong>New paragraph</strong>
      <small>The earlier copy does not have this paragraph.</small>
      <div aria-live="polite">
        <button class="decision" :title="'Go to paragraph ' + (i + 1)" @click="focus(i)">Paragraph {{ i + 1 }}</button>
        <p dir="auto" class="moved scroll">{{ blocks[i]!.text }}</p>
      </div>
    </section>
    <section v-for="cut of tracked?.removed ?? []" :key="'gone' + cut.from" class="card">
      <strong>Missing paragraph</strong>
      <small>Only in the earlier copy. Restoring adds its words as paragraph {{ cut.at + 1 }}.</small>
      <div aria-live="polite">
        <p dir="auto" class="moved scroll">{{ cut.text || '(Empty paragraph)' }}</p>
        <button class="decision" @click="restore(cut)">Restore paragraph {{ cut.at + 1 }}</button>
      </div>
    </section>
    <p class="muted">Review one paragraph at a time. Word keeps suggestions and comments. PDF and text use proposed wording.</p>
    <p v-if="loaded?.blocks.some((b) => b.before !== undefined)" class="muted">
      Accept or refuse imported text changes by paragraph. More complex changes stay in the original parts.
    </p>
    <template v-if="loaded?.comments && paragraph(selected)">
      <label class="sr" for="word-comment">Paragraph {{ index + 1 }}</label>
      <textarea
        id="word-comment"
        ref="commentInput"
        v-model="draft"
        class="input"
        rows="2"
        maxlength="4000"
        aria-label="Comment"
        :disabled="busy"
        :placeholder="'Comment on paragraph ' + (index + 1) + '…'"
      />
      <button class="btn" :disabled="busy || !draft.trim()" @click="addComment">
        {{ selected.comment ? 'Reply' : 'Add comment' }}
      </button>
    </template>
    <p v-else-if="loaded && !loaded.comments" class="muted">Imported comments are read-only. Add new comments in Word.</p>
    <div v-if="pending > 1" class="row">
      <button class="btn" :disabled="busy" @click="resolveSome(true)">Accept all</button
      ><button class="btn" :disabled="busy" @click="resolveSome(false)">Refuse all</button>
    </div>
    <section
      v-for="{ block: b, i } of changes"
      :key="i"
      class="card"
      :class="{ suggestion: b.before !== undefined && !b.comment, active: i === index }"
    >
      <button class="card-title" @click="focus(i)" :title="'Go to paragraph ' + (i + 1)">
        <span class="badge" aria-hidden="true">{{ initials(b.author) }}</span><span class="clip">{{
          b.author || 'Reviewer'
        }}</span>
        <span class="sr"> · Paragraph {{ i + 1 }}</span>
        <small v-if="b.date" :title="new Date(b.date).toLocaleString()">{{ moment(b.date) }}</small>
      </button>
      <template v-if="b.before !== undefined"
        ><del>{{ b.before }}</del
        ><ins>{{ b.text }}</ins>
        <div class="row">
          <button class="decision yes" :disabled="busy" @click="resolveSome(true, i)">Accept</button
          ><button class="decision no" :disabled="busy" @click="resolveSome(false, i)">Refuse</button>
        </div></template
      >
      <template v-if="b.comment"
        ><p>{{ b.comment }}</p>
        <button class="decision" :disabled="busy" @click="done(i)">Remove comment</button></template
      >
    </section>
    <section v-for="(note, n) of loaded?.notes" :key="'note' + n" class="card">
      <button v-if="note.index !== null" class="card-title" @click="focus(note.index)">
        <span class="badge" aria-hidden="true">{{ initials(note.author) }}</span><span class="clip">{{
          note.author || 'Reviewer'
        }}</span
        ><span class="sr"> · Paragraph {{ note.index + 1 }}</span>
        <small v-if="note.date" :title="new Date(note.date).toLocaleString()">{{ moment(note.date) }}</small>
      </button>
      <strong v-else>{{ note.author || 'Reviewer' }}</strong>

      <p>{{ note.text }}</p>
    </section>
  </aside>
</template>
<style scoped>
.review {
  position: relative;
  flex: none;
  width: 286px;
  padding: 16px;
  overflow: auto;
  font-size: 13px;
  background: var(--panel);
  border-left: 1px solid var(--line);
}
h2 {
  font-size: 14px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 4px 8px;
  border-radius: 7px;
  background: var(--sunken);
  margin: 0 0 8px;
}
small {
  font-size: 12px;
  color: var(--muted);
  font-weight: 400;
  display: block;
}
textarea {
  resize: none;
}
.review .input {
  width: 100%;
  margin: 8px 0;
}
.card {
  margin-top: 12px;
  padding: 8px 12px;
  border: 1px solid var(--line);
  border-left: 3px solid var(--blue);
  border-radius: 8px;
  overflow-wrap: anywhere;
}
.card.active {
  background: color-mix(in srgb, var(--blue) 5%, var(--panel));
}
.moved {
  max-height: 9em;
  overflow: auto;
}
.card.suggestion {
  border-left-color: var(--green);
}
.card-title {
  display: flex;
  width: 100%;
  min-height: 28px;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  font-weight: 600;
  background: transparent;
  border: none;
  padding: 0;
  text-align: left;
  color: var(--ink);
}
.card-title small {
  margin-left: auto;
}
.badge {
  height: 23px;
  min-width: 23px;
  display: grid;
  place-items: center;
  background: var(--blue);
  color: var(--panel);
  font-weight: 600;
  font-size: 12px;
  border-radius: 50%;
}
.suggestion .badge {
  background: var(--green);
}
.close,
.decision {
  color: var(--blue);
  font-weight: 500;
  min-height: 28px;
  border: none;
  padding: 1px 4px;
  background: none;
  border-radius: 5px;
}
.decision:hover {
  background: var(--sunken);
  text-decoration: underline;
}
.decision.yes {
  color: var(--green);
}
.decision.no {
  color: var(--red);
}
.card p,
.card del,
.card ins {
  display: block;
  white-space: pre-wrap;
  margin: 8px 0;
}
.card del {
  color: var(--red);
}
.card ins {
  color: var(--green);
}
.review .row {
  flex-wrap: wrap;
  margin-top: 8px;
}
@container (max-width:980px) {
  .review {
    width: 245px;
    padding: 12px;
  }
}
@container (max-width:740px) {
  .review {
    width: 100%;
    max-height: 27%;
    padding: 8px;
  }
}
</style>
