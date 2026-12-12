<script setup lang="ts">
import { computed, ref, useId, watch } from 'vue'
import type { DestinationPage, LinkDestination, SectionDestination } from '@/api/generated'
import { getDestinationSections, searchDestinations } from '@/api/space-navigation'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'
import { useDestinationOwner } from './destination-context'
import DestinationPicker from './DestinationPicker.vue'

const props = defineProps<{ modelValue?: LinkDestination | null; legacyUrl?: string; space?: string; removable?: boolean; error?: string }>()
const emit = defineEmits<{ 'update:modelValue': [value: LinkDestination | null]; 'update:legacyUrl': [value: string] }>()
const { t } = usePageEditorI18n()
const errorId = useId()
const inheritedOwner = useDestinationOwner()
const owner = computed(() => props.space ?? inheritedOwner?.value)
const open = ref(false), loading = ref(false), failed = ref(false)
const summary = ref<DestinationPage['items'][number] | null>(null), sections = ref<SectionDestination[]>([])
const target = computed(() => props.modelValue?.target)
watch([owner, target], async ([space, current], _, onCleanup) => {
  summary.value = null; sections.value = []; failed.value = false; loading.value = false
  if (!space || !current || current.kind === 'url') return
  const controller = new AbortController()
  let active = true
  onCleanup(() => { active = false; controller.abort() })
  const key = current.kind === 'portal' ? current.scope.kind === 'space' ? current.scope.key : 'portal' : current.key
  loading.value = true
  try {
    const [found, anchors] = await Promise.all([searchDestinations(space, { key, limit: 1 }, controller.signal), getDestinationSections(space, current, controller.signal)])
    if (!active) return
    const candidate = found.items[0]
    // A key in a forged owner scope is not the same destination.
    summary.value = candidate?.target.kind === current.kind && 'scope' in candidate.target && candidate.target.scope.kind === current.scope.kind && (current.scope.kind === 'this_space' || (candidate.target.scope.kind === 'space' && current.scope.key === candidate.target.scope.key)) ? candidate : null
    sections.value = anchors
    failed.value = !summary.value
  } catch { if (active) failed.value = true }
  finally { if (active) loading.value = false }
}, { immediate: true })
const name = computed(() => target.value?.kind === 'url' ? target.value.url : summary.value?.title ?? (loading.value ? t('loading') : target.value ? t('destinationUnavailable') : props.legacyUrl || t('chooseDestination')))
const url = computed(() => {
  const value = target.value?.kind === 'url' ? target.value.url : summary.value?.public_url ?? props.legacyUrl
  const section = props.modelValue?.section_id
  const fragment = sections.value.find(entry => entry.id === section)?.fragment
  if (section && !fragment) return ''
  return value ? value + (fragment ? `#${fragment}` : '') : ''
})
const missingSection = computed(() => props.modelValue?.section_id && !sections.value.some(section => section.id === props.modelValue?.section_id))
function choose(value: LinkDestination, selected: DestinationPage['items'][number]) {
  summary.value = selected; emit('update:legacyUrl', ''); emit('update:modelValue', value); open.value = false
}
function setSection(value: string) { if (target.value) emit('update:modelValue', { target: target.value, ...(value ? { section_id: value } : {}) }) }
function clear() { emit('update:legacyUrl', ''); emit('update:modelValue', null) }
</script>

<template>
  <div class="destination-field">
    <span class="field-label">{{ t('destination') }}</span>
    <button v-if="owner" type="button" class="destination-control" aria-haspopup="dialog" :aria-expanded="open" :aria-invalid="error ? 'true' : undefined" :aria-describedby="error ? errorId : undefined" @click="open = true"><span>{{ name }}<small v-if="summary && !summary.published">{{ t('draft') }}</small></span><span class="i-carbon-chevron-right" aria-hidden="true" /></button>
    <label v-else class="url-only"><span>{{ t('url') }}</span><input class="input-base" :value="legacyUrl" :aria-invalid="error ? 'true' : undefined" :aria-describedby="error ? errorId : undefined" @input="emit('update:legacyUrl', ($event.target as HTMLInputElement).value)"></label>
    <p v-if="error" :id="errorId" role="alert" class="field-error">{{ error }}</p>
    <p v-if="failed" role="alert" class="field-error">{{ t('destinationUnavailable') }}</p>
    <p v-else-if="summary && !summary.published" class="field-error">{{ t('destinationUnpublished', { title: summary.title }) }} <RouterLink v-if="target?.kind === 'page' && target.scope.kind === 'this_space'" :to="`/s/${encodeURIComponent(owner!)}/pages/${encodeURIComponent(target.key)}`">{{ t('openPage') }}</RouterLink></p>
    <label v-if="target?.kind === 'portal' || target?.kind === 'page'" class="section-field"><span>{{ t('section') }}</span><select :value="modelValue?.section_id ?? ''" class="input-base" :disabled="loading || failed" @change="setSection(($event.target as HTMLSelectElement).value)"><option value="">{{ t('topOfPage') }}</option><option v-if="missingSection" :value="modelValue?.section_id">{{ t('sectionUnavailable') }}</option><option v-for="section in sections" :key="section.id" :value="section.id">{{ section.name }}</option></select></label>
    <dl v-if="url" class="resolution"><dt>{{ t('destinationUrl') }}</dt><dd>{{ url }}</dd></dl>
    <button v-if="removable && (target || legacyUrl)" type="button" class="btn-secondary clear" @click="clear">{{ t('removeLink') }}</button>
    <DestinationPicker v-if="open && owner" :space="owner" :initial-url="target?.kind === 'url' ? target.url : legacyUrl" @select="choose" @close="open = false" />
  </div>
</template>

<style scoped>
.destination-field { display: flex; flex-direction: column; gap: 8px; margin-bottom: 16px; min-width: 0; }.field-label,.section-field,.url-only { font-size: 12px; }.section-field,.url-only { display: flex; flex-direction: column; gap: 7px; margin-top: 7px; }.destination-control { display: flex; align-items: center; justify-content: space-between; text-align: left; gap: 12px; padding: 11px; min-height: 44px; width: 100%; border: 1px solid var(--admin-border); border-radius: 5px; background: var(--admin-bg); color: var(--admin-fg); cursor: pointer; font: inherit; font-size: 13px; }.destination-control > span:first-child { min-width: 0; overflow-wrap: anywhere; }.destination-control > span:last-child { flex-shrink: 0; }.destination-control small { display: block; color: var(--admin-muted); margin-top: 4px; }.resolution { margin: 8px 0 0; font-size: 12px; display: flex; flex-direction: column; gap: 5px; }.resolution dt { color: var(--admin-muted); }.resolution dd { margin: 0; overflow-wrap: anywhere; }.field-error { color: var(--admin-danger-text); font-size: 12px; line-height: 1.5; margin: 0; }.field-error a { color: var(--admin-accent); }.clear { align-self: flex-start; } :is(button,input,select,a):focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
@media(max-width:600px) { select,input { min-height: 44px; font-size: 16px; } }
</style>
