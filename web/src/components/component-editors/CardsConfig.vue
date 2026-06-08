<script setup lang="ts">
defineProps<{
  config: Record<string, string>
  activeGroup: string
}>()

const emit = defineEmits<{
  (e: 'update', key: string, value: string): void
}>()

const SHAPES = [
  { value: 'sharp', label: 'Sharp', desc: 'No rounding — architectural, editorial feel' },
  { value: 'soft', label: 'Soft', desc: 'Subtle rounding — modern default' },
  { value: 'rounded', label: 'Rounded', desc: 'Generous rounding — friendly, approachable' },
]

const DEPTHS = [
  { value: 'flat', label: 'Flat', desc: 'No shadows — clean and minimal' },
  { value: 'subtle', label: 'Subtle', desc: 'Light shadow — gentle depth cue' },
  { value: 'elevated', label: 'Elevated', desc: 'Pronounced shadow — cards float above the page' },
]

const BORDERS = [
  { value: 'none', label: 'None', desc: 'No borders — relies on shadow for separation' },
  { value: 'hairline', label: 'Hairline', desc: 'Very subtle border — just enough to define edges' },
  { value: 'visible', label: 'Visible', desc: 'Clear border — strong card definition' },
]

const IMAGE_STYLES = [
  { value: 'dominant', label: 'Dominant', desc: 'Large image top, text below — classic blog card' },
  { value: 'glass', label: 'Glass', desc: 'Image fills card, frosted text overlay' },
  { value: 'banner', label: 'Banner', desc: 'Compact image strip with gradient fade' },
  { value: 'tint', label: 'Tint', desc: 'Full image with accent-colored overlay' },
  { value: 'cutout', label: 'Cutout', desc: 'Circular crop beside text' },
  { value: 'none', label: 'None', desc: 'Text-only — image hidden even if set' },
]
</script>

<template>
  <template v-if="activeGroup === 'style'">
    <!-- Shape -->
    <label class="text-xs font-medium text-admin-fg block mb-2">Shape</label>
    <div class="flex flex-col gap-1.5 mb-4">
      <button
        v-for="s in SHAPES"
        :key="s.value"
        class="flex flex-col items-start px-3 py-2 rounded-md border transition-colors cursor-pointer text-left"
        :class="(config.shape ?? 'soft') === s.value
          ? 'bg-admin-accent-soft border-admin-accent text-admin-accent'
          : 'bg-admin-surface border-admin-border text-admin-fg hover:border-admin-muted'"
        @click="emit('update', 'shape', s.value)"
      >
        <span class="text-xs font-medium">{{ s.label }}</span>
        <span class="text-[10px] opacity-70">{{ s.desc }}</span>
      </button>
    </div>

    <!-- Depth -->
    <label class="text-xs font-medium text-admin-fg block mb-2">Depth</label>
    <div class="flex flex-col gap-1.5 mb-4">
      <button
        v-for="d in DEPTHS"
        :key="d.value"
        class="flex flex-col items-start px-3 py-2 rounded-md border transition-colors cursor-pointer text-left"
        :class="(config.depth ?? 'subtle') === d.value
          ? 'bg-admin-accent-soft border-admin-accent text-admin-accent'
          : 'bg-admin-surface border-admin-border text-admin-fg hover:border-admin-muted'"
        @click="emit('update', 'depth', d.value)"
      >
        <span class="text-xs font-medium">{{ d.label }}</span>
        <span class="text-[10px] opacity-70">{{ d.desc }}</span>
      </button>
    </div>

    <!-- Borders -->
    <label class="text-xs font-medium text-admin-fg block mb-2">Borders</label>
    <div class="flex flex-col gap-1.5">
      <button
        v-for="b in BORDERS"
        :key="b.value"
        class="flex flex-col items-start px-3 py-2 rounded-md border transition-colors cursor-pointer text-left"
        :class="(config.borders ?? 'hairline') === b.value
          ? 'bg-admin-accent-soft border-admin-accent text-admin-accent'
          : 'bg-admin-surface border-admin-border text-admin-fg hover:border-admin-muted'"
        @click="emit('update', 'borders', b.value)"
      >
        <span class="text-xs font-medium">{{ b.label }}</span>
        <span class="text-[10px] opacity-70">{{ b.desc }}</span>
      </button>
    </div>
  </template>

  <template v-if="activeGroup === 'image'">
    <label class="text-xs font-medium text-admin-fg block mb-2">Image Style</label>
    <p class="text-[10px] text-admin-muted mb-3">Default cover image treatment for cards across the site. Spaces can override per-space.</p>
    <div class="flex flex-col gap-1.5">
      <button
        v-for="s in IMAGE_STYLES"
        :key="s.value"
        class="flex flex-col items-start px-3 py-2 rounded-md border transition-colors cursor-pointer text-left"
        :class="(config.image_style ?? 'dominant') === s.value
          ? 'bg-admin-accent-soft border-admin-accent text-admin-accent'
          : 'bg-admin-surface border-admin-border text-admin-fg hover:border-admin-muted'"
        @click="emit('update', 'image_style', s.value)"
      >
        <span class="text-xs font-medium">{{ s.label }}</span>
        <span class="text-[10px] opacity-70">{{ s.desc }}</span>
      </button>
    </div>
  </template>
</template>
