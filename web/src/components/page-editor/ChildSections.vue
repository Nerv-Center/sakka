<script setup lang="ts">
import { computed, ref } from 'vue'
import type { PageSection } from '@/api/page-editor'
import type { SectionTypeDef } from '@/api/generated'
import { createPageSection } from '@/utils/page-sections'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import EmptyState from '@/components/ui/EmptyState.vue'

const props = defineProps<{ sections: PageSection[]; types: SectionTypeDef[]; depth: number; sectionCount: number }>()
const emit = defineEmits<{ update: [sections: PageSection[]]; select: [id: string] }>()
const { t } = usePageEditorI18n()
const adding = ref('')
const available = computed(() => props.types.filter(type => props.depth < 1 || !['tabs', 'group'].includes(type.name)))
function add() {
  const type = available.value.find(type => type.name === adding.value)
  if (!type || props.sectionCount >= 64) return
  const child = createPageSection(type)
  emit('update', [...props.sections, child]); emit('select', child.id)
}
function move(index: number, offset: number) {
  const target = index + offset
  if (target < 0 || target >= props.sections.length) return
  const children = [...props.sections]
  children.splice(target, 0, children.splice(index, 1)[0]!)
  emit('update', children)
}
</script>
<template>
  <div class="child-sections">
    <EmptyState v-if="!sections.length" compact>{{ t('noSections') }}</EmptyState>
    <div v-for="(child, index) in sections" :key="child.id" class="child-row">
      <button type="button" class="child-edit" @click="emit('select', child.id)"><span v-if="child.type === 'group'" class="i-carbon-stacked-scrolling-1" aria-hidden="true" /><span class="child-name">{{ child.name }}</span><span class="i-carbon-edit" aria-hidden="true" /></button>
      <button type="button" :disabled="index === 0" :aria-label="`${t('moveUp')}: ${child.name}`" @click="move(index, -1)"><span class="i-carbon-chevron-up" aria-hidden="true" /></button>
      <button type="button" :disabled="index === sections.length - 1" :aria-label="`${t('moveDown')}: ${child.name}`" @click="move(index, 1)"><span class="i-carbon-chevron-down" aria-hidden="true" /></button>
    </div>
    <label class="field"><span>{{ t('addSection') }}</span><select v-model="adding"><option value="">{{ t('chooseSection') }}</option><option v-for="type in available" :key="type.name" :value="type.name">{{ type.label }}</option></select></label>
    <button type="button" :disabled="!adding || sectionCount >= 64" @click="add">{{ t('add') }}</button>
  </div>
</template>
<style scoped>
.child-row { display: flex; gap: 2px; border: 1px solid var(--admin-border); border-radius: 5px; margin: 8px 0; padding: 3px; }
button { display: inline-flex; align-items: center; justify-content: center; gap: 10px; min-width: 36px; min-height: 36px; padding: 6px 9px; border: 1px solid var(--admin-border); border-radius: 4px; background: var(--admin-surface); color: var(--admin-fg); font: inherit; font-size: 12px; cursor: pointer; }
.child-row button { border-color: transparent; }.child-edit { flex: 1; min-width: 0; text-align: left; }.child-name { flex: 1; min-width: 0; overflow-wrap: anywhere; }
button:hover:not(:disabled) { background: var(--admin-bg); }button:disabled { opacity: .45; cursor: default; }
.field { display: flex; flex-direction: column; gap: 6px; margin: 16px 0 8px; font-size: 12px; }
select { width: 100%; min-width: 0; padding: 9px 10px; background: var(--admin-bg); color: var(--admin-fg); border: 1px solid var(--admin-border); border-radius: 5px; font: inherit; font-size: 14px; }
:is(button,select):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@container page-editor (max-width:800px) { button { min-width: 44px; min-height: 44px; }select { font-size: 16px; } }
</style>
