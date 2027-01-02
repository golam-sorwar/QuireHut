<script setup lang="ts">
import { useId } from 'vue';
import type { WorkAction } from './action';
const scenes = {
  sheet: ['Spreadsheet Studio', "See what's in your sheet", 'Find patterns, compare lists and make the numbers add up.'],
  pdf: ['PDF Studio', 'Work on a PDF', 'Read, edit and organise a document. Keep the original.'],
  document: ['Document Studio', 'Read or write anything', 'Read a file, work on a copy or start with a blank page.'],
  notes: ['Notes & Reminders', "What's on your mind?", 'Keep your notes, tasks and reminders together in a folder you choose.'],
  api: ['API Studio', "Test it before it's built", 'Try requests, create sample data and run a server on this computer.'],
} as const;
defineProps<{ kind: keyof typeof scenes; actions: readonly WorkAction[] }>();
const id = useId();
const fill = (part: string) => 'url(#' + id + part + ')';
</script>
<template>
  <section class="studio-scene scene" :class="['studio-scene-' + kind, kind]" :aria-label="scenes[kind][0]">
    <div class="studio-scene-space">
      <div class="studio-scene-words">
        <h1>{{ scenes[kind][0] }}</h1>
        <h2>{{ scenes[kind][1] }}</h2>
        <p>{{ scenes[kind][2] }}</p>
        <div class="studio-scene-controls">
          <button
            v-for="(action, i) in actions"
            :key="action.label"
            type="button"
            :class="{ cta: i === 0 }"
            :disabled="action.disabled"
            @click="action.run()"
          >
            {{ action.label }}
          </button>
        </div>
        <slot />
      </div>
      <svg class="art studio-scene-art" viewBox="0 0 540 500" aria-hidden="true" focusable="false">
        <defs>
          <linearGradient :id="id + 'page'" x1="0" x2=".8" y1="0" y2="1">
            <stop stop-color="#fff" />
            <stop offset="1" stop-color="#dfeae9" />
          </linearGradient>
          <linearGradient :id="id + 'glass'" x2=".6" y2="1">
            <stop stop-color="var(--scene-lit)" />
            <stop offset="1" stop-color="var(--scene-shade)" />
          </linearGradient>
          <linearGradient :id="id + 'gold'" x2=".94" y2=".6">
            <stop stop-color="#fff3ac" />
            <stop offset=".68" stop-color="#ffbf3b" />
            <stop offset="1" stop-color="#ee8420" />
          </linearGradient>
          <radialGradient :id="id + 'shadow'">
            <stop stop-opacity=".48" />
            <stop offset="1" stop-opacity="0" />
          </radialGradient>
        </defs>
        <ellipse cx="288" cy="447" rx="227" ry="33" :fill="fill('shadow')" />
        <g stroke="white" fill="none" opacity=".14">
          <ellipse cx="275" cy="246" rx="230" ry="188" transform="rotate(-32 275 246)" />
          <circle cx="276" cy="246" r="217" stroke-dasharray="3 11" />
        </g>
        <g v-if="kind === 'sheet'" transform="rotate(-9 272 248)">
          <rect x="74" y="106" width="374" height="299" rx="25" fill="#83d7b6" />
          <rect x="74" y="98" width="374" height="299" rx="25" :fill="fill('page')" />
          <path d="M74 160V123Q74 98 99 98H423Q448 98 448 123V160Z" :fill="fill('glass')" />
          <g fill="#e1fff4">
            <circle v-for="i in 3" :key="i" :cx="82 + i * 22" cy="129" r="6" />
            <rect x="347" y="124" width="72" height="10" rx="5" />
          </g>
          <path
            d="M74 208H448M74 256H448M74 304H448M74 352H448M137 160V397M237 160V397M338 160V397"
            stroke="#bcdad2"
            stroke-width="2"
            fill="none"
          />
          <g fill="#8fb5a7"><rect v-for="i in 5" :key="i" x="96" :y="131 + i * 48" width="21" height="8" rx="4" /></g>
          <rect x="137" y="208" width="100" height="48" stroke="#0c8058" stroke-width="4" fill="#b9efd9" />
          <circle cx="237" cy="256" r="7" fill="#08774d" />
          <rect x="239" y="162" width="97" height="44" fill="#f7dbab" />
          <g transform="translate(220 184)">
            <rect x="3" y="157" width="52" height="108" rx="10" fill="#096149" />
            <rect y="150" width="52" height="108" rx="10" :fill="fill('glass')" />
            <rect x="78" y="104" width="52" height="161" rx="10" fill="#13694f" />
            <rect x="75" y="97" width="52" height="161" rx="10" fill="#49dba2" />
            <rect x="153" y="42" width="52" height="223" rx="10" fill="#c56c1b" />
            <rect x="150" y="35" width="52" height="223" rx="10" :fill="fill('gold')" />
          </g>
        </g>
        <g v-else-if="kind === 'document' || kind === 'pdf'" transform="rotate(-10 260 250)">
          <rect x="136" y="81" width="276" height="355" rx="22" fill="#81acf9" transform="rotate(19 274 258)" />
          <rect x="130" y="72" width="276" height="355" rx="22" fill="#c3d9fc" transform="rotate(10 268 250)" />
          <path d="M144 58H325L397 130V393Q397 415 375 415H144Q122 415 122 393V80Q122 58 144 58" :fill="fill('page')" />
          <path d="M325 58L397 130H345Q325 130 325 110Z" fill="#a5c7ff" />
          <path d="M163 133H280" stroke="#2854bc" stroke-width="19" stroke-linecap="round" />
          <rect x="156" y="217" width="173" height="25" rx="4" fill="#ffe4a0" />
          <g stroke="#8297b4" stroke-width="9" stroke-linecap="round">
            <path v-for="i in 7" :key="i" :d="'M164 ' + (148 + i * 27) + 'h' + (i % 4 ? 182 : 90)" />
          </g>
          <g transform="rotate(41 362 289)">
            <rect x="339" y="140" width="45" height="207" rx="6" :fill="fill('gold')" />
            <rect x="339" y="115" width="45" height="43" rx="10" fill="#376bd0" />
            <rect x="339" y="152" width="45" height="13" fill="#96a7bf" />
            <path d="M339 347H384L361 406Z" fill="#e8c496" />
            <path d="M353 385H369L361 406Z" fill="#263859" />
          </g>
        </g>
        <g v-else-if="kind === 'notes'" transform="rotate(-8 260 240)">
          <rect x="124" y="94" width="309" height="326" rx="26" fill="#76310c" />
          <rect x="116" y="84" width="309" height="326" rx="26" :fill="fill('gold')" />
          <rect x="116" y="72" width="308" height="325" rx="26" :fill="fill('page')" />
          <g stroke="#713f2c" fill="none" stroke-width="12" stroke-linecap="round">
            <path v-for="i in 6" :key="i" :d="'M' + (103 + i * 47) + ' 57v39'" />
          </g>
          <g v-for="i in 3" :key="i" :transform="'translate(160 ' + (89 + i * 63) + ')'">
            <rect width="29" height="29" rx="8" stroke="#148359" stroke-width="3" :fill="i === 1 ? '#148359' : 'none'" />
            <path v-if="i === 1" d="M7 14l5 6L23 8" stroke="white" fill="none" stroke-width="3" />
            <rect x="49" y="8" :width="i === 2 ? 121 : 158" height="12" rx="6" fill="#ae9785" />
          </g>
          <g transform="rotate(21 389 338)">
            <circle cx="390" cy="346" r="87" fill="#a14712" />
            <circle cx="390" cy="339" r="87" :fill="fill('gold')" />
            <circle cx="390" cy="339" r="69" fill="#fffdf3" />
            <path d="M390 296v44l30 13" stroke="#793709" stroke-width="9" stroke-linecap="round" fill="none" />
          </g>
        </g>
        <g v-else transform="rotate(-9 280 240)">
          <rect x="72" y="110" width="404" height="295" rx="34" fill="#c5afff" />
          <rect x="72" y="102" width="404" height="295" rx="34" :fill="fill('page')" />
          <rect x="88" y="118" width="372" height="263" rx="21" :fill="fill('glass')" />
          <circle v-for="i in 3" :key="i" :cx="100 + i * 21" cy="143" r="6" fill="#f4eaff" />
          <path
            d="M212 198l-69 56 69 56m125-112 69 56-69 56"
            stroke="white"
            stroke-width="19"
            fill="none"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <path d="M301 180l-56 147" stroke="#efdcff" stroke-width="19" stroke-linecap="round" />
          <circle cx="403" cy="363" r="66" fill="#07533e" />
          <circle cx="403" cy="356" r="66" fill="#1ba975" />
          <path
            d="M375 355l20 20 38-41"
            fill="none"
            stroke="white"
            stroke-width="12"
            stroke-linejoin="round"
            stroke-linecap="round"
          />
        </g>
      </svg>
    </div>
  </section>
</template>
<style scoped>
.studio-scene {
  flex: 1;
  min-width: 0;
  min-height: 0;
  height: 100%;
  width: 100%;
  container-type: size;
  color: #fff;
  overflow: auto;
  background-color: var(--scene-night);
  background: radial-gradient(ellipse at 82% 26%, var(--scene-lit) 0%, var(--scene-shade) 47%, var(--scene-night) 96%);
  text-align: left;
  isolation: isolate;
}
.studio-scene-sheet {
  --scene-lit: #1fa06b;
  --scene-shade: #0c6645;
  --scene-night: #06281d;
}
.studio-scene-pdf,
.studio-scene-document {
  --scene-lit: #4b82f5;
  --scene-shade: #2350bd;
  --scene-night: #101c50;
}
.studio-scene-notes {
  --scene-lit: #e98a2b;
  --scene-shade: #a84d10;
  --scene-night: #43170f;
}
.studio-scene-api {
  --scene-lit: #9270f4;
  --scene-shade: #5d3bc4;
  --scene-night: #20114a;
}
.studio-scene-space {
  min-height: 100%;
  display: grid;
  grid-template-columns: 1fr 1.04fr;
  align-items: center;
  margin: auto;
  max-width: 1780px;
  padding: 5cqh 4cqw 6cqh 7cqw;
  gap: 2cqw;
  box-sizing: border-box;
}
.studio-scene-words {
  min-width: 0;
}
.studio-scene h1 {
  color: #fff;
  font: 580 clamp(15px, 1.4cqw, 22px)/1.3 var(--display);
  opacity: 0.94;
  letter-spacing: -0.02em;
}
.studio-scene h2 {
  color: #fff;
  font: 690 clamp(35px, min(5.2cqw, 8.4cqh), 80px)/1.01 var(--display);
  margin: clamp(16px, 3cqh, 38px) 0 0;
  letter-spacing: -0.052em;
  text-wrap: balance;
  max-width: 14ch;
  overflow-wrap: anywhere;
}
.studio-scene p {
  color: #fff;
  max-width: 35ch;
  font-size: clamp(16px, 1.48cqw, 23px);
  line-height: 1.52;
  opacity: 0.94;
  margin: 2.9cqh 0 4cqh;
  text-wrap: pretty;
}
.studio-scene-controls {
  display: flex;
  flex-wrap: wrap;
  gap: 3px 20px;
  align-items: center;
}
.studio-scene-controls button {
  font-size: clamp(14px, 1.13cqw, 18px);
  font-weight: 550;
  min-height: 40px;
  padding: 5px 0;
  border: none;
  background: none;
  cursor: pointer;
  color: white;
  transition:
    opacity 150ms ease,
    transform 150ms ease;
  text-align: left;
}
.studio-scene-controls button:not(.cta):hover {
  text-decoration: underline;
  text-underline-offset: 5px;
}
.studio-scene-controls .cta {
  font-weight: 650;
  flex: 0 0 auto;
  background: white;
  color: var(--scene-night);
  border-radius: 11px;
  padding: 13px 22px;
  box-shadow: 0 5px 14px #0002;
}
.studio-scene-controls .cta:hover {
  transform: translateY(-2px);
}
.studio-scene-controls button:focus-visible {
  outline: 3px solid white;
  outline-offset: 4px;
}
.studio-scene-controls button:disabled {
  opacity: 0.6;
  cursor: default;
}
.studio-scene-art {
  width: 100%;
  max-height: 85cqh;
  filter: drop-shadow(0 16px 27px #0002);
  animation: studio-scene-settle 160ms ease-out;
}
@keyframes studio-scene-settle {
  from {
    transform: translateY(7px);
    opacity: 0.75;
  }
}
@container (max-width:680px) {
  .studio-scene {
    background: radial-gradient(ellipse at 50% 14%, var(--scene-lit) 0%, var(--scene-shade) 45%, var(--scene-night) 88%);
  }
  .studio-scene-space {
    grid-template-columns: 1fr;
    padding: 5cqw 8cqw;
  }
  .studio-scene-art {
    grid-row: 1;
    max-height: 35cqh;
    margin: auto;
  }
  .studio-scene h2 {
    max-width: 100%;
  }
}
:global([data-theme='contrast']) .studio-scene {
  background: #071019;
}
@media (forced-colors: active) {
  .studio-scene-controls button {
    border: 1px solid ButtonText;
    padding-inline: 8px;
  }
  .studio-scene-art {
    forced-color-adjust: none;
  }
}
@media (prefers-reduced-motion: reduce) {
  .studio-scene-art {
    animation: none;
  }
  .studio-scene-controls button {
    transition: none;
  }
  .studio-scene-controls .cta:hover {
    transform: none;
  }
}
</style>
