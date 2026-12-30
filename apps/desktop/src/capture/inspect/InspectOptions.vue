<script setup lang="ts">
import LanguageField from '@/components/LanguageField.vue';
import SegmentedControl from '@/components/SegmentedControl.vue';
import type InspectStage from './InspectStage.vue';
import type { CaptureTakes } from '../takes';

type InspectApi = InstanceType<typeof InspectStage>['inspect'];

defineProps<{ inspect: InspectApi; takes: CaptureTakes }>();
const emit = defineEmits<{ 'capture-again': [] }>();
</script>

<template>
  <div class="stack side">
    <div class="row">
      <button type="button" class="btn grow" data-testid="open-picture" :disabled="inspect.opening" @click="inspect.pick">
        Open a picture…
      </button>
      <button type="button" class="btn" @click="inspect.pasteFromClipboard">Paste</button>
    </div>

    <template v-if="inspect.picture">
      <p class="clip" :title="inspect.picture.file.name">
        <strong>{{ inspect.picture.file.name }}</strong>
      </p>
      <p class="muted num">{{ inspect.picture.full[0] }} × {{ inspect.picture.full[1] }} pixels</p>

      <div class="row">
        <button
          v-if="inspect.picture.take"
          type="button"
          class="btn grow"
          data-testid="copy-picture"
          @click="takes.copyTake(inspect.picture.take, false)"
        >
          Copy image
        </button>
        <button
          v-if="inspect.picture.take"
          type="button"
          class="btn primary grow"
          data-testid="save-picture"
          :disabled="takes.savingTakes.has(inspect.picture.take)"
          @click="inspect.savePictureFormatted"
        >
          Save picture…
        </button>
      </div>
      <div v-if="inspect.picture.take" class="row">
        <button type="button" class="btn grow" @click="emit('capture-again')">Capture again</button>
        <button type="button" class="btn quiet" data-testid="discard-picture" @click="inspect.forgetPicture(true)">
          Discard
        </button>
      </div>

      <div class="row">
        <button type="button" class="btn primary grow" data-testid="annotate" @click="inspect.edit('mark')">
          Annotate or redact
        </button>
        <button type="button" class="btn" @click="inspect.edit('crop')">Crop</button>
      </div>

      <h2>Colour, distance and area</h2>
      <SegmentedControl
        v-model="inspect.tool"
        label="What a click on the picture does"
        :options="[
          { value: 'colour', label: 'Colour' },
          { value: 'measure', label: 'Measure' },
          { value: 'area', label: 'Area' },
        ]"
      />
      <p v-if="inspect.pointer && inspect.tool !== 'area'" class="muted num">
        Pointer at {{ inspect.pointer.x }}, {{ inspect.pointer.y }}
      </p>
      <template v-if="inspect.tool === 'colour'">
        <p v-if="inspect.picture.width < inspect.picture.full[0]" class="muted">
          This picture is shown reduced, and colours are read from what is shown.
        </p>
        <p v-if="!inspect.picked" class="muted">Click the picture to read a colour.</p>
        <div v-else class="stack" data-testid="colour">
          <span class="swatch" :style="{ background: inspect.picked.hex }" aria-hidden="true" />
          <div v-for="value in [inspect.picked.hex, inspect.picked.rgb, inspect.picked.hsl]" :key="value" class="row">
            <code class="grow selectable">{{ value }}</code>
            <button type="button" class="btn" :aria-label="`Copy ${value}`" @click="inspect.copyText(value)">Copy</button>
          </div>
        </div>
      </template>
      <template v-else-if="inspect.tool === 'measure'">
        <p v-if="!inspect.measured" class="muted">{{ inspect.marks.length ? 'Click the other end.' : 'Click both ends.' }}</p>
        <p v-else class="num" data-testid="distance">
          <strong>{{ inspect.measured.length }} px</strong> · {{ inspect.measured.dx }} across, {{ inspect.measured.dy }} down
        </p>
      </template>
      <template v-else>
        <p class="muted num" data-testid="area">
          {{
            inspect.area
              ? `${inspect.area.w} × ${inspect.area.h} pixels at ${inspect.area.x}, ${inspect.area.y}`
              : 'Drag over the picture.'
          }}
        </p>
        <button type="button" class="btn" @click="inspect.area = inspect.middle(inspect.picture.full)">Use the middle</button>
        <div class="row">
          <button type="button" class="btn primary grow" :disabled="!inspect.area || inspect.cutting" @click="inspect.saveArea">
            Save area…
          </button>
          <button type="button" class="btn" :disabled="!inspect.area || inspect.cutting" @click="inspect.copyArea">
            Copy area
          </button>
        </div>
        <button type="button" class="btn" :disabled="!inspect.area || inspect.cutting" @click="inspect.annotateArea">
          Annotate area
        </button>
      </template>
      <p class="muted">For a table in a saved picture: open Scan, insert the picture and choose “Tables as Excel (OCR)”.</p>

      <h2>Text</h2>
      <LanguageField v-model="inspect.languages" label="Languages in the picture" />
      <button
        type="button"
        class="btn"
        data-testid="read-text"
        :disabled="inspect.reading || !inspect.languages.length"
        @click="inspect.read"
      >
        {{ inspect.reading ? 'Reading…' : 'Read the text' }}
      </button>
      <p v-if="inspect.words === ''" class="muted" role="status">No text was found.</p>
      <template v-else-if="inspect.words">
        <textarea class="input" rows="8" readonly aria-label="The text that was read" :value="inspect.words" />
        <p v-if="inspect.doubtful" class="note warn">
          {{ inspect.doubtful }} {{ inspect.doubtful === 1 ? 'word' : 'words' }} may be wrong.
        </p>
        <button type="button" class="btn" @click="inspect.copyText(inspect.words)">Copy the text</button>
      </template>
    </template>
  </div>
</template>

<style scoped>
.swatch {
  display: block;
  height: 28px;
  border-radius: var(--r-s);
  border: 1px solid var(--line);
}
.side h2 {
  margin: 8px 0 0;
  font-size: 13px;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--muted);
}
.side h2:first-child {
  margin-top: 0;
}
</style>
