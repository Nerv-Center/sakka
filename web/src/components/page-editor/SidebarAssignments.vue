<script setup lang="ts">
import { computed } from 'vue'
import type { SidebarDraft, SidebarTargetChoice } from '@/api/sidebars'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import EmptyState from '@/components/ui/EmptyState.vue'
const props = defineProps<{ modelValue: SidebarDraft['targets']; choices: SidebarTargetChoice[] }>()
const emit = defineEmits<{ 'update:modelValue': [targets: SidebarDraft['targets']] }>()
const { t } = usePageEditorI18n()
const rows = computed(() => [
  ...props.choices.map(choice => ({ ...choice, available: true })),
  ...props.modelValue.filter(target => !props.choices.some(choice => choice.target.kind === target.kind && choice.target.slug === target.slug))
    .map(target => ({ target, name: target.slug, theme: '', available: false })),
])
function selected(choice: SidebarTargetChoice) { return props.modelValue.some(target => target.kind === choice.target.kind && target.slug === choice.target.slug) }
function toggle(choice: SidebarTargetChoice) {
  emit('update:modelValue', selected(choice) ? props.modelValue.filter(target => target.kind !== choice.target.kind || target.slug !== choice.target.slug) : [...props.modelValue, choice.target])
}
</script>
<template>
  <fieldset class="assignments"><legend>{{ t('usedOn') }}</legend>
    <EmptyState v-if="!rows.length" compact>{{ t('noSidebarTargets') }}</EmptyState>
    <label v-for="choice in rows" :key="`${choice.target.kind}:${choice.target.slug}`">
      <input type="checkbox" :checked="selected(choice)" :disabled="!selected(choice) && modelValue.length >= 64" @change="toggle(choice)">
      <span>{{ choice.name }}<small>{{ choice.available ? choice.target.kind === 'space' ? t('space') : t('page') : t('targetUnavailable') }}</small></span>
    </label>
  </fieldset>
</template>
<style scoped>
.assignments { border: 0; border-top: 1px solid var(--admin-border); margin: 16px 0; padding: 12px 0; min-width: 0; }
legend { font-size: 13px; font-weight: 600; padding: 0 8px 0 0; }
label { display: flex; align-items: center; gap: 10px; min-height: 44px; font-size: 13px; cursor: pointer; }
input { width: 16px; height: 16px; flex-shrink: 0; accent-color: var(--admin-accent); }
span { min-width: 0; overflow-wrap: anywhere; }small { display: block; color: var(--admin-muted); font-size: 11px; margin-top: 3px; }p { color: var(--admin-muted); font-size: 12px; }
input:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 3px; }
</style>
