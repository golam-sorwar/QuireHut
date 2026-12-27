<script setup lang="ts">
import type { Section } from '@/lib/system-care/contract';
import CareArtwork from './CareArtwork.vue';

defineProps<{ kind: Section; title: string; subtitle: string; value: string | number; caption: string }>();
</script>

<template>
  <article class="overview" :data-section="kind">
    <CareArtwork :kind="kind" class="art" />
    <div class="copy">
      <h2>{{ title }}</h2>
      <p>{{ subtitle }}</p>
      <div v-if="$slots.default" class="care-actions"><slot /></div>
    </div>
    <div v-if="value !== '—'" class="metric">
      <strong>{{ value }}</strong><span>{{ caption }}</span>
    </div>
  </article>
</template>

<style scoped>
.overview {
  --deep: #0d5c36;
  --shade: #083a28;
  --hero-ink: #f5fff9;
  --hero-detail: rgb(255 255 255 / 0.9);
  --hero-line: rgb(255 255 255 / 0.3);
  --hero-fill: rgb(255 255 255 / 0.08);
  --hero-accent: #4ed98a;
  --hero-on-accent: #092f20;
  display: grid;
  align-items: center;
  grid-template-columns: minmax(110px, 16%) minmax(0, 1fr) auto;
  position: relative;
  isolation: isolate;
  gap: clamp(14px, 2cqw, 28px);
  border-radius: var(--r-l);
  color: var(--hero-ink);
  background:
    radial-gradient(48% 160% at 2% 115%, color-mix(in srgb, var(--hero-accent) 20%, transparent), transparent 65%),
    linear-gradient(126deg, var(--deep), var(--shade));
  padding: clamp(15px, 1.65cqw, 22px) clamp(18px, 2.2cqw, 32px);
  box-shadow: var(--shadow-1);
  overflow: hidden;
}
[data-section='apps'] {
  --deep: #1f3f6e;
  --shade: #132747;
  --hero-accent: #8cc4ff;
}
[data-section='storage'] {
  --deep: #0b5a63;
  --shade: #073a42;
  --hero-accent: #6fe0e6;
}
[data-section='performance'] {
  --deep: #7a4300;
  --shade: #452705;
  --hero-accent: #ffc45c;
}
[data-section='privacy'] {
  --deep: #47357f;
  --shade: #2a2052;
  --hero-accent: #c9b6ff;
}
[data-section='maintenance'] {
  --deep: #4c5a1c;
  --shade: #2c3610;
  --hero-accent: #cfe07a;
}
.overview::before {
  content: '';
  position: absolute;
  inset: 0;
  z-index: -1;
  background:
    repeating-radial-gradient(ellipse 180px 146px at 9% 51%, transparent 0 17px, rgb(208 255 235 / 0.13) 18px, transparent 19px),
    repeating-radial-gradient(ellipse 320px 208px at 115% 146%, transparent 0 14px, rgb(208 255 235 / 0.1) 15px, transparent 16px);
  mask-image: linear-gradient(to right, #000, transparent 30%, transparent 65%, #000);
}
.art {
  width: 100%;
  max-height: 132px;
}
h2 {
  font: 500 clamp(23px, 2.45cqw, 30px)/1.16 var(--display);
  letter-spacing: -0.035em;
}
p,
.metric span {
  color: var(--hero-detail);
  font-size: 14px;
  line-height: 1.4;
}
p {
  margin-top: 5px;
  max-width: 62ch;
}
.care-actions {
  margin-top: 15px;
}
.care-actions :deep(.btn) {
  min-height: 36px;
  padding-inline: 12px;
  color: var(--hero-ink);
  border-color: var(--hero-line);
  background: var(--hero-fill);
  box-shadow: none;
}
.care-actions :deep(.btn:hover:not(:disabled)) {
  border-color: var(--hero-ink);
  background: color-mix(in srgb, var(--hero-ink) 16%, transparent);
}
.care-actions :deep(.btn.primary) {
  color: var(--hero-on-accent);
  background: var(--hero-accent);
  border-color: transparent;
}
.care-actions :deep(.btn.primary:hover:not(:disabled)) {
  background: color-mix(in srgb, var(--hero-accent) 78%, var(--hero-ink));
}
.care-actions :deep(.btn:focus-visible) {
  outline-color: var(--hero-ink);
}
.metric {
  width: clamp(154px, 17.8cqw, 222px);
  display: grid;
  gap: 5px;
  text-align: center;
  padding: 10px 0 10px clamp(14px, 2cqw, 30px);
  border-left: 1px solid var(--hero-line);
}
.metric strong {
  font: 450 clamp(24px, 2.9cqw, 37px)/1.16 var(--display);
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.035em;
}
.metric span {
  font-size: 13px;
}
@media (min-height: 900px) {
  @container (min-width:1500px) {
    .overview {
      min-height: 232px;
    }
    .art {
      max-height: 180px;
    }
    h2 {
      font-size: 38px;
    }
    p {
      font-size: 16px;
    }
    .metric {
      width: 270px;
    }
    .metric strong {
      font-size: 46px;
    }
    .metric span {
      font-size: 14px;
    }
  }
}
@container (max-width:850px) {
  .overview {
    grid-template-columns: 90px minmax(0, 1fr) auto;
  }
  .care-actions :deep(.btn) {
    padding-inline: 9px;
    font-size: 13px;
  }
  .metric {
    width: 140px;
    padding-left: 9px;
  }
}
@container (max-width: 725px) {
  .overview {
    grid-template-columns: minmax(0, 1fr) auto;
  }
  .art {
    display: none;
  }
}
@container (max-width: 455px) {
  .overview {
    grid-template-columns: minmax(0, 1fr);
  }
  .metric {
    width: auto;
    display: flex;
    align-items: center;
    text-align: left;
    gap: 10px;
    border: none;
    padding: 0;
  }
}
:global([data-theme='contrast'] .system-care .overview) {
  --hero-ink: var(--ink);
  --hero-detail: var(--ink);
  --hero-line: var(--line);
  --hero-fill: var(--raised);
  --hero-accent: var(--action);
  --hero-on-accent: var(--on-action);
  background: var(--panel);
  border: 1px solid var(--line);
}
</style>
