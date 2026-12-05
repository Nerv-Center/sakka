<script setup lang="ts">
import { computed, nextTick, provide, onMounted, onUnmounted, ref, watch } from 'vue'
import { onBeforeRouteLeave, onBeforeRouteUpdate } from 'vue-router'
import type { PageEditorCatalog } from '@/api/page-editor'
import type { SidebarTargetChoice, SidebarPreviewRoute } from '@/api/sidebars'
import type { PostEntry } from '@/api/types'
import type { SectionTypeDef } from '@/api/generated'
import type { EditorAdapter, EditorDraft, EditorSpace } from './editor-adapter'
import { destinationOwner } from '@/components/navigation/destination-context'
import { usePageEditor } from '@/composables/usePageEditor'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import { toErrorMessage } from '@/utils/error'
import BaseModal from '@/components/ui/BaseModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import PageAdvanced from './PageAdvanced.vue'
import SectionFields from './SectionFields.vue'
import SectionOutline from './SectionOutline.vue'
import SidebarAssignments from './SidebarAssignments.vue'
import { documentStatusKey } from './document-status'

const props = defineProps<{ adapter: EditorAdapter; readonly?: boolean }>()
const sidebar = props.adapter.kind === 'sidebar'
const home = props.adapter.kind === 'home'
const portal = props.adapter.kind === 'space' || home
const ownedPage = props.adapter.kind === 'space-page'
const slug = props.adapter.slug
const { t } = usePageEditorI18n()
const targetChoices = ref<SidebarTargetChoice[]>([])
const previewRoute = ref('')
const editor = usePageEditor<EditorDraft>(slug, {
  ...props.adapter.api,
  preview: (slug, draft, scripts) => props.adapter.api.preview(slug, draft, scripts, previewRoutes.value.find(entry => entry.value === previewRoute.value)?.route),
}, { saveBeforePublish: !ownedPage })
const { draft, selectedId, selected, loading, busy, dirty, error, previewError, previewUrl, previewLoading, testingScripts, removed, publishedRevision, publication, publicationUnknown, publicationFailed, publicationAccepted } = editor
const catalog = ref<PageEditorCatalog | null>(null)
const posts = ref<PostEntry[]>([])
const spaces = ref<EditorSpace[]>([])
// The site home belongs to no space.
provide(destinationOwner, computed(() => props.adapter.owner?.slug ?? (home ? undefined : portal ? slug : draft.value?.document.space ?? undefined)))
const sidebarDraft = computed(() => draft.value && 'targets' in draft.value ? draft.value : null)
const settingsLabel = computed(() => t(portal ? 'portalSettings' : sidebar ? 'sidebarSettings' : 'pageSettings'))
const title = computed(() => portal ? t('portal') : draft.value && 'title' in draft.value ? draft.value.title : t('loading'))
const publicUrl = computed(() => editor.publicUrl.value ?? `/${slug}`)
const usedOn = computed(() => sidebarDraft.value?.targets.map(target => targetChoices.value.find(c => c.target.kind === target.kind && c.target.slug === target.slug)?.name ?? target.slug).join(', ') ?? '')
const previewRoutes = computed(() => {
  const entries: { value: string; label: string; route: SidebarPreviewRoute }[] = []
  for (const target of sidebarDraft.value?.targets ?? []) {
    const choice = targetChoices.value.find(c => c.target.kind === target.kind && c.target.slug === target.slug)
    entries.push({ value: `${target.kind}:${target.slug}`, label: choice?.name ?? target.slug, route: { kind: target.kind === 'page' ? 'page' : 'archive', slug: target.slug } })
    if (target.kind === 'space') {
      for (const post of posts.value.filter(p => p.space === target.slug)) {
        const path = `${post.space}/${post.category}/${post.slug}`
        entries.push({ value: `article:${path}`, label: post.title, route: { kind: 'article', path } })
      }
    }
  }
  return entries
})
watch(previewRoutes, entries => { if (!entries.some(e => e.value === previewRoute.value)) previewRoute.value = entries[0]?.value ?? '' })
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
const sectionName = ref<HTMLInputElement | null>(null)
const previewReady = ref(false)
let timer: ReturnType<typeof setTimeout> | undefined
const theme = computed(() => draft.value?.document.theme ?? spaces.value.find(space => space.slug === draft.value?.document.space)?.theme ?? defaultTheme.value)
const definition = computed(() => {
  const type = catalog.value?.types.find(type => type.name === selected.value?.type)
  if (!type) return undefined
  const styles = catalog.value?.styles?.[theme.value]?.[type.name] ?? []
  return { ...type, fields: type.fields.filter(field => (field.name !== 'style' || styles.length > 0) && ((!sidebar && !home) || field.name !== 'pagination'))
    .map(field => field.name === 'style' ? { ...field, options: ['', ...styles] } : field) }
})
const selectedIndex = computed(() => editor.selectedEntry.value?.index ?? -1)
const siblingCount = computed(() => editor.selectedEntry.value?.siblings.length ?? 0)
const status = computed(() => t(documentStatusKey({ publicationUnknown: publicationUnknown.value, publicationAccepted: publicationAccepted.value, publicationFailed: publicationFailed.value, dirty: dirty.value, publishedRevision: publishedRevision.value, revision: editor.revision.value })))
function updateTarget(values: Record<string, unknown>) {
  if (!draft.value) return
  if (selected.value) editor.updateSection(selected.value.id, values)
  else Object.assign(draft.value.document, values)
}
async function loadCatalog() {
  catalogError.value = ''
  try {
    const options = await props.adapter.catalog()
    catalog.value = options.catalog; spaces.value = options.spaces; defaultTheme.value = options.defaultTheme
    posts.value = options.posts; targetChoices.value = options.targets ?? []
    postsError.value = options.postsError ?? ''
  }
  catch (e) { catalogError.value = toErrorMessage(e, t('catalogFailed')) }
}
function requestPreview(scripts = false) {
  if (props.readonly) return
  clearTimeout(timer)
  previewReady.value = false
  if (sidebar && !previewRoute.value) return
  if (scripts) pane.value = 'preview'
  return editor.refreshPreview(scripts)
}
function select(id: string) { editor.select(id); frame.value?.contentWindow?.postMessage({ type: 'sakka:select-section', id }, '*') }
async function addSection(type: SectionTypeDef) {
  const previousId = selectedId.value
  editor.add(type)
  addModal.value = false
  directoryOpen.value = false
  await nextTick()
  if (selectedId.value !== previousId) {
    sectionName.value?.focus({ preventScroll: true })
    sectionName.value?.scrollIntoView({ block: 'nearest' })
  }
}
// The preview reloads at the top on every draft change; it reports its scroll
// position and gets it back on load.
let previewScrollY = 0
function onPreviewMessage(event: MessageEvent) {
  if (event.source !== frame.value?.contentWindow || !event.data) return
  if (event.data.type === 'sakka:preview-scroll') {
    if (typeof event.data.y === 'number' && Number.isFinite(event.data.y)) previewScrollY = event.data.y
    return
  }
  if (event.data.type !== 'sakka:page-section' || typeof event.data.id !== 'string') return
  if (!editor.entries.value.some(entry => entry.section.id === event.data.id)) return
  select(event.data.id); advanced.value = false; pane.value = 'controls'
}
function onFrameLoad() {
  previewReady.value = true
  const preview = frame.value?.contentWindow
  preview?.postMessage({ type: 'sakka:select-section', id: selectedId.value }, '*')
  preview?.postMessage({ type: 'sakka:restore-scroll', y: previewScrollY }, '*')
}
watch(draft, () => { clearTimeout(timer); timer = setTimeout(() => { void requestPreview() }, 450) }, { deep: true })
watch(previewUrl, () => { previewReady.value = false })
// Another page opens at the top.
watch(previewRoute, () => { previewScrollY = 0; void requestPreview() })
watch(advanced, () => { if (inspector.value) inspector.value.scrollTop = 0 }, { flush: 'post' })
function canLeave() {
  if (!dirty.value && (!busy.value || publicationAccepted.value)) return true
  error.value = busy.value ? t('waitForSave') : t('saveBeforeLeaving')
  return false
}
function beforeUnload(event: BeforeUnloadEvent) {
  if (dirty.value || (busy.value && !publicationAccepted.value)) { event.preventDefault(); event.returnValue = '' }
}
onBeforeRouteLeave(canLeave)
onBeforeRouteUpdate(canLeave)
onMounted(async () => {
  window.addEventListener('beforeunload', beforeUnload)
  window.addEventListener('message', onPreviewMessage)
  await Promise.all([editor.load(), loadCatalog()])
})
onUnmounted(() => { clearTimeout(timer); editor.dispose(); window.removeEventListener('message', onPreviewMessage); window.removeEventListener('beforeunload', beforeUnload) })
</script>

<template>
  <div class="section-editor" :data-pane="pane">
    <header class="page-head">
      <div class="heading"><router-link v-if="!portal" :to="adapter.backPath ?? '/pages'" class="back" :aria-label="t('back')"><span class="i-carbon-arrow-left" aria-hidden="true" /></router-link>
        <div><h1>{{ title }}</h1><p v-if="sidebar">{{ t('sharedSidebar') }}</p><p v-else>{{ publicUrl }}</p></div></div>
      <div class="actions"><span role="status" class="status">{{ status }}</span>
        <button type="button" :disabled="readonly || !draft || !!busy" data-testid="save-draft" @click="editor.saveDraft()">{{ busy === 'save' ? t('saving') : t('saveDraft') }}</button>
        <button type="button" class="primary" :disabled="readonly || !draft || !!busy" data-testid="publish-page" @click="editor.publish()">{{ busy === 'publish' ? t('publishing') : t('publish') }}</button></div>
    </header>
    <div v-if="sidebarDraft" class="used-on"><strong>{{ t('usedOn') }}</strong><span>{{ usedOn || t('notAssigned') }}</span><button type="button" @click="editor.select('page'); advanced = false; pane = 'controls'">{{ t('edit') }}</button></div>
    <div v-if="publicationUnknown" class="testing-row" role="status">{{ t('publicationConnectionLost') }}</div>
    <div v-if="publicationFailed" class="publication-error" role="alert">
      <p>{{ publishedRevision === null ? t('publishFailed') : t('publishFailedPreviousLive') }}</p>
      <button type="button" :disabled="readonly || !!busy" @click="editor.publish()">{{ t('retryPublish') }}</button>
      <details v-if="publication?.details"><summary>{{ t('publicationDetails') }}</summary><p>{{ publication.details }}</p></details>
    </div>
    <div v-if="error" class="error-row"><ErrorBanner role="alert" :message="error" @dismiss="error = ''" /><button v-if="!draft" type="button" @click="editor.load()">{{ t('retry') }}</button></div>
    <div v-if="catalogError" class="error-row"><ErrorBanner role="alert" :message="catalogError" @dismiss="catalogError = ''" /><button type="button" @click="loadCatalog">{{ t('retry') }}</button></div>
    <div v-if="postsError" class="error-row"><ErrorBanner role="alert" :message="postsError" @dismiss="postsError = ''" /></div>
    <div v-if="removed" class="undo-row" role="status"><span>{{ t('removed') }}: {{ removed.section.name }}</span><button type="button" @click="editor.undoRemove()">{{ t('undo') }}</button></div>
    <div class="pane-tabs" role="group" :aria-label="t('preview')">
      <button type="button" :aria-pressed="pane === 'controls'" :class="{ active: pane === 'controls' }" @click="pane = 'controls'">{{ t('controls') }}</button>
      <button type="button" :aria-pressed="pane === 'preview'" :class="{ active: pane === 'preview' }" @click="pane = 'preview'">{{ t('preview') }}</button>
    </div>
    <div v-if="loading" class="loading"><LoadingPlaceholder :text="t('loading')" /></div>
    <div v-else-if="draft" class="workspace">
      <aside ref="inspector" class="inspector" :aria-label="t('controls')">
        <fieldset class="editing-controls" :disabled="readonly">
        <PageAdvanced v-if="advanced && catalog" :document="draft.document" :title="title" :root-label="portal ? t('portal') : undefined" :selected-id="selectedId" :catalog="catalog" :theme="theme" :sidebar="sidebar"
          @select="select" @update="updateTarget" @back="advanced = false" @preview="requestPreview" />
        <template v-else>
          <div class="inspector-head"><h2>{{ t('sections') }}</h2><button type="button" :disabled="!catalog || editor.entries.value.length >= 64" @click="addModal = true"><span class="i-carbon-add" aria-hidden="true" />{{ t('add') }}</button></div>
          <SectionOutline class="desktop-outline" :sections="draft.document.sections" :selected-id="selectedId" :settings-label="settingsLabel" @select="select" />
          <details class="section-directory" :open="directoryOpen" @toggle="directoryOpen = ($event.target as HTMLDetailsElement).open">
            <summary>{{ selected?.name ?? settingsLabel }}</summary>
            <SectionOutline :sections="draft.document.sections" :selected-id="selectedId" :settings-label="settingsLabel" @select="select($event); directoryOpen = false" />
          </details>
          <div v-if="selected" class="section-settings">
            <div class="settings-title"><h2>{{ selected.name }}</h2><div class="reorder">
              <button type="button" :aria-label="t('moveUp')" :title="t('moveUp')" :disabled="selectedIndex <= 0" @click="editor.move(-1)"><span class="i-carbon-chevron-up" aria-hidden="true" /></button>
              <button type="button" :aria-label="t('moveDown')" :title="t('moveDown')" :disabled="selectedIndex >= siblingCount - 1" @click="editor.move(1)"><span class="i-carbon-chevron-down" aria-hidden="true" /></button>
            </div></div>
            <label class="field"><span>{{ t('name') }}</span><input ref="sectionName" :value="selected.name" @input="editor.updateSection(selected.id, { name: ($event.target as HTMLInputElement).value })"></label>
            <label v-if="sidebar" class="field"><span>{{ t('showOn') }}</span><select :value="selected.show_on ?? 'all'" @change="editor.updateSection(selected.id, { show_on: ($event.target as HTMLSelectElement).value })"><option value="all">{{ t('allPages') }}</option><option value="articles">{{ t('articles') }}</option><option value="pages">{{ t('archivesAndPages') }}</option></select></label>
            <SectionFields :key="selected.id" :section="selected" :default-space="adapter.owner?.slug ?? (portal && !home ? slug : undefined)" :definition="definition" :theme="theme" :posts="posts" :spaces="spaces" :categories="catalog?.categories ?? []" :bylines="catalog?.bylines ?? []" :types="catalog?.types ?? []" :depth="editor.selectedEntry.value?.depth ?? 0" :section-count="editor.entries.value.length" @select="select" @update="editor.updateSection(selected.id, $event)" />
            <button type="button" class="advanced-entry" :disabled="!catalog" @click="advanced = true">{{ t('advanced') }}<span class="i-carbon-chevron-right" aria-hidden="true" /></button>
            <div class="section-actions"><button type="button" :disabled="editor.entries.value.length >= 64" @click="editor.duplicate()"><span class="i-carbon-copy" aria-hidden="true" />{{ t('duplicate') }}</button>
              <button type="button" class="danger" @click="editor.remove()"><span class="i-carbon-trash-can" aria-hidden="true" />{{ t('remove') }}</button></div>
          </div>
          <div v-else class="section-settings">
            <div v-if="!draft.document.sections.length" class="empty"><h2>{{ t('start') }}</h2><p>{{ t('empty') }}</p><button type="button" :disabled="!catalog" @click="addModal = true">{{ t('add') }}</button></div>
            <h2>{{ settingsLabel }}</h2>
            <label v-if="'title' in draft" class="field"><span>{{ t('title') }}</span><input v-model="draft.title"></label>
            <label v-if="ownedPage && 'slug' in draft" class="field"><span>{{ t('urlPath') }}</span><span class="owned-url"><span>/blogs/{{ adapter.owner?.slug }}/</span><input v-model="draft.slug" :aria-label="t('urlPath')" maxlength="128"></span></label>
            <label v-if="!sidebar && !ownedPage" class="field"><span>{{ t('url') }}</span><input :value="publicUrl" readonly></label>
            <label v-if="!sidebar && !portal && !ownedPage" class="field"><span>{{ t('space') }}</span><select v-model="draft.document.space"><option :value="null">{{ t('site') }}</option><option v-for="space in catalog?.spaces ?? []" :key="space.slug" :value="space.slug">{{ space.name }}</option></select></label>
            <label v-if="!portal && !ownedPage" class="field"><span>{{ t('theme') }}</span><select v-model="draft.document.theme"><option v-if="!sidebar" :value="null">{{ t('inheritTheme') }} ({{ theme }})</option><option v-for="entry in catalog?.themes ?? []" :key="entry.slug" :value="entry.slug">{{ entry.name }}</option></select></label>
            <label v-if="portal || ownedPage" class="field"><span>{{ t('theme') }}</span><input :value="theme" readonly><span v-if="ownedPage" class="text-admin-muted">{{ t('inheritedFrom', { space: adapter.owner?.name }) }}</span></label>
            <template v-if="ownedPage && 'slug' in draft && 'sidebar' in draft">
              <label class="field"><span>{{ t('sidebar') }}</span><select v-model="draft.sidebar"><option value="inherit">{{ t('useSpaceSidebar') }}</option><option value="none">{{ t('none') }}</option></select></label>
            </template>
            <SidebarAssignments v-if="sidebarDraft" v-model="sidebarDraft.targets" :choices="targetChoices" />
            <template v-if="'in_nav' in draft"><label class="check"><input v-model="draft.in_nav" type="checkbox">{{ t('inNav') }}</label>
            <label v-if="draft.in_nav" class="field"><span>{{ t('navOrder') }}</span><input v-model.number="draft.nav_order" type="number" min="0"></label></template>
            <button type="button" class="advanced-entry" :disabled="!catalog" @click="advanced = true">{{ t('advanced') }}<span class="i-carbon-chevron-right" aria-hidden="true" /></button>
          </div>
        </template>
        </fieldset>
      </aside>
      <section class="preview-pane" :aria-label="t('visitorPreview')">
        <label v-if="sidebar" class="route-picker"><span>{{ t('previewPage') }}</span><select v-model="previewRoute"><option v-if="!previewRoutes.length" value="">{{ t('choosePreviewTarget') }}</option><option v-for="entry in previewRoutes" :key="entry.value" :value="entry.value">{{ entry.label }}</option></select></label>
        <div class="preview-bar"><span>{{ t('visitorPreview') }}</span><div class="actions"><div role="group" :aria-label="t('preview')">
          <button type="button" :aria-pressed="viewport === 'desktop'" :class="{ active: viewport === 'desktop' }" @click="viewport = 'desktop'">{{ t('desktop') }}</button>
          <button type="button" :aria-pressed="viewport === 'mobile'" :class="{ active: viewport === 'mobile' }" @click="viewport = 'mobile'">{{ t('mobile') }}</button></div>
          <button type="button" :aria-label="t('refresh')" :title="t('refresh')" @click="requestPreview()"><span class="i-carbon-renew" aria-hidden="true" /></button></div></div>
        <div v-if="testingScripts" class="testing-row" role="status"><span>{{ t('testing') }}</span><button type="button" @click="requestPreview()">{{ t('stopTesting') }}</button></div>
        <div v-if="previewError" class="error-row"><ErrorBanner role="alert" :message="previewError" @dismiss="previewError = ''" /><button type="button" @click="requestPreview()">{{ t('retry') }}</button></div>
        <div class="preview-scroll" :class="{ compact: viewport === 'mobile' }" :aria-busy="previewLoading">
          <div v-if="sidebar && !previewRoute" class="empty">{{ t('choosePreviewTarget') }}</div>
          <div v-else-if="previewLoading || (previewUrl && !previewReady)" class="preview-loading" role="status">{{ t('previewLoading') }}</div>
          <iframe v-if="previewUrl" ref="frame" :key="`${previewUrl}-${testingScripts}`" :src="previewUrl" sandbox="allow-scripts" :title="t('visitorPreview')" referrerpolicy="no-referrer" @load="onFrameLoad" />
          <div v-else-if="(!sidebar || previewRoute) && !previewLoading && !previewError" class="empty"><p>{{ t('previewEmpty') }}</p><button type="button" @click="requestPreview()">{{ t('retry') }}</button></div>
        </div>
      </section>
    </div>
    <BaseModal v-if="addModal && catalog" :title="t('add')" width="520px" @close="addModal = false">
      <div class="type-picker"><button v-for="type in catalog.types" :key="type.name" type="button" @click="addSection(type)">{{ type.label }}</button></div>
    </BaseModal>
  </div>
</template>

<style scoped>
.owned-url { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; overflow-wrap: anywhere; }.owned-url input { flex: 1; min-width: 80px; }
.editing-controls { margin: 0; padding: 0; border: 0; min-width: 0; }
.inspector { scroll-padding-top: 84px; }
.inspector-head { position: sticky; top: -16px; z-index: 2; padding: 12px 0; background: var(--admin-surface); border-bottom: 1px solid var(--admin-border); }
.inspector-head button { min-height: 44px; }
.used-on { display: flex; gap: 10px; align-items: center; padding: 8px 16px; border-bottom: 1px solid var(--admin-border); font-size: 12px; }.used-on span { flex: 1; overflow-wrap: anywhere; }.route-picker { display: flex; align-items: center; gap: 12px; padding: 8px 14px; background: var(--admin-surface); border-bottom: 1px solid var(--admin-border); font-size: 12px; }.route-picker select { min-width: 0; flex: 1; min-height: 36px; color: var(--admin-fg); background: var(--admin-bg); border: 1px solid var(--admin-border); border-radius: 5px; padding: 6px; }
.section-editor { container: page-editor / inline-size; height: 100%; display: flex; flex-direction: column; min-height: 0; color: var(--admin-fg); background: var(--admin-bg); }
.publication-error { padding: 12px 16px; border-bottom: 1px solid var(--admin-border); background: var(--admin-surface); font-size: 13px; }.publication-error p { margin: 0 0 8px; }.publication-error details { margin-top: 10px; }.publication-error summary { cursor: pointer; }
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
