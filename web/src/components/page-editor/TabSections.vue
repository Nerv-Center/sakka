<script setup lang="ts">
import type { PageSection } from '@/api/page-editor'
import type { SectionTypeDef } from '@/api/generated'
import ChildSections from './ChildSections.vue'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
type Tab = Extract<PageSection, { type: 'tabs' }>['tabs'][number]
const props = defineProps<{ tabs: Tab[]; types: SectionTypeDef[]; depth: number; sectionCount: number }>()
const emit = defineEmits<{ update: [tabs: Tab[]]; select: [id: string] }>()
const { t } = usePageEditorI18n()
function addTab() { emit('update', [...props.tabs, { id: `tab-${crypto.randomUUID()}`, label: t('newTab'), sections: [] }]) }
function move(index: number, offset: number) {
  const tabs = [...props.tabs]; tabs.splice(index + offset, 0, tabs.splice(index, 1)[0]!); emit('update', tabs)
}
</script>
<template>
  <div v-for="(tab, index) in tabs" :key="tab.id" class="tab-item">
    <div class="row-actions"><strong>{{ tab.label }}</strong>
      <button type="button" :disabled="index === 0" :aria-label="t('moveUp')" @click="move(index, -1)"><span class="i-carbon-chevron-up" aria-hidden="true" /></button>
      <button type="button" :disabled="index === tabs.length - 1" :aria-label="t('moveDown')" @click="move(index, 1)"><span class="i-carbon-chevron-down" aria-hidden="true" /></button>
      <button type="button" :aria-label="t('remove')" @click="emit('update', tabs.filter((_, i) => i !== index))"><span class="i-carbon-trash-can" aria-hidden="true" /></button>
    </div>
    <label class="field"><span>{{ t('label') }}</span><input :value="tab.label" @input="emit('update', tabs.map((tab, i) => i === index ? { ...tab, label: ($event.target as HTMLInputElement).value } : tab))"></label>
    <ChildSections :sections="tab.sections" :types="types" :depth="depth" :section-count="sectionCount" @update="emit('update', tabs.map((tab, i) => i === index ? { ...tab, sections: $event } : tab))" @select="emit('select', $event)" />
  </div>
  <button type="button" :disabled="tabs.length >= 16" @click="addTab">{{ t('addTab') }}</button>
</template>
<style scoped>
.tab-item { border: 1px solid var(--admin-border); border-radius: 6px; padding: 12px; margin-bottom: 12px; }
.field { display: flex; flex-direction: column; gap: 6px; margin: 12px 0; font-size: 12px; }
.field input, .field select { min-width: 0; padding: 8px; border: 1px solid var(--admin-border); border-radius: 5px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; font-size: 14px; }
.row-actions { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; }.row-actions strong { flex: 1; font-size: 12px; overflow-wrap: anywhere; }
button { display: inline-flex; align-items: center; justify-content: center; min-width: 36px; min-height: 36px; padding: 6px 9px; border: 1px solid var(--admin-border); border-radius: 5px; background: var(--admin-surface); color: var(--admin-fg); cursor: pointer; }
.child { display: flex; justify-content: space-between; gap: 10px; width: 100%; margin-top: 6px; }
button:disabled { opacity: .45; cursor: default; }:is(button,input,select):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@container page-editor (max-width:800px) { button { min-width: 44px; min-height: 44px; } .field input, .field select { font-size: 16px; } }
</style>
