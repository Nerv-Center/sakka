<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import type { DestinationPage, LinkDestination } from '@/api/generated'
import { useDestinations } from '@/composables/useDestinations'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import BaseModal from '@/components/ui/BaseModal.vue'
import FilterBar from '@/components/ui/FilterBar.vue'
import Badge from '@/components/ui/Badge.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import EmptyState from '@/components/ui/EmptyState.vue'

const props = defineProps<{ space: string; initialUrl?: string }>()
const emit = defineEmits<{ close: []; select: [link: LinkDestination, summary: DestinationPage['items'][number]] }>()
const { t } = usePageEditorI18n()
const tab = ref<'local' | 'other' | 'url'>(props.initialUrl ? 'url' : 'local'), query = ref(''), url = ref(props.initialUrl ?? '')
const other = ref<DestinationPage['items'][number] | null>(null), choice = ref<DestinationPage['items'][number] | null>(null)
const search = computed(() => ({ q: query.value, ...(tab.value === 'other' && !other.value ? { kind: 'space' as const } : {}), ...(other.value?.target.kind === 'portal' && other.value.target.scope.kind === 'space' ? { owner: other.value.target.scope.key } : {}) }))
const { items, cursor, loading, error, load } = useDestinations(() => props.space, search, () => tab.value !== 'url')
watch(tab, () => { query.value = ''; other.value = null; choice.value = null })
watch(query, () => { choice.value = null })
const validUrl = computed(() => {
  if (!url.value || [...url.value].some(char => char.charCodeAt(0) <= 32 || char.charCodeAt(0) === 127 || char === '\\')) return false
  try { const parsed = new URL(url.value); return ['https:', 'http:', 'mailto:', 'tel:'].includes(parsed.protocol) && !parsed.username && !parsed.password && !!(parsed.host || parsed.pathname) }
  catch { return false }
})
function choose(item: DestinationPage['items'][number]) {
  choice.value = item
  if (tab.value === 'other' && !other.value) { other.value = item; query.value = '' }
}
function apply() {
  const selected = tab.value === 'url' ? { target: { kind: 'url' as const, url: url.value }, title: url.value, published: true, public_url: url.value } : choice.value
  if (!selected || (tab.value === 'url' && !validUrl.value)) return
  emit('select', { target: selected.target }, selected)
}
</script>

<template>
  <BaseModal :title="t('chooseDestination')" width="600px" @close="emit('close')">
    <div class="picker-body">
      <div class="scope-tabs" role="group" :aria-label="t('destinationScope')"><button v-for="entry in (['local','other','url'] as const)" :key="entry" class="btn-secondary" :aria-pressed="tab === entry" @click="tab = entry">{{ t(entry === 'local' ? 'thisSpace' : entry === 'other' ? 'anotherSpace' : 'url') }}</button></div>
      <label v-if="tab === 'url'" class="url-field">{{ t('url') }}<input v-model="url" class="input-base" inputmode="url" placeholder="https://" autofocus></label>
      <template v-else>
        <div v-if="other" class="other-space"><button class="btn-secondary" @click="other = null; choice = null; query = ''"><span class="i-carbon-arrow-left" aria-hidden="true" />{{ t('spaces') }}</button><strong>{{ other.title }}</strong></div>
        <FilterBar v-model:search="query" :placeholder="t(tab === 'other' && !other ? 'searchSpaces' : 'searchDestinations')" expandable="never" search-class="w-full" />
        <div class="results" :aria-busy="loading">
          <LoadingPlaceholder v-if="loading && !items.length" />
          <template v-else-if="error"><ErrorBanner :message="error" /><button class="btn-secondary" @click="load()">{{ t('retry') }}</button></template>
          <EmptyState v-else-if="!items.length" compact>{{ t('noDestinations') }}</EmptyState>
          <button v-for="(item, index) in items" :key="JSON.stringify(item.target)" class="result" :aria-pressed="choice === item" :data-destination="index" @click="choose(item)"><span :class="item.target.kind === 'portal' ? 'i-carbon-home' : 'i-carbon-document'" aria-hidden="true" /><span class="copy"><strong>{{ item.title }}</strong><small>{{ t(item.target.kind === 'portal' ? 'portal' : item.target.kind === 'url' ? 'url' : item.target.kind) }}</small></span><Badge v-if="!item.published" variant="gray" size="sm">{{ t('draft') }}</Badge></button>
          <button v-if="cursor" class="btn-secondary more" :disabled="loading" @click="load(true)">{{ t('loadMore') }}</button>
        </div>
      </template>
    </div>
    <template #footer><button class="btn-secondary" @click="emit('close')">{{ t('cancel') }}</button><button class="btn-primary" :disabled="tab === 'url' ? !validUrl : !choice" @click="apply">{{ t('useDestination') }}</button></template>
  </BaseModal>
</template>

<style scoped>
.picker-body { padding: 18px 20px; display: flex; flex-direction: column; gap: 16px; min-width: 0; }.scope-tabs { display: flex; gap: 6px; flex-wrap: wrap; }.scope-tabs [aria-pressed=true] { border-color: var(--admin-accent); background: var(--admin-accent-soft); color: var(--admin-accent-text); }.results { max-height: 42dvh; overflow: auto; min-height: 140px; }.result { display: flex; align-items: center; gap: 12px; border: 1px solid transparent; background: transparent; color: var(--admin-fg); width: 100%; text-align: left; padding: 12px; border-radius: 5px; cursor: pointer; }.result[aria-pressed=true] { border-color: var(--admin-accent); background: var(--admin-accent-soft); }.result:hover { background: var(--admin-bg); }.copy { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 5px; }.copy strong { font-size: 13px; font-weight: 500; overflow-wrap: anywhere; }.copy small { font-size: 12px; color: var(--admin-muted); }.other-space { display: flex; gap: 12px; align-items: center; font-size: 13px; }.other-space strong { overflow-wrap: anywhere; }.url-field { display: flex; flex-direction: column; gap: 8px; font-size: 13px; }.more { margin: 12px 0; }
:is(button,input):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@media(max-width:600px) { .picker-body { padding: 16px; }button,input { min-height: 44px; }.url-field input { font-size: 16px; } }
</style>
