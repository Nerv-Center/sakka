<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { onBeforeRouteLeave, onBeforeRouteUpdate } from 'vue-router'
import { getPageEditor, getPageEditorCatalog, savePageDraft, publishPageDraft, previewPageDraft } from '@/api/page-editor'
import type { PageEditorCatalog } from '@/api/page-editor'
import { getSettings, listAllPosts, listSpaces } from '@/api/client'
import type { PostEntry, SpaceInfo } from '@/api/types'
import { usePageEditor } from '@/composables/usePageEditor'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import { toErrorMessage } from '@/utils/error'
import BaseModal from '@/components/ui/BaseModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import PageAdvanced from './PageAdvanced.vue'
import SectionFields from './SectionFields.vue'
import SectionOutline from './SectionOutline.vue'

const props = defineProps<{ slug: string }>()
const { t } = usePageEditorI18n()
const editor = usePageEditor(props.slug, { get: getPageEditor, save: savePageDraft, publish: publishPageDraft, preview: previewPageDraft })
const { draft, selectedId, selected, loading, busy, dirty, error, previewError, previewUrl, previewLoading, testingScripts, removed, publishedRevision } = editor
const catalog = ref<PageEditorCatalog | null>(null)
const posts = ref<PostEntry[]>([])
const spaces = ref<SpaceInfo[]>([])
const defaultTheme = ref('vanilla-base')
const postsError = ref('')
const catalogError = ref('')
const advanced = ref(false)
const addModal = ref(false)
const directoryOpen = ref(false)
const pane = ref<'controls' | 'preview'>('controls')
const viewport = ref<'desktop' | 'mobile'>('desktop')
const frame = ref<HTMLIFrameElement | null>(null)
const inspector = ref<HTMLElement | null>(null)
const previewReady = ref(false)
let timer: ReturnType<typeof setTimeout> | undefined
const theme = computed(() => draft.value?.document.theme ?? spaces.value.find(space => space.slug === draft.value?.document.space)?.theme ?? defaultTheme.value)
const definition = computed(() => catalog.value?.types.find(type => type.name === selected.value?.type))
const selectedIndex = computed(() => draft.value?.document.sections.findIndex(section => section.id === selectedId.value) ?? -1)
const status = computed(() => dirty.value ? t('unsaved') : publishedRevision.value === null ? t('unpublished') : publishedRevision.value === editor.revision.value ? t('published') : t('saved'))
function updateTarget(values: Record<string, unknown>) {
  if (!draft.value) return
  if (selected.value) editor.updateSection(selected.value.id, values)
  else Object.assign(draft.value.document, values)
}
async function loadCatalog() {
  catalogError.value = ''
  try {
    const [options, allSpaces, settings] = await Promise.all([getPageEditorCatalog(), listSpaces(), getSettings()])
    catalog.value = options; spaces.value = allSpaces; defaultTheme.value = settings.config.default_theme ?? 'vanilla-base'
  }
  catch (e) { catalogError.value = toErrorMessage(e, t('catalogFailed')) }
}
function requestPreview(scripts = false) {
  clearTimeout(timer)
  previewReady.value = false
  if (scripts) pane.value = 'preview'
  return editor.refreshPreview(scripts)
}
function select(id: string) { editor.select(id); frame.value?.contentWindow?.postMessage({ type: 'sakka:select-section', id }, '*') }
function onPreviewMessage(event: MessageEvent) {
  if (event.source !== frame.value?.contentWindow || !event.data || event.data.type !== 'sakka:page-section' || typeof event.data.id !== 'string') return
  if (!draft.value?.document.sections.some(section => section.id === event.data.id)) return
  select(event.data.id); advanced.value = false; pane.value = 'controls'
}
function onFrameLoad() { previewReady.value = true; frame.value?.contentWindow?.postMessage({ type: 'sakka:select-section', id: selectedId.value }, '*') }
watch(draft, () => { clearTimeout(timer); timer = setTimeout(() => { void requestPreview() }, 450) }, { deep: true })
watch(previewUrl, () => { previewReady.value = false })
watch(advanced, () => { if (inspector.value) inspector.value.scrollTop = 0 }, { flush: 'post' })
function canLeave() {
  if (!dirty.value && !busy.value) return true
  error.value = busy.value ? t('waitForSave') : t('saveBeforeLeaving')
  return false
}
function beforeUnload(event: BeforeUnloadEvent) {
  if (dirty.value || busy.value) { event.preventDefault(); event.returnValue = '' }
}
onBeforeRouteLeave(canLeave)
onBeforeRouteUpdate(canLeave)
onMounted(async () => {
  window.addEventListener('beforeunload', beforeUnload)
  window.addEventListener('message', onPreviewMessage)
  await Promise.all([editor.load(), loadCatalog(), listAllPosts().then(result => { posts.value = result.filter(p => !p.draft && p.visibility === 'public') }).catch(e => { postsError.value = toErrorMessage(e, 'Failed to load posts') })])
})
onUnmounted(() => { clearTimeout(timer); editor.dispose(); window.removeEventListener('message', onPreviewMessage); window.removeEventListener('beforeunload', beforeUnload) })
</script>

<template>
  <div class="section-editor" :data-pane="pane">
    <header class="page-head">
      <div class="heading"><router-link to="/pages" class="back" :aria-label="t('back')"><span class="i-carbon-arrow-left" aria-hidden="true" /></router-link>
        <div><h1>{{ draft?.title || t('loading') }}</h1><p>/{{ slug }}</p></div></div>
      <div class="actions"><span role="status" class="status">{{ status }}</span>
        <button type="button" :disabled="!draft || !!busy" data-testid="save-draft" @click="editor.saveDraft()">{{ busy === 'save' ? t('saving') : t('saveDraft') }}</button>
        <button type="button" class="primary" :disabled="!draft || !!busy" data-testid="publish-page" @click="editor.publish()">{{ busy === 'publish' ? t('publishing') : t('publish') }}</button></div>
    </header>
    <div v-if="error" class="error-row"><ErrorBanner :message="error" @dismiss="error = ''" /><button v-if="!draft" type="button" @click="editor.load()">{{ t('retry') }}</button></div>
    <div v-if="catalogError" class="error-row"><ErrorBanner :message="catalogError" @dismiss="catalogError = ''" /><button type="button" @click="loadCatalog">{{ t('retry') }}</button></div>
    <div v-if="postsError" class="error-row"><ErrorBanner :message="postsError" @dismiss="postsError = ''" /></div>
    <div v-if="removed" class="undo-row" role="status"><span>{{ t('removed') }}: {{ removed.section.name }}</span><button type="button" @click="editor.undoRemove()">{{ t('undo') }}</button></div>
    <div class="pane-tabs" role="group" :aria-label="t('preview')">
      <button type="button" :aria-pressed="pane === 'controls'" :class="{ active: pane === 'controls' }" @click="pane = 'controls'">{{ t('controls') }}</button>
      <button type="button" :aria-pressed="pane === 'preview'" :class="{ active: pane === 'preview' }" @click="pane = 'preview'">{{ t('preview') }}</button>
    </div>
    <div v-if="loading" class="loading"><LoadingPlaceholder :text="t('loading')" /></div>
    <div v-else-if="draft" class="workspace">
      <aside ref="inspector" class="inspector" :aria-label="t('controls')">
        <PageAdvanced v-if="advanced && catalog" :document="draft.document" :title="draft.title" :selected-id="selectedId" :catalog="catalog" :theme="theme"
          @select="select" @update="updateTarget" @back="advanced = false" @preview="requestPreview" />
        <template v-else>
          <div class="inspector-head"><h2>{{ t('sections') }}</h2><button type="button" :disabled="!catalog || draft.document.sections.length >= 64" @click="addModal = true"><span class="i-carbon-add" aria-hidden="true" />{{ t('add') }}</button></div>
          <SectionOutline class="desktop-outline" :sections="draft.document.sections" :selected-id="selectedId" @select="select" />
          <details class="section-directory" :open="directoryOpen" @toggle="directoryOpen = ($event.target as HTMLDetailsElement).open">
            <summary>{{ selected?.name ?? t('pageSettings') }}</summary>
            <SectionOutline :sections="draft.document.sections" :selected-id="selectedId" @select="select($event); directoryOpen = false" />
          </details>
          <div v-if="selected" class="section-settings">
            <div class="settings-title"><h2>{{ selected.name }}</h2><div class="reorder">
              <button type="button" :aria-label="t('moveUp')" :title="t('moveUp')" :disabled="selectedIndex <= 0" @click="editor.move(-1)"><span class="i-carbon-chevron-up" aria-hidden="true" /></button>
              <button type="button" :aria-label="t('moveDown')" :title="t('moveDown')" :disabled="selectedIndex >= draft.document.sections.length - 1" @click="editor.move(1)"><span class="i-carbon-chevron-down" aria-hidden="true" /></button>
            </div></div>
            <label class="field"><span>{{ t('name') }}</span><input :value="selected.name" @input="editor.updateSection(selected.id, { name: ($event.target as HTMLInputElement).value })"></label>
            <SectionFields :key="selected.id" :section="selected" :definition="definition" :theme="theme" :posts="posts" :spaces="spaces" @update="editor.updateSection(selected.id, $event)" />
            <button type="button" class="advanced-entry" :disabled="!catalog" @click="advanced = true">{{ t('advanced') }}<span class="i-carbon-chevron-right" aria-hidden="true" /></button>
            <div class="section-actions"><button type="button" :disabled="draft.document.sections.length >= 64" @click="editor.duplicate()"><span class="i-carbon-copy" aria-hidden="true" />{{ t('duplicate') }}</button>
              <button type="button" class="danger" @click="editor.remove()"><span class="i-carbon-trash-can" aria-hidden="true" />{{ t('remove') }}</button></div>
          </div>
          <div v-else class="section-settings">
            <div v-if="!draft.document.sections.length" class="empty"><h2>{{ t('start') }}</h2><p>{{ t('empty') }}</p><button type="button" :disabled="!catalog" @click="addModal = true">{{ t('add') }}</button></div>
            <h2>{{ t('pageSettings') }}</h2>
            <label class="field"><span>{{ t('title') }}</span><input v-model="draft.title"></label>
            <label class="field"><span>{{ t('url') }}</span><input :value="`/${slug}`" readonly></label>
            <label class="field"><span>{{ t('space') }}</span><select v-model="draft.document.space"><option :value="null">{{ t('site') }}</option><option v-for="space in catalog?.spaces ?? []" :key="space.slug" :value="space.slug">{{ space.name }}</option></select></label>
            <label class="field"><span>{{ t('theme') }}</span><select v-model="draft.document.theme"><option :value="null">{{ t('inheritTheme') }} ({{ theme }})</option><option v-for="entry in catalog?.themes ?? []" :key="entry.slug" :value="entry.slug">{{ entry.name }}</option></select></label>
            <label class="check"><input v-model="draft.in_nav" type="checkbox">{{ t('inNav') }}</label>
            <label v-if="draft.in_nav" class="field"><span>{{ t('navOrder') }}</span><input v-model.number="draft.nav_order" type="number" min="0"></label>
            <button type="button" class="advanced-entry" :disabled="!catalog" @click="advanced = true">{{ t('advanced') }}<span class="i-carbon-chevron-right" aria-hidden="true" /></button>
          </div>
        </template>
      </aside>
      <section class="preview-pane" :aria-label="t('visitorPreview')">
        <div class="preview-bar"><span>{{ t('visitorPreview') }}</span><div class="actions"><div role="group" :aria-label="t('preview')">
          <button type="button" :aria-pressed="viewport === 'desktop'" :class="{ active: viewport === 'desktop' }" @click="viewport = 'desktop'">{{ t('desktop') }}</button>
          <button type="button" :aria-pressed="viewport === 'mobile'" :class="{ active: viewport === 'mobile' }" @click="viewport = 'mobile'">{{ t('mobile') }}</button></div>
          <button type="button" :aria-label="t('refresh')" :title="t('refresh')" @click="requestPreview()"><span class="i-carbon-renew" aria-hidden="true" /></button></div></div>
        <div v-if="testingScripts" class="testing-row" role="status"><span>{{ t('testing') }}</span><button type="button" @click="requestPreview()">{{ t('stopTesting') }}</button></div>
        <div v-if="previewError" class="error-row"><ErrorBanner :message="previewError" @dismiss="previewError = ''" /><button type="button" @click="requestPreview()">{{ t('retry') }}</button></div>
        <div class="preview-scroll" :class="{ compact: viewport === 'mobile' }" :aria-busy="previewLoading">
          <div v-if="previewLoading || (previewUrl && !previewReady)" class="preview-loading" role="status">{{ t('previewLoading') }}</div>
          <iframe v-if="previewUrl" ref="frame" :key="`${previewUrl}-${testingScripts}`" :src="previewUrl" sandbox="allow-scripts" :title="t('visitorPreview')" referrerpolicy="no-referrer" @load="onFrameLoad" />
          <div v-else-if="!previewLoading && !previewError" class="empty"><p>{{ t('previewEmpty') }}</p><button type="button" @click="requestPreview()">{{ t('retry') }}</button></div>
        </div>
      </section>
    </div>
    <BaseModal v-if="addModal && catalog" :title="t('add')" width="520px" @close="addModal = false">
      <div class="type-picker"><button v-for="type in catalog.types" :key="type.name" type="button" @click="editor.add(type); addModal = false">{{ type.label }}</button></div>
    </BaseModal>
  </div>
</template>

<style scoped>
.section-editor { container: page-editor / inline-size; height: 100%; display: flex; flex-direction: column; min-height: 0; color: var(--admin-fg); background: var(--admin-bg); }
.page-head { background: var(--admin-surface); border-bottom: 1px solid var(--admin-border); display: flex; align-items: center; justify-content: space-between; padding: 16px 22px; gap: 14px; flex-wrap: wrap; }
.heading { display: flex; gap: 12px; align-items: center; min-width: 0; }.heading > div { min-width: 0; }h1 { margin: 0; font-size: 22px; line-height: 1.25; overflow-wrap: anywhere; } .heading p { font-size: 12px; color: var(--admin-muted); margin: 5px 0 0; overflow-wrap: anywhere; }.back { display: grid; place-items: center; color: var(--admin-muted); width: 36px; height: 36px; flex-shrink: 0; }
button { display: inline-flex; align-items: center; justify-content: center; gap: 6px; min-height: 36px; border: 1px solid var(--admin-border); background: var(--admin-surface); color: var(--admin-fg); border-radius: 5px; padding: 8px 10px; font: inherit; font-size: 12px; cursor: pointer; }button:disabled { opacity: .45; cursor: default; }button:hover:not(:disabled) { border-color: var(--admin-accent); }.primary { background: var(--admin-accent); color: var(--admin-accent-fg, #fff); border-color: var(--admin-accent); }.active { background: var(--admin-accent-soft); border-color: var(--admin-accent); }.actions { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }.status { font-size: 12px; color: var(--admin-muted); }
.workspace { flex: 1; display: grid; grid-template-columns: 312px minmax(0, 1fr); min-height: 0; }.inspector { padding: 16px; background: var(--admin-surface); border-right: 1px solid var(--admin-border); overflow-y: auto; min-width: 0; }.inspector-head, .settings-title { display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 12px; }h2 { font-size: 14px; margin: 0; }
.section-settings { border-top: 1px solid var(--admin-border); padding-top: 16px; }.reorder { display: flex; gap: 2px; }.reorder button { padding: 6px; min-width: 32px; border: 0; }.field { display: flex; flex-direction: column; gap: 6px; margin: 15px 0; font-size: 12px; }.field input,.field select { width: 100%; min-width: 0; border: 1px solid var(--admin-border); border-radius: 5px; padding: 9px 10px; color: var(--admin-fg); background: var(--admin-bg); font: inherit; font-size: 14px; }.check { display: flex; align-items: center; gap: 8px; font-size: 12px; margin: 15px 0; }.check input { width: 16px; height: 16px; }.advanced-entry { width: 100%; justify-content: space-between; border-width: 1px 0; border-radius: 0; margin: 14px 0; padding: 12px 0; }.section-actions { display: flex; gap: 8px; }.danger { color: var(--admin-danger, #b91c1c); }
.preview-pane { min-width: 0; display: flex; flex-direction: column; }.preview-bar { display: flex; align-items: center; justify-content: space-between; padding: 9px 14px; gap: 8px; background: var(--admin-surface); border-bottom: 1px solid var(--admin-border); font-size: 12px; }.preview-bar [role=group] { display: flex; gap: 4px; }.preview-scroll { position: relative; padding: 18px; overflow: auto; flex: 1; min-height: 0; }iframe { width: 100%; height: 100%; min-height: 0; display: block; margin: 0 auto; border: 1px solid var(--admin-border); background: var(--admin-surface); }.compact iframe { width: 390px; max-width: 100%; }.preview-loading { padding: 16px; color: var(--admin-muted); }.empty { display: flex; flex-direction: column; align-items: center; text-align: center; gap: 12px; padding: 30px 10px; color: var(--admin-muted); }.empty p { margin: 0; }.empty h2 { color: var(--admin-fg); }
.pane-tabs { display: none; }.error-row,.undo-row,.testing-row { display: flex; align-items: center; gap: 12px; padding: 10px 16px; background: var(--admin-surface); border-bottom: 1px solid var(--admin-border); font-size: 12px; }.error-row > :first-child { flex: 1; }.undo-row span,.testing-row span { flex: 1; }.loading { padding: 30px; }.type-picker { display: grid; grid-template-columns: repeat(2,minmax(0,1fr)); gap: 12px; padding: 20px; }.type-picker button { padding: 20px 10px; font-size: 14px; }
.section-directory { display: none; border: 1px solid var(--admin-border); border-radius: 5px; margin-bottom: 16px; }.section-directory summary { padding: 12px; cursor: pointer; font-size: 13px; }.section-directory :deep(nav) { padding: 6px; }
:is(button,a,input,select,summary):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@container page-editor (max-width:800px) { .desktop-outline { display: none; }.section-directory { display: block; } }
@container page-editor (max-width:800px) { .workspace { display: flex; flex-direction: column; overflow: hidden; }.inspector { flex: 1; border-right: 0; }.preview-pane { flex: 1; min-height: 0; }.pane-tabs { display: flex; gap: 8px; padding: 8px 12px; border-bottom: 1px solid var(--admin-border); background: var(--admin-surface); }.pane-tabs button { flex: 1; }[data-pane=controls] .preview-pane { display: none; }[data-pane=preview] .inspector { display: none; }button,.back { min-height: 44px; }.reorder button { min-width: 44px; }.field input,.field select { font-size: 16px; }.page-head { padding: 12px 14px; }.page-head > .actions { width: 100%; justify-content: flex-end; }.preview-scroll { padding: 8px; }.status { margin-right: auto; } }
</style>
