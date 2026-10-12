import { computed, ref, watch } from 'vue'
import type { PageDraft, PageEditorState, PageSection } from '@/api/page-editor'
import type { SectionTypeDef } from '@/api/generated'
import { toErrorMessage } from '@/utils/error'

interface EditorApi {
  get: (slug: string) => Promise<PageEditorState>
  save: (slug: string, draft: PageDraft, revision: number) => Promise<PageEditorState>
  publish: (slug: string, revision: number) => Promise<PageEditorState>
  preview: (slug: string, draft: PageDraft, testScripts: boolean) => Promise<{ token: string }>
}
// JSON documents are copied across requests and undo boundaries; Vue proxies
// cannot be structuredClone'd, and no document field carries non-JSON data.
const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T

export function usePageEditor(slug: string, api: EditorApi) {
  const draft = ref<PageDraft | null>(null)
  const revision = ref(0)
  const publishedRevision = ref<number | null>(null)
  const selectedId = ref('page')
  const loading = ref(true)
  const busy = ref<'save' | 'publish' | null>(null)
  const error = ref('')
  const previewError = ref('')
  const previewUrl = ref('')
  const previewLoading = ref(false)
  const testingScripts = ref(false)
  const savedJson = ref('')
  const removals = ref<{ section: PageSection; index: number }[]>([])
  const removed = computed(() => removals.value.at(-1) ?? null)
  let previewSequence = 0
  let loadSequence = 0
  let alive = true
  const dirty = computed(() => !!draft.value && JSON.stringify(draft.value) !== savedJson.value)
  const selected = computed(() => draft.value?.document.sections.find(s => s.id === selectedId.value) ?? null)
  watch(draft, () => {
    previewSequence++
    testingScripts.value = false
    previewUrl.value = ''
    previewLoading.value = !!draft.value
  }, { deep: true, flush: 'sync' })

  async function load() {
    const sequence = ++loadSequence
    loading.value = true; error.value = ''
    try {
      const result = await api.get(slug)
      if (!alive || sequence !== loadSequence) return
      draft.value = clone(result.draft)
      savedJson.value = JSON.stringify(result.draft)
      revision.value = result.revision
      publishedRevision.value = result.published_revision ?? null
      selectedId.value = result.draft.document.sections[0]?.id ?? 'page'
      removals.value = []
    } catch (e) { if (alive && sequence === loadSequence) error.value = toErrorMessage(e, 'Failed to load page') }
    finally { if (alive && sequence === loadSequence) loading.value = false }
  }
  function select(id: string) { selectedId.value = id }
  function updateSection(id: string, values: Record<string, unknown>) {
    if (!draft.value) return
    const index = draft.value.document.sections.findIndex(s => s.id === id)
    if (index !== -1) draft.value.document.sections[index] = { ...draft.value.document.sections[index]!, ...values } as PageSection
  }
  function freshId(type: string) {
    let id: string
    do { id = `${type}-${crypto.randomUUID()}` } while (draft.value?.document.sections.some(s => s.id === id) || removals.value.some(item => item.section.id === id))
    return id
  }
  function add(type: SectionTypeDef) {
    if (!draft.value || draft.value.document.sections.length >= 64) return
    const defaults = Object.fromEntries(type.fields.filter(f => f.default !== undefined).map(f => [f.name, clone(f.default)]))
    const section = { ...defaults, type: type.name, id: freshId(type.name), name: type.label,
      css: '', css_enabled: true, script: null, script_enabled: true } as PageSection
    draft.value.document.sections.push(section); select(section.id)
  }
  function duplicate() {
    if (!draft.value || !selected.value || draft.value.document.sections.length >= 64) return
    const source = selected.value
    const copy = { ...clone(source), id: freshId(source.type), name: `${source.name} (copy)` }
    const index = draft.value.document.sections.findIndex(s => s.id === source.id)
    draft.value.document.sections.splice(index + 1, 0, copy); select(copy.id)
  }
  function move(direction: -1 | 1) {
    if (!draft.value || !selected.value) return
    const sections = draft.value.document.sections
    const index = sections.findIndex(s => s.id === selectedId.value)
    const target = index + direction
    if (target < 0 || target >= sections.length) return
    const item = sections.splice(index, 1)[0]!
    sections.splice(target, 0, item)
  }
  function remove() {
    if (!draft.value || !selected.value) return
    const sections = draft.value.document.sections
    const index = sections.findIndex(s => s.id === selectedId.value)
    removals.value.push({ section: clone(sections[index]!), index })
    sections.splice(index, 1); select(sections[Math.min(index, sections.length - 1)]?.id ?? 'page')
  }
  function undoRemove() {
    if (!draft.value || !removed.value || draft.value.document.sections.length >= 64) return
    const { section, index } = removed.value
    draft.value.document.sections.splice(Math.min(index, draft.value.document.sections.length), 0, clone(section))
    select(section.id); removals.value.pop()
  }
  async function persist() {
    if (!draft.value) return false
    const submitted = clone(draft.value)
    const submittedJson = JSON.stringify(submitted)
    const result = await api.save(slug, submitted, revision.value)
    if (!alive) return false
    revision.value = result.revision
    publishedRevision.value = result.published_revision ?? null
    if (JSON.stringify(draft.value) === submittedJson) draft.value = clone(result.draft)
    savedJson.value = JSON.stringify(result.draft)
    return true
  }
  async function saveDraft() {
    if (busy.value) return
    busy.value = 'save'; error.value = ''
    try { await persist() }
    catch (e) { if (alive) error.value = toErrorMessage(e, 'Failed to save draft') }
    finally { if (alive) busy.value = null }
  }
  async function publish() {
    if (busy.value) return
    busy.value = 'publish'; error.value = ''
    try {
      if (!await persist()) return
      if (dirty.value) throw new Error('Draft changed during save. Publish again.')
      const result = await api.publish(slug, revision.value)
      if (!alive) return
      revision.value = result.revision
      publishedRevision.value = result.published_revision ?? null
    } catch (e) { if (alive) error.value = toErrorMessage(e, 'Failed to publish page') }
    finally { if (alive) busy.value = null }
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
      if (alive && sequence === previewSequence) previewError.value = toErrorMessage(e, 'Failed to preview page')
    } finally { if (alive && sequence === previewSequence) previewLoading.value = false }
  }
  function dispose() { alive = false; previewSequence++ }
  return { draft, revision, publishedRevision, selectedId, selected, loading, busy, error, dirty,
    previewUrl, previewError, previewLoading, testingScripts, removed, load, select, updateSection,
    add, duplicate, move, remove, undoRemove, saveDraft, publish, refreshPreview, dispose }
}
