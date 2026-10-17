<script setup lang="ts">
import { computed } from 'vue'
import { sectionEntries } from '@/utils/page-sections'
import type { PageSection } from '@/api/page-editor'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
const props = defineProps<{ sections: PageSection[]; selectedId: string; settingsLabel?: string }>()
const emit = defineEmits<{ select: [id: string] }>()
const { t } = usePageEditorI18n()
const entries = computed(() => sectionEntries(props.sections))
</script>
<template>
  <nav class="section-outline" :aria-label="t('sections')">
    <button v-for="({ section, depth }, index) in entries" :style="{ marginLeft: `${depth * 12}px` }" :key="section.id" type="button" :class="{ active: selectedId === section.id }" :aria-pressed="selectedId === section.id" @click="emit('select', section.id)">
      <span v-if="section.type === 'group'" class="i-carbon-stacked-scrolling-1" aria-hidden="true" /><span v-else class="section-index">{{ index + 1 }}</span><span class="section-name">{{ section.name }}</span><small>{{ section.type }}</small>
    </button>
    <button type="button" :class="{ active: selectedId === 'page' }" :aria-pressed="selectedId === 'page'" @click="emit('select', 'page')"><span class="i-carbon-settings" aria-hidden="true" /><span>{{ settingsLabel ?? t('pageSettings') }}</span></button>
  </nav>
</template>
<style scoped>
.section-outline { display: flex; flex-direction: column; gap: 4px; margin: 0 0 18px; }
button { display: flex; align-items: center; gap: 9px; min-height: 36px; text-align: left; padding: 9px 10px; border: 1px solid transparent; border-radius: 5px; background: transparent; color: var(--admin-fg); font: inherit; font-size: 12px; cursor: pointer; }
button:hover { border-color: var(--admin-accent); }.active { background: var(--admin-accent-soft); border-color: var(--admin-accent); }
.section-name { flex: 1; min-width: 0; overflow-wrap: anywhere; }.section-index,small { font-size: 11px; color: var(--admin-muted); }
button:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@container page-editor (max-width:800px) { button { min-height: 44px; }.section-outline { margin: 0; } }
</style>
