<script setup lang="ts">
import type { NavigationDraft, LinkDestination } from '@/api/generated'
import DestinationField from './DestinationField.vue'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'

type Item = NavigationDraft['menus'][string][number]
const props = defineProps<{ item: Item; space: string }>()
const emit = defineEmits<{ update: [value: Item]; remove: []; back: [] }>()
const { t } = usePageEditorI18n()
function update(value: Partial<Item>) { emit('update', { ...props.item, ...value }) }
function destination(value: LinkDestination | null) { if (value) update({ target: value.target, section_id: value.section_id ?? null }) }
</script>

<template>
  <section class="link-editor" :aria-label="t('editLink')">
    <div class="editor-heading"><button type="button" class="btn-secondary mobile-back" @click="emit('back')"><span class="i-carbon-arrow-left" aria-hidden="true" />{{ t('links') }}</button><h2>{{ t('editLink') }}</h2><button type="button" class="icon-btn" :aria-label="t('removeLink')" @click="emit('remove')"><span class="i-carbon-trash-can" aria-hidden="true" /></button></div>
    <label class="field"><span>{{ t('label') }}</span><input :value="item.label" class="input-base" maxlength="256" @input="update({ label: ($event.target as HTMLInputElement).value })"></label>
    <DestinationField :space="space" :model-value="{ target: item.target, section_id: item.section_id ?? undefined }" @update:model-value="destination" />
    <label class="check"><input type="checkbox" :checked="item.new_tab" @change="update({ new_tab: ($event.target as HTMLInputElement).checked })">{{ t('openNewTab') }}</label>
    <details class="icon-details"><summary>{{ t('icon') }}</summary><label class="field"><span>{{ t('icon') }}</span><select :value="item.icon ?? ''" class="input-base" @change="update({ icon: ($event.target as HTMLSelectElement).value || null })"><option value="">{{ t('themeDefault') }}</option><option value="document">{{ t('page') }}</option><option value="home">{{ t('portal') }}</option><option value="launch">{{ t('externalLink') }}</option><option v-if="item.icon && !['document','home','launch'].includes(item.icon)" :value="item.icon">{{ item.icon }}</option></select></label></details>
  </section>
</template>

<style scoped>
.link-editor { border: 1px solid var(--admin-border); border-radius: 6px; background: var(--admin-surface); padding: 20px; min-width: 0; }.editor-heading { display: flex; align-items: center; gap: 12px; margin-bottom: 20px; }.editor-heading h2 { margin: 0; font-size: 15px; flex: 1; }.field { display: flex; flex-direction: column; gap: 8px; margin-bottom: 20px; font-size: 12px; }.check { display: flex; align-items: center; gap: 8px; font-size: 13px; }.check input { width: 16px; height: 16px; }.icon-details { margin-top: 24px; border-top: 1px solid var(--admin-border); padding-top: 14px; font-size: 13px; }.icon-details summary { cursor: pointer; margin-bottom: 14px; }.mobile-back { display: none; }
@container navigation-editor (max-width:700px) { .mobile-back { display: inline-flex; }.link-editor { padding: 16px; }.editor-heading :is(button,a),.field :is(input,select) { min-height: 44px; }.field :is(input,select) { font-size: 16px; } }
:is(button,input,select,summary):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
</style>
