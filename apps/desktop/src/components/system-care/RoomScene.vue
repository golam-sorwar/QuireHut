<script setup lang="ts">
import CareIcon from './CareIcon.vue';
import { rooms, type Room, type Hero } from '@/lib/system-care/scenes';
defineProps<{ room: Room; info: Hero; disabled?: boolean; loading?: boolean }>();
defineEmits<{ open: [task: string] }>();
</script>
<template>
  <div class="room-scene" :data-testid="room === 'overview' ? 'sc-care-welcome' : 'sc-room-' + room">
    <div class="words">
      <h2 tabindex="-1">{{ loading ? 'Checking ' + rooms[room][0] + '…' : info.title }}</h2>
      <p>{{ info.subtitle }}</p>
      <div class="facts">
        <component
          :is="task ? 'button' : 'div'"
          v-for="[icon, title, value, task] in info.facts"
          :key="title"
          class="fact"
          :disabled="task ? disabled : undefined"
          @click="task && $emit('open', task)"
        >
          <CareIcon :name="icon" /><span
            ><strong>{{ title }}</strong
            >{{ value }}</span
          >
        </component>
      </div>
      <button
        class="scene-cta"
        :disabled="disabled"
        :data-testid="room === 'overview' ? 'sc-start-check' : 'sc-primary-' + room"
        @click="$emit('open', info.task)"
      >
        {{ info.cta }}
      </button>
    </div>
    <div class="figure"><CareIcon :key="room" :name="rooms[room][1]" /></div>
  </div>
</template>
<style scoped>
.room-scene {
  display: grid;
  grid-template-columns: minmax(0, 46fr) minmax(0, 54fr);
  height: 100%;
  min-height: min-content;
  align-items: center;
  padding: clamp(12px, 2cqh, 32px) 2cqw clamp(16px, 4cqh, 54px) 5cqw;
  gap: 1cqw;
}
.words {
  justify-self: end;
  width: min(100%, 690px);
}
h2 {
  font: 680 clamp(36px, min(5.05cqw, 7.15cqh), 68px)/1.01 var(--display);
  letter-spacing: -0.05em;
  max-width: 16ch;
  text-wrap: balance;
  overflow-wrap: anywhere;
}
p {
  font-size: clamp(16px, 1.55cqw, 21px);
  line-height: 1.45;
  max-width: 36ch;
  margin-top: 1.8cqh;
  text-wrap: pretty;
}
.facts {
  display: grid;
  gap: clamp(5px, 1.3cqh, 16px);
  margin: clamp(16px, 3.8cqh, 44px) 0;
}
.fact {
  display: flex;
  width: fit-content;
  align-items: center;
  gap: clamp(12px, 1.5cqw, 22px);
  font-size: clamp(13px, 1.15cqw, 17px);
  text-align: left;
  color: white;
  line-height: 1.28;
  padding: 2px 6px;
  border-radius: 16px;
  margin-left: -6px;
}
button.fact:hover {
  background: #ffffff1a;
}
.fact strong {
  display: block;
  font: 600 clamp(15px, 1.35cqw, 20px)/1.25 var(--display);
  margin-bottom: 2px;
}
.fact img {
  width: clamp(36px, min(4.8cqw, 6.7cqh), 62px);
}
.figure {
  position: relative;
  display: grid;
  justify-items: center;
  align-items: center;
}
.figure img {
  width: min(100%, 75cqh, 590px);
  filter: drop-shadow(0 20px 14px #0001);
  animation: care-rise 0.38s var(--ease) both;
}
.figure:before {
  content: '';
  position: absolute;
  inset: auto 10% -9% 10%;
  height: 13%;
  background: radial-gradient(ellipse, #0005, transparent 70%);
  filter: blur(8px);
}
@container (max-width:680px) {
  .room-scene {
    grid-template-columns: 60fr 40fr;
    padding-left: 3cqw;
  }
  .fact {
    font-size: 13px;
  }
  .fact img {
    width: 34px;
  }
}
</style>
