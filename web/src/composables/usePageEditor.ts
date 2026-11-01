import { computed, ref, watch } from 'vue'
import type { PageDraft, PageSection } from '@/api/page-editor'
import type { SectionTypeDef } from '@/api/generated'
import { sectionEntries, createPageSection, duplicatePageSection } from '@/utils/page-sections'
import { toErrorMessage } from '@/utils/error'
import { useDraftPublication, type DraftApi, type PublicationOptions } from './useDraftPublication'
import { pruneSectionLinks } from '@/components/page-editor/rich-text-links'

type DocumentDraft = Pick<PageDraft, 'document'>
export interface EditorApi<D> extends DraftApi<D> {
  preview: (slug: string, draft: D, testScripts: boolean) => Promise<{ token: string }>
}
const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T

export function usePageEditor<D extends DocumentDraft = PageDraft>(slug: string, api: EditorApi<D>, options: PublicationOptions = { saveBeforePublish: true }) {
  const publication = useDraftPublication(slug, api, options)
  const { draft, error } = publication
  const selectedId = ref('page')
  const previewError = ref('')
  const previewUrl = ref('')
  const previewLoading = ref(false)
  const testingScripts = ref(false)
  const removals = ref<{ section: PageSection; index: number; parentId?: string; tabId?: string }[]>([])
  const removed = computed(() => removals.value.at(-1) ?? null)
  let previewSequence = 0
  let alive = true
  const entries = computed(() => sectionEntries(draft.value?.document.sections ?? []))
  const selectedEntry = computed(() => entries.value.find(e => e.section.id === selectedId.value))
  const selected = computed(() => selectedEntry.value?.section ?? null)
  watch(draft, () => {
    previewSequence++
    testingScripts.value = false
    previewUrl.value = ''
    previewLoading.value = !!draft.value
  }, { deep: true, flush: 'sync' })

  async function load() {
    if (!await publication.load()) return
    selectedId.value = draft.value?.document.sections[0]?.id ?? 'page'
    removals.value = []
  }
  function select(id: string) { selectedId.value = id }
  function updateSection(id: string, values: Record<string, unknown>) {
    if (!draft.value) return
    const entry = entries.value.find(e => e.section.id === id)
    if (entry) {
      entry.siblings[entry.index] = { ...entry.section, ...values } as PageSection
      pruneSectionLinks(entry.siblings[entry.index]!)
      // New local sections contain the catalog defaults; optional collections
      // are filled by the server on save and may still be absent while editing.
      const portable = sectionEntries(draft.value.document.sections).some(({ section }) =>
        Object.keys(section.links ?? {}).length > 0 ||
        (section.type === 'hero' && (section.cta_target || section.buttons?.some(button => button.target))) ||
        (section.type === 'buttons' && section.items?.some(button => button.target)) ||
        (section.type === 'gallery' && section.images?.some(image => image.target)) ||
        (section.type === 'carousel' && section.slides?.some(slide => slide.target)))
      if (portable) draft.value.document.version = 3
    }
  }
  function add(type: SectionTypeDef) {
    if (!draft.value || entries.value.length >= 64) return
    const section = createPageSection(type)
    draft.value.document.sections.push(section); select(section.id)
  }
  function duplicate() {
    const entry = selectedEntry.value
    if (!draft.value || !entry || entries.value.length + sectionEntries([entry.section]).length > 64) return
    const copy = duplicatePageSection(entry.section)
    entry.siblings.splice(entry.index + 1, 0, copy); select(copy.id)
  }
  function move(direction: -1 | 1) {
    const entry = selectedEntry.value
    if (!entry) return
    const target = entry.index + direction
    if (target < 0 || target >= entry.siblings.length) return
    entry.siblings.splice(target, 0, entry.siblings.splice(entry.index, 1)[0]!)
  }
  function remove() {
    const entry = selectedEntry.value
    if (!entry) return
    const parent = entries.value.find(e => e.section.id === entry.parentId)?.section
    const tabId = parent?.type === 'tabs' ? parent.tabs.find(t => t.sections.some(s => s.id === entry.section.id))?.id : undefined
    removals.value.push({ section: clone(entry.section), index: entry.index, parentId: entry.parentId, tabId })
    entry.siblings.splice(entry.index, 1)
    select(entry.siblings[Math.min(entry.index, entry.siblings.length - 1)]?.id ?? entry.parentId ?? 'page')
  }
  function undoRemove() {
    if (!draft.value || !removed.value || entries.value.length + sectionEntries([removed.value.section]).length > 64) return
    const { section, index, parentId, tabId } = removed.value
    const parent = entries.value.find(e => e.section.id === parentId)?.section
    const siblings = parentId ? (parent?.type === 'tabs' ? parent.tabs.find(t => t.id === tabId)?.sections : parent?.type === 'group' ? parent.sections : undefined) : draft.value.document.sections
    if (!siblings) { error.value = 'Restore the parent section first.'; return }
    siblings.splice(Math.min(index, siblings.length), 0, clone(section))
    select(section.id); removals.value.pop()
  }
  async function refreshPreview(testScripts = false) {
    if (!draft.value) return
    const sequence = ++previewSequence
    previewLoading.value = true; previewError.value = ''
    try {
      const result = await api.preview(slug, clone(draft.value), testScripts)
      if (!alive || sequence !== previewSequence) return
      testingScripts.value = testScripts
      previewUrl.value = `/api/preview/html/${encodeURIComponent(result.token)}`
    } catch (e) {
      if (alive && sequence === previewSequence) previewError.value = toErrorMessage(e, 'Could not preview page. Try again.')
    } finally { if (alive && sequence === previewSequence) previewLoading.value = false }
  }
  function dispose() { alive = false; previewSequence++; publication.dispose() }
  return { ...publication, entries, selectedEntry, selectedId, selected,
    previewUrl, previewError, previewLoading, testingScripts, removed, load, select, updateSection,
    add, duplicate, move, remove, undoRemove, refreshPreview, dispose }
}
