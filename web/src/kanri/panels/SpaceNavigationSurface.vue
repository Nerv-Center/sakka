<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { onBeforeRouteLeave, onBeforeRouteUpdate } from 'vue-router'
import type { SpaceInfo } from '@/api/types'
import type { NavigationCatalog, NavigationDraft, LinkDestination, DestinationPage } from '@/api/generated'
import { getSpaceNavigation, getNavigationCatalog, saveSpaceNavigation, publishSpaceNavigation, getNavigationPublication, previewSpaceNavigation } from '@/api/space-navigation'
import { isForbidden } from '@/api/http-error'
import { useDraftPublication } from '@/composables/useDraftPublication'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import { toErrorMessage } from '@/utils/error'
import NavigationLinkEditor from '@/components/navigation/NavigationLinkEditor.vue'
import DestinationPicker from '@/components/navigation/DestinationPicker.vue'
import PageHeader from '@/components/ui/PageHeader.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'

const props = defineProps<{ scope: SpaceInfo; canCustomize: boolean }>()
const emit = defineEmits<{ 'permission-denied': [] }>()
const { t } = usePageEditorI18n()
async function request<T>(operation: Promise<T>): Promise<T> {
  try { return await operation }
  catch (e) { if (isForbidden(e)) emit('permission-denied'); throw e }
}
const editor = useDraftPublication(props.scope.slug, {
  get: space => request(getSpaceNavigation(space)), save: (space, value, revision) => request(saveSpaceNavigation(space, value, revision)),
  publish: (space, revision, id) => request(publishSpaceNavigation(space, revision, id)), publication: id => request(getNavigationPublication(props.scope.slug, id)),
})
const { draft, revision, loading, busy, error, dirty, publishedRevision, publication, publicationUnknown, publicationFailed, publicationAccepted } = editor
const catalog = ref<NavigationCatalog | null>(null), catalogError = ref('')
const slot = ref('header'), selectedId = ref(''), editing = ref(false), adding = ref(false), removingMenu = ref(false)
const slots = computed(() => [...catalog.value?.slots ?? [], ...Object.keys(draft.value?.menus ?? {}).filter(id => !catalog.value?.slots.some(s => s.id === id)).map(id => ({ id, label: id }))])
const missingSlot = computed(() => !!catalog.value && !catalog.value.slots.some(s => s.id === slot.value))
const items = computed(() => draft.value?.menus[slot.value] ?? [])
const selectedIndex = computed(() => items.value.findIndex(item => item.id === selectedId.value))
const selected = computed(() => items.value[selectedIndex.value] ?? null)
const count = computed(() => Object.values(draft.value?.menus ?? {}).reduce((total, menu) => total + menu.length, 0))
const status = computed(() => t(publicationUnknown.value ? 'checkingPublication' : publicationAccepted.value ? 'publishing' : publicationFailed.value ? 'publishFailed' : dirty.value ? 'unsaved' : publishedRevision.value === null ? 'unpublished' : publishedRevision.value === revision.value ? 'published' : 'saved'))
watch(slot, () => { selectedId.value = items.value[0]?.id ?? ''; editing.value = false })
watch(items, value => { if (!value.some(item => item.id === selectedId.value)) selectedId.value = value[0]?.id ?? '' })
function update(value: NavigationDraft['menus'][string][number]) { if (draft.value && selectedIndex.value >= 0) draft.value.menus[slot.value]![selectedIndex.value] = value }
function move(index: number, delta: number) {
  if (!draft.value || index + delta < 0 || index + delta >= items.value.length) return
  const next = [...items.value]; next.splice(index + delta, 0, next.splice(index, 1)[0]!); draft.value.menus[slot.value] = next
}
function remove() { if (draft.value) { draft.value.menus[slot.value] = items.value.filter(item => item.id !== selectedId.value); editing.value = false } }
function add(value: LinkDestination, summary: DestinationPage['items'][number]) {
  if (!draft.value || count.value >= 100) return
  const item = { id: `link-${crypto.randomUUID()}`, label: summary.title, target: value.target, section_id: value.section_id ?? null, new_tab: false, icon: null }
  draft.value.menus[slot.value] = [...items.value, item]; selectedId.value = item.id; editing.value = true; adding.value = false
}
async function loadCatalog() {
  catalogError.value = ''
  try { catalog.value = await request(getNavigationCatalog(props.scope.slug)); if (!slots.value.some(s => s.id === slot.value)) slot.value = slots.value[0]?.id ?? 'header' }
  catch (e) { catalogError.value = toErrorMessage(e, t('catalogFailed')) }
}
const previewUrl = ref(''), previewError = ref(''), previewLoading = ref(false)
let previewSequence = 0, timer: ReturnType<typeof setTimeout> | undefined, alive = true
async function preview() {
  if (!draft.value || !props.canCustomize) return
  const sequence = ++previewSequence
  previewLoading.value = true; previewError.value = ''
  try {
    const result = await request(previewSpaceNavigation(props.scope.slug, JSON.parse(JSON.stringify(draft.value))))
    if (alive && sequence === previewSequence) previewUrl.value = `/api/preview/html/${encodeURIComponent(result.token)}`
  } catch (e) { if (alive && sequence === previewSequence) previewError.value = toErrorMessage(e, t('previewFailed')) }
  finally { if (alive && sequence === previewSequence) previewLoading.value = false }
}
watch(draft, () => { previewSequence++; previewUrl.value = ''; clearTimeout(timer); timer = setTimeout(() => { void preview() }, 450) }, { deep: true, flush: 'sync' })
async function load() { await Promise.all([editor.load(), loadCatalog()]) }
watch(() => props.canCustomize, allowed => { if (allowed && !draft.value) void load() })
function canLeave() { if (!dirty.value && (!busy.value || publicationAccepted.value)) return true; error.value = t(busy.value ? 'waitForSave' : 'saveBeforeLeaving'); return false }
function beforeUnload(event: BeforeUnloadEvent) { if (dirty.value || (busy.value && !publicationAccepted.value)) { event.preventDefault(); event.returnValue = '' } }
onBeforeRouteLeave(canLeave); onBeforeRouteUpdate(canLeave)
onMounted(() => { window.addEventListener('beforeunload', beforeUnload); if (props.canCustomize && props.scope.space_type === 'blog') void load() })
onUnmounted(() => { alive = false; previewSequence++; clearTimeout(timer); editor.dispose(); window.removeEventListener('beforeunload', beforeUnload) })
</script>

<template>
  <EmptyState v-if="scope.space_type !== 'blog'" icon="i-carbon-tree-view">{{ t('blogNavigationOnly') }}</EmptyState>
  <EmptyState v-else-if="!canCustomize && !draft" icon="i-carbon-locked">{{ t('customizationDenied') }}</EmptyState>
  <div v-else class="navigation-editor" :data-edit="editing">
    <PageHeader :title="t('navigation')"><template #actions><div class="save-actions"><span role="status">{{ status }}</span><button class="btn-secondary" data-testid="save-navigation" :disabled="!canCustomize || !!busy || !draft" @click="editor.saveDraft()">{{ t(busy === 'save' ? 'saving' : 'saveDraft') }}</button><button class="btn-primary" data-testid="publish-navigation" :disabled="!canCustomize || !!busy || !draft || !catalog" @click="editor.publish()">{{ t(busy === 'publish' ? 'publishing' : 'publish') }}</button></div></template></PageHeader>
    <div class="navigation-content">
      <template v-if="error"><ErrorBanner :message="error" /><button v-if="!draft" class="btn-secondary" @click="editor.load()">{{ t('retry') }}</button></template>
      <template v-if="catalogError"><ErrorBanner :message="catalogError" /><button class="btn-secondary" @click="loadCatalog">{{ t('retry') }}</button></template>
      <p v-if="publicationUnknown" role="status">{{ t('publicationConnectionLost') }}</p>
      <div v-if="publicationFailed" class="publication-error" role="alert"><p>{{ t(publishedRevision === null ? 'publishFailed' : 'publishFailedPreviousLive') }}</p><button class="btn-secondary" :disabled="!canCustomize || !!busy" @click="editor.publish()">{{ t('retryPublish') }}</button><details v-if="publication?.details"><summary>{{ t('publicationDetails') }}</summary><p>{{ publication.details }}</p></details></div>
      <LoadingPlaceholder v-if="loading" />
      <fieldset v-else-if="draft" :disabled="!canCustomize" class="controls">
        <div class="menu-slots" role="group" :aria-label="t('menuLocation')"><button v-for="entry in slots" :key="entry.id" class="btn-secondary" :aria-pressed="slot === entry.id" @click="slot = entry.id">{{ entry.label }}</button></div>
        <div v-if="missingSlot" role="alert" class="missing-slot"><p>{{ t('menuUnavailable', { slot }) }}</p><button class="btn-danger" @click="removingMenu = true">{{ t('removeMenu') }}</button></div>
        <div class="nav-layout">
          <div class="menu-list"><div v-for="(item, index) in items" :key="item.id" class="menu-row" :class="{ selected: item.id === selectedId }"><button class="open-link" :aria-pressed="item.id === selectedId" @click="selectedId = item.id; editing = true"><span :class="item.target.kind === 'portal' ? 'i-carbon-home' : item.target.kind === 'url' ? 'i-carbon-launch' : 'i-carbon-document'" aria-hidden="true" /><span class="row-copy"><strong>{{ item.label }}</strong><small>{{ t(item.target.kind) }}</small></span></button><div class="reorder"><button class="icon-btn" :aria-label="`${t('moveUp')}: ${item.label}`" :disabled="index === 0" @click="move(index, -1)"><span class="i-carbon-chevron-up" aria-hidden="true" /></button><button class="icon-btn" :aria-label="`${t('moveDown')}: ${item.label}`" :disabled="index === items.length - 1" @click="move(index, 1)"><span class="i-carbon-chevron-down" aria-hidden="true" /></button></div></div>
            <EmptyState v-if="!items.length" icon="i-carbon-link" compact>{{ t('noMenuLinks') }}</EmptyState><button class="btn-secondary add-link" :disabled="count >= 100 || missingSlot || !catalog" @click="adding = true"><span class="i-carbon-add" aria-hidden="true" />{{ t('addLink') }}</button></div>
          <NavigationLinkEditor v-if="selected" :key="selected.id" :item="selected" :space="scope.slug" @update="update" @remove="remove" @back="editing = false" />
        </div>
      </fieldset>
      <section v-if="draft" class="navigation-preview" :aria-label="t('headerPreview')"><div class="preview-heading"><h2>{{ t('headerPreview') }}</h2><button class="icon-btn" :aria-label="t('refresh')" :disabled="!canCustomize || previewLoading" @click="preview"><span class="i-carbon-renew" aria-hidden="true" /></button></div><ErrorBanner v-if="previewError" :message="previewError" /><LoadingPlaceholder v-else-if="previewLoading" /><iframe v-if="previewUrl" :src="previewUrl" sandbox="allow-scripts" referrerpolicy="no-referrer" :title="t('headerPreview')" /></section>
    </div>
    <DestinationPicker v-if="adding" :space="scope.slug" @select="add" @close="adding = false" />
    <ConfirmModal v-if="removingMenu" :title="t('removeMenu')" :message="t('removeMenuQuestion', { slot })" @cancel="removingMenu = false" @confirm="draft && delete draft.menus[slot]; removingMenu = false; slot = catalog?.slots[0]?.id ?? 'header'" />
  </div>
</template>

<style scoped>
.navigation-editor { container: navigation-editor / inline-size; height: 100%; display: flex; flex-direction: column; min-height: 0; }.navigation-content { overflow: auto; flex: 1; padding: 24px 28px; }.save-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }.save-actions > span { color: var(--admin-muted); font-size: 12px; }.controls { border: 0; margin: 0; padding: 0; min-width: 0; }.menu-slots { display: flex; gap: 8px; flex-wrap: wrap; margin-bottom: 20px; }.menu-slots [aria-pressed=true] { color: var(--admin-accent-text); background: var(--admin-accent-soft); border-color: var(--admin-accent); }.nav-layout { display: grid; grid-template-columns: minmax(220px, 1fr) minmax(270px, 1fr); gap: 24px; align-items: start; }.menu-list { min-width: 0; }.menu-row { display: flex; align-items: center; border: 1px solid var(--admin-border); border-radius: 5px; margin-bottom: 8px; background: var(--admin-surface); }.menu-row.selected { border-color: var(--admin-accent); }.open-link { display: flex; gap: 12px; align-items: center; flex: 1; min-width: 0; border: 0; background: transparent; color: var(--admin-fg); text-align: left; padding: 12px; cursor: pointer; }.row-copy { display: flex; flex-direction: column; gap: 5px; min-width: 0; }.row-copy strong { font-size: 13px; font-weight: 500; overflow-wrap: anywhere; }.row-copy small { color: var(--admin-muted); font-size: 12px; }.reorder { display: flex; padding-right: 6px; flex-shrink: 0; }.add-link { width: 100%; margin-top: 8px; min-height: 40px; }.navigation-preview { margin-top: 28px; border-top: 1px solid var(--admin-border); padding-top: 16px; }.preview-heading { display: flex; justify-content: space-between; align-items: center; margin-bottom: 12px; }.preview-heading h2 { font-size: 14px; margin: 0; }iframe { width: 100%; height: 160px; border: 1px solid var(--admin-border); border-radius: 5px; background: var(--admin-surface); }.publication-error,.missing-slot { font-size: 13px; margin-bottom: 18px; }.publication-error details { margin-top: 12px; }.missing-slot { color: var(--admin-danger-text); }
:is(button,summary):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@container navigation-editor (max-width:700px) { .navigation-content { padding: 16px; }.nav-layout { display: block; }[data-edit=true] .menu-list,[data-edit=false] :deep(.link-editor) { display: none; }.save-actions { justify-content: flex-end; }.save-actions > span { width: 100%; text-align: right; }.save-actions button,.reorder button,.add-link { min-height: 44px; }.reorder button { min-width: 44px; } }
</style>
