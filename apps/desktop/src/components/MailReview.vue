<script setup lang="ts">
import { computed } from 'vue';
import type { MailMessageDetail } from '@/bindings/MailMessageDetail';
import { reviewMail } from '@/lib/mailReview';

const props = defineProps<{ detail: MailMessageDetail }>();
const emit = defineEmits<{ line: [line: number] }>();
const report = computed(() => reviewMail(props.detail));
</script>

<template>
  <section class="card stack review" data-testid="mail-review" aria-label="Message content checks">
    <h3>HTML and plain text</h3>
    <p class="hint">Compares words without applying styles. Extra spaces and line breaks are ignored.</p>
    <p v-if="report.incomplete" class="note warn">The HTML looks incomplete. Check Source for anything missed.</p>
    <p v-if="report.summary">{{ report.summary }}</p>
    <div v-else class="versions selectable">
      <div>
        <strong>Plain text</strong>
        <p>
          <template v-for="(part, i) in report.diff" :key="i"
            ><del v-if="part.kind === 'del'">{{ part.text }}</del
            ><template v-else-if="part.kind === 'same'">{{ part.text }}</template></template
          >
        </p>
      </div>
      <div>
        <strong>HTML text</strong>
        <p>
          <template v-for="(part, i) in report.diff" :key="i"
            ><ins v-if="part.kind === 'ins'">{{ part.text }}</ins
            ><template v-else-if="part.kind === 'same'">{{ part.text }}</template></template
          >
        </p>
      </div>
    </div>
    <h3>Links: {{ report.links }} · Images: {{ report.images }}</h3>
    <p class="hint">Checks HTML addresses, anchors and embedded image IDs. Remote content is never fetched or tested.</p>
    <p v-if="report.partial || report.limited" class="note warn">
      <span v-if="report.partial">Only the first 128,000 HTML characters were read. Targets may appear later. </span>
      <span v-if="report.limited">Only the first 500 references were checked.</span>
    </p>
    <ul v-if="report.issues.length">
      <li v-for="(item, i) in report.issues" :key="i">
        <button type="button" class="link" @click="emit('line', item.line)">Line {{ item.line }}</button>
        <span
          >{{ item.reason }} <code>{{ item.address }}</code></span
        >
      </li>
    </ul>
    <p v-else-if="report.links || report.images">No missing or malformed targets found in the references checked.</p>
  </section>
</template>

<style scoped>
.review {
  min-width: 0;
  overflow-wrap: anywhere;
  font-size: var(--text-m);
}
h3,
p,
ul {
  margin: 0;
}
h3 {
  font-size: var(--text-l);
}
.versions {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 220px), 1fr));
  gap: var(--gap-3);
  line-height: 1.5;
}
ins,
del {
  background: var(--warn-tint);
  font-weight: 600;
}
ul {
  padding: 0;
}
li {
  display: flex;
  align-items: baseline;
  gap: var(--gap-3);
}
.link {
  flex: none;
  min-height: 28px;
}
</style>
