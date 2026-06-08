<script setup lang="ts">
import iconFill from '@/assets/icons/fit-fill.svg?raw'
import iconContain from '@/assets/icons/fit-contain.svg?raw'
import iconCover from '@/assets/icons/fit-cover.svg?raw'

defineProps<{
  config: Record<string, string>
  activeGroup: string
}>()

const emit = defineEmits<{
  (e: 'update', key: string, value: string): void
}>()

const fitOptions = [
  { value: 'fill',    label: 'Fill',  title: 'Stretch to fill — may distort',    icon: iconFill },
  { value: 'contain', label: 'Fit',   title: 'Show full image — may letterbox',  icon: iconContain },
  { value: 'cover',   label: 'Cover', title: 'Fill and crop — no empty space',   icon: iconCover },
]
</script>

<template>
  <!-- Layout -->
  <template v-if="activeGroup === 'layout'">
    <div class="flex items-center gap-4 py-2 border-b border-admin-border last:border-0">
      <label class="text-xs font-medium text-admin-fg w-32 shrink-0">Max height</label>
      <input
        type="range"
        min="200" max="1000" step="50"
        :value="config.max_height ?? '500'"
        class="flex-1 accent-admin-accent"
        @input="emit('update', 'max_height', ($event.target as HTMLInputElement).value)"
      />
      <span class="text-xs text-admin-muted w-12 text-right tabular-nums">
        {{ config.max_height ?? '500' }}px
      </span>
    </div>
    <div class="flex items-center gap-4 py-2 border-b border-admin-border last:border-0">
      <label class="text-xs font-medium text-admin-fg w-32 shrink-0">Image fit</label>
      <div class="flex gap-1.5">
        <button
          v-for="opt in fitOptions"
          :key="opt.value"
          :title="opt.title"
          class="flex flex-col items-center gap-1 px-2.5 py-1.5 rounded-md border transition-colors cursor-pointer"
          :class="(config.object_fit ?? 'contain') === opt.value
            ? 'bg-admin-accent-soft border-admin-accent text-admin-accent'
            : 'bg-admin-surface border-admin-border text-admin-muted hover:border-admin-muted hover:text-admin-fg'"
          @click="emit('update', 'object_fit', opt.value)"
        >
          <span class="w-7 h-7" v-html="opt.icon"></span>
          <span class="text-[10px] font-medium leading-none">{{ opt.label }}</span>
        </button>
      </div>
    </div>
  </template>

  <!-- Controls -->
  <template v-if="activeGroup === 'controls'">
    <div class="flex items-center gap-4 py-2 border-b border-admin-border last:border-0">
      <label class="text-xs font-medium text-admin-fg w-32 shrink-0">Show arrows</label>
      <input
        type="checkbox"
        class="shrink-0 cursor-pointer accent-admin-accent"
        :checked="(config.show_arrows ?? 'true') === 'true'"
        @change="emit('update', 'show_arrows', ($event.target as HTMLInputElement).checked ? 'true' : 'false')"
      />
    </div>
    <div class="flex items-center gap-4 py-2 border-b border-admin-border last:border-0">
      <label class="text-xs font-medium text-admin-fg w-32 shrink-0">Show dots</label>
      <input
        type="checkbox"
        class="shrink-0 cursor-pointer accent-admin-accent"
        :checked="(config.show_dots ?? 'true') === 'true'"
        @change="emit('update', 'show_dots', ($event.target as HTMLInputElement).checked ? 'true' : 'false')"
      />
    </div>
  </template>

  <!-- Animation -->
  <template v-if="activeGroup === 'animation'">
    <div class="flex items-center gap-4 py-2 border-b border-admin-border last:border-0">
      <label class="text-xs font-medium text-admin-fg w-32 shrink-0">Transition speed</label>
      <input
        type="range"
        min="100" max="1000" step="50"
        :value="config.transition_speed ?? '300'"
        class="flex-1 accent-admin-accent"
        @input="emit('update', 'transition_speed', ($event.target as HTMLInputElement).value)"
      />
      <span class="text-xs text-admin-muted w-14 text-right tabular-nums">
        {{ config.transition_speed ?? '300' }}ms
      </span>
    </div>
  </template>
</template>
