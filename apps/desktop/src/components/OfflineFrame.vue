<script setup lang="ts">
import { useTemplateRef } from 'vue';
import { offlineDocument } from '@/lib/previewPolicy';

// Only the mail overlay needs to measure the document. No consumer may enable scripts or navigation.
defineOptions({ inheritAttrs: false });
defineProps<{ html: string; title: string; measureMail?: boolean }>();
defineEmits<{ load: [] }>();
const frame = useTemplateRef<HTMLIFrameElement>('frame');
defineExpose({ frame });
</script>
<template>
  <iframe
    ref="frame"
    :class="$attrs.class"
    :style="$attrs.style"
    :data-testid="$attrs['data-testid']"
    :title="title"
    :sandbox="measureMail ? 'allow-same-origin' : ''"
    :tabindex="measureMail ? -1 : undefined"
    referrerpolicy="no-referrer"
    :srcdoc="offlineDocument(html)"
    @load="$emit('load')"
  />
</template>
