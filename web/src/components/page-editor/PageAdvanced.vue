<script setup lang="ts">
import { sectionEntries } from '@/utils/page-sections'
import { computed, ref } from 'vue'
import type { PageDocument, PageEditorCatalog, PageSection } from '@/api/page-editor'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import BaseModal from '@/components/ui/BaseModal.vue'

const props = defineProps<{ document: PageDocument; title: string; selectedId: string; catalog: PageEditorCatalog; theme: string; sidebar?: boolean; rootLabel?: string }>()
const emit = defineEmits<{ select: [id: string]; update: [values: Record<string, unknown>]; back: []; preview: [scripts: boolean] }>()
const { t } = usePageEditorI18n()
const tab = ref<'css' | 'js'>('css')
const viewingCode = ref(false)
const target = computed(() => sectionEntries(props.document.sections).find(e => e.section.id === props.selectedId)?.section ?? props.document)
const isPage = computed(() => target.value === props.document)
const snippets = computed(() => props.catalog.snippets.filter(s => s.type === 'js' && s.placement === 'pages'))
const selectedSnippet = computed(() => props.catalog.snippets.find(s => s.id === target.value.script))
const snippetProblem = computed(() => {
  if (!target.value.script) return ''
  if (!selectedSnippet.value || selectedSnippet.value.type !== 'js') return t('missingScript')
  if (selectedSnippet.value.placement !== 'pages') return t('siteScript')
  if (!selectedSnippet.value.enabled) return t('disabledScript')
  return ''
})
const targetName = computed(() => isPage.value ? props.title : (target.value as PageSection).name)
</script>

<template>
  <div class="advanced-panel">
    <button type="button" class="quiet back" @click="emit('back')"><span class="i-carbon-arrow-left" aria-hidden="true" />{{ t('backControls') }}</button>
    <h2>{{ t('advanced') }}</h2>
    <label class="field"><span>{{ tab === 'css' ? t('scope') : t('attachedTo') }}</span>
      <select :value="selectedId" @change="emit('select', ($event.target as HTMLSelectElement).value)">
        <option value="page">{{ rootLabel ?? t(sidebar ? 'sidebarSettings' : 'pageSettings') }}: {{ title }}</option>
        <option v-for="({ section }, index) in sectionEntries(document.sections)" :key="section.id" :value="section.id">{{ index + 1 }}. {{ section.name }}</option>
      </select>
    </label>
    <dl class="base-values"><dt>{{ t('theme') }}</dt><dd>{{ theme }}<template v-if="!sidebar"> ({{ rootLabel ? t('fromSpace') : isPage ? document.theme ? t('pageTheme') : document.space ? t('fromSpace') : t('fromSite') : t('fromPage') }})</template></dd>
      <template v-if="!isPage"><dt>{{ t(rootLabel ? 'css' : sidebar ? 'sidebarCss' : 'pageCss') }}</dt><dd>{{ document.css_enabled && document.css ? t('enabled') : t('none') }}</dd></template>
      <template v-else><dt>{{ t('siteSnippets') }}</dt><dd>{{ catalog.snippets.filter(s => s.enabled && s.placement === 'site').map(s => s.name).join(', ') || t('none') }}</dd></template>
    </dl>
    <div class="tabs" role="group" :aria-label="t('advanced')">
      <button type="button" :class="{ selected: tab === 'css' }" :aria-pressed="tab === 'css'" @click="tab = 'css'">{{ t('css') }}</button>
      <button type="button" :class="{ selected: tab === 'js' }" :aria-pressed="tab === 'js'" @click="tab = 'js'">{{ t('js') }}</button>
    </div>
    <template v-if="tab === 'css'">
      <label class="check"><input type="checkbox" :checked="target.css_enabled" @change="emit('update', { css_enabled: ($event.target as HTMLInputElement).checked })">{{ t('enableCss') }}</label>
      <label class="field"><span>{{ isPage ? t(rootLabel ? 'css' : sidebar ? 'sidebarCss' : 'pageCss') : t('sectionCss') }}</span>
        <textarea :value="target.css" :placeholder="t('cssPlaceholder')" rows="10" spellcheck="false" autocapitalize="off"
          @input="emit('update', { css: ($event.target as HTMLTextAreaElement).value })" />
      </label>
      <p class="message">{{ !target.css ? t('noCss') : target.css_enabled ? t('enabled') : t('disabled') }}</p>
      <div class="actions"><button type="button" class="primary" @click="emit('preview', false)">{{ t('applyPreview') }}</button>
        <button v-if="!target.css" type="button" @click="emit('update', { css: '& {\n  border-radius: 12px;\n}' })">{{ t('insertExample') }}</button>
        <button v-else type="button" @click="emit('update', { css: '' })">{{ t('removeCss') }}</button></div>
    </template>
    <template v-else>
      <template v-if="!catalog.allow_custom_js"><h3>{{ t('jsDisabled') }}</h3><p class="message">{{ t('adminPermission') }}</p>
        <template v-if="target.script"><p class="message">{{ selectedSnippet?.name ?? target.script }}</p><p v-if="snippetProblem" class="problem" role="alert">{{ snippetProblem }}</p><button type="button" @click="emit('update', { script: null })">{{ t('remove') }}</button></template>
      </template>
      <template v-else-if="!snippets.length && !target.script"><h3>{{ t('noScripts') }}</h3><p class="message">{{ t('addScript') }}</p></template>
      <template v-else>
        <label class="field"><span>{{ t('snippet') }}</span>
          <select :value="target.script ?? ''" @change="emit('update', { script: ($event.target as HTMLSelectElement).value || null })">
            <option value="">{{ t('none') }}</option>
            <option v-if="target.script && !snippets.some(s => s.id === target.script)" :value="target.script">{{ selectedSnippet?.name ?? target.script }}</option>
            <option v-for="snippet in snippets" :key="snippet.id" :value="snippet.id">{{ snippet.name }}</option>
          </select>
        </label>
        <p v-if="snippetProblem" class="problem" role="alert">{{ snippetProblem }}</p>
        <template v-if="target.script">
          <label class="check"><input type="checkbox" :checked="target.script_enabled" @change="emit('update', { script_enabled: ($event.target as HTMLInputElement).checked })">{{ t('enableScript') }}</label>
          <p class="message">{{ t('trusted') }}</p>
          <div class="actions"><button type="button" :disabled="!selectedSnippet" @click="viewingCode = true">{{ t('viewCode') }}</button>
            <button type="button" class="primary" :disabled="!!snippetProblem || !target.script_enabled" @click="emit('preview', true)">{{ t('testInteraction') }}</button></div>
          <details><summary>{{ t('details') }}</summary><dl class="base-values"><dt>{{ t('target') }}</dt><dd>{{ targetName }}</dd><dt>{{ t('load') }}</dt><dd>{{ t(sidebar ? 'assignedPages' : 'pageOnly') }}</dd></dl><p class="message">{{ t('trustedScope') }}</p></details>
        </template>
        <p v-else class="message">{{ t('noAttached') }}</p>
      </template>
      <div class="source"><span>{{ t('sourceSnippets') }}</span><router-link to="/snippets">{{ t('viewSnippets') }}</router-link></div>
    </template>
    <BaseModal v-if="viewingCode && selectedSnippet" :title="selectedSnippet.name" width="640px" @close="viewingCode = false"><pre class="snippet-code">{{ selectedSnippet.code }}</pre></BaseModal>
  </div>
</template>

<style scoped>
h2 { font-size: 20px; margin: 14px 0 20px; } h3 { font-size: 14px; margin: 15px 0 8px; }
button, .source a { border: 1px solid var(--admin-border); border-radius: 5px; color: var(--admin-fg); background: var(--admin-surface); padding: 8px 10px; font: inherit; font-size: 12px; min-height: 36px; cursor: pointer; }
button:disabled { opacity: .5; cursor: default; } .primary { background: var(--admin-accent); color: var(--admin-accent-fg, #fff); border-color: var(--admin-accent); }
.quiet { background: transparent; border-color: transparent; padding-left: 0; } .back { display: flex; align-items: center; gap: 7px; }
.field { display: flex; flex-direction: column; gap: 6px; font-size: 12px; margin-bottom: 15px; }
select, textarea { width: 100%; min-width: 0; border: 1px solid var(--admin-border); border-radius: 5px; padding: 9px 10px; background: var(--admin-bg); color: var(--admin-fg); font: inherit; font-size: 14px; }
textarea { font-family: monospace; resize: vertical; }
.base-values { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 5px 14px; font-size: 12px; margin: 16px 0; }.base-values dt { color: var(--admin-muted); }.base-values dd { margin: 0; overflow-wrap: anywhere; }
.tabs { display: flex; gap: 6px; margin: 18px 0; }.tabs button { flex: 1; }.selected { background: var(--admin-accent-soft); border-color: var(--admin-accent); color: var(--admin-accent-text); }
.check { display: flex; align-items: center; gap: 8px; font-size: 12px; margin-bottom: 15px; }.check input { width: 16px; height: 16px; }
.message { font-size: 12px; color: var(--admin-muted); line-height: 1.5; margin: 12px 0; }.problem { font-size: 12px; color: var(--admin-danger, #b91c1c); }.actions { display: flex; gap: 8px; flex-wrap: wrap; margin: 14px 0; }
.source { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; border-top: 1px solid var(--admin-border); padding-top: 14px; font-size: 12px; color: var(--admin-muted); margin-top: 18px; }
details { border-top: 1px solid var(--admin-border); margin-top: 18px; padding-top: 14px; font-size: 12px; } summary { cursor: pointer; }.snippet-code { margin: 0; padding: 20px; white-space: pre-wrap; overflow-wrap: anywhere; font-size: 13px; }
:is(button,a,input,select,textarea,summary):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@container page-editor (max-width:800px) { button,.source a { min-height: 44px; } select,textarea { font-size: 16px; }.check { min-height: 44px; } }
</style>
