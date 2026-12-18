<!-- Add tag: a search over the tags of every list usable for the file, and Create for someone who can edit one of
     those lists. The menu is a popover in the top layer, so the panel around it cannot clip it. Picking or creating a
     tag calls `onAdd` with the file it was made for; saving it is the caller's job. -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue'
import { searchMediaTagOptions, type EditableList, type MediaTag, type MediaTagOption } from '@/api/media-tags'
import { createTag, getEditorList, type ListKind } from '@/api/tag-lists'
import { useListboxNavigation } from '@/composables/useListboxNavigation'
import { useMediaFileDetailsI18n } from '@/composables/useMediaFileDetailsI18n'
import { listIconClass } from '@/components/tag-lists/list-icons'
import { toErrorMessage } from '@/utils/error'
import { kindDotStyle } from '@/components/media/kind-dot'
import CreateKindStep from '@/components/media/CreateKindStep.vue'

const props = defineProps<{
  filename: string
  /** Lists the caller may add tags to for this file; Create is offered only when there are some. */
  lists: EditableList[]
  /** Tags the file already has, shown as added when their name is typed in full. */
  have?: MediaTag[]
  /** A callback and not an event: a tag created just before the file changes must still reach the file it was made for. */
  onAdd: (tag: MediaTag, filename: string) => void
}>()

const { t } = useMediaFileDetailsI18n()

const SEARCH_DELAY_MS = 250

type Entry = { kind: 'tag'; option: MediaTagOption } | { kind: 'create' }

const rootEl = ref<HTMLElement | null>(null)
const inputEl = ref<HTMLInputElement | null>(null)
const panelEl = ref<HTMLElement | null>(null)
const panelStyle = ref<Record<string, string>>({})

const query = ref('')
const found = ref<MediaTagOption[]>([])
/** The query `found` answers; Enter acts only while it is the query in the field. */
const answered = ref('')
const open = ref(false)
const error = ref('')
/** `list` asks which list; `kind` asks which kind of `pending.list`; null shows the results. */
const step = ref<'list' | 'kind' | null>(null)
const pending = ref<{ list: EditableList; kinds: ListKind[] } | null>(null)
const createName = ref('')
const createFile = ref('')
const busy = ref(false)

/** The menu shows only while it is open and there is something typed. */
const visible = computed(() => open.value && query.value.trim() !== '')
const have = computed(() => props.have ?? [])
/** What the server returns: it leaves the file's own tags out before its row limit. */
const options = computed(() => found.value)
/** Case and spacing do not matter, as in the server's matching. */
const normalised = (text: string) => text.trim().replace(/\s+/g, ' ').toLowerCase()
/** A tag the file has under the name typed in full; the server's answer leaves it out, so Create would only fail. */
const haveMatch = computed(() => have.value.find(t => normalised(t.name) === normalised(query.value)))
const entries = computed<Entry[]>(() => [
  ...options.value.map((option): Entry => ({ kind: 'tag', option })),
  ...(props.lists.length > 0 && query.value.trim() !== '' && !haveMatch.value ? [{ kind: 'create' } as Entry] : []),
])
const { listId, listEl, activeIndex, activeId, optionId, _handleNavigation, _resetNavigation } = useListboxNavigation(
  () => entries.value, entry => entry.kind === 'tag' ? entry.option.name : createName.value,
)

const entryKey = (entry: Entry) => entry.kind === 'tag' ? `tag:${entry.option.tag}` : 'create'
/** The row that is highlighted, so a change of the list (the file's tags changed) keeps the highlight on it. */
let highlightKey: string | null = null
watch(activeIndex, index => {
  const entry = index >= 0 ? entries.value[index] : undefined
  if (entry) highlightKey = entryKey(entry)
}, { flush: 'sync' })
watch(entries, list => {
  if (highlightKey === null) return
  const index = list.findIndex(entry => entryKey(entry) === highlightKey)
  if (index >= 0) activeIndex.value = index
  else highlightKey = null
}, { flush: 'sync' })

let timer: ReturnType<typeof setTimeout> | undefined
let token = 0
let restoringFocus = false

async function search(q: string) {
  const mine = ++token
  try {
    const result = await searchMediaTagOptions(props.filename, q)
    if (mine !== token) return
    found.value = result
    answered.value = q
    // The first match is highlighted; with none, nothing is until an arrow key reaches Create.
    highlightKey = null
    activeIndex.value = options.value.length > 0 ? 0 : -1
  } catch (e: unknown) {
    if (mine !== token) return
    found.value = []
    // Create stays offered, and Enter works on what is highlighted.
    answered.value = q
    highlightKey = null
    error.value = t('mediaTags.searchFailed', { reason: toErrorMessage(e, t('mediaFileDetails.unknownError')) })
  }
}

function handleInput() {
  clearTimeout(timer)
  token++
  highlightKey = null
  open.value = true
  step.value = null
  error.value = ''
  const q = query.value.trim()
  if (q === '') { found.value = []; answered.value = ''; return }
  timer = setTimeout(() => { void search(q) }, SEARCH_DELAY_MS)
}

function handleFocus() {
  if (restoringFocus) return
  const q = query.value.trim()
  if (q === '') return
  open.value = true
  if (answered.value !== q) { clearTimeout(timer); void search(q) }
}

function close() {
  open.value = false
  step.value = null
  pending.value = null
  _resetNavigation()
  highlightKey = null
}

function focusInput() {
  restoringFocus = true
  inputEl.value?.focus()
  restoringFocus = false
}

function reset() {
  clearTimeout(timer)
  token++
  query.value = ''
  found.value = []
  answered.value = ''
  error.value = ''
  close()
}

function pick(option: MediaTagOption) {
  props.onAdd({ id: option.tag, list: option.list, kind: option.kind, name: option.name, hue: option.hue, list_icon: option.list_icon }, props.filename)
  reset()
}

function handleEntry(entry: Entry) {
  if (entry.kind === 'tag') pick(entry.option)
  else handleCreate()
}

function handleKeydown(event: KeyboardEvent) {
  // The input method owns Enter and the arrows while it composes.
  if (event.isComposing || event.keyCode === 229) return
  if (!visible.value) return
  if (step.value === null && _handleNavigation(event, true)) { event.stopPropagation(); return }
  if (event.key === 'Enter' && step.value === null) {
    const entry = entries.value[activeIndex.value]
    if (entry && answered.value === query.value.trim()) { event.preventDefault(); event.stopPropagation(); handleEntry(entry) }
  }
}

/** Escape anywhere in the menu closes only the menu; with nothing shown the key goes on to close the panel. */
function handleEscape(event: KeyboardEvent) {
  if (event.key !== 'Escape' || event.isComposing || !visible.value) return
  event.preventDefault()
  event.stopPropagation()
  close()
  focusInput()
}

function handleFocusOut(event: FocusEvent) {
  if (!rootEl.value?.contains(event.relatedTarget as Node | null)) close()
}

function handleCreate() {
  if (busy.value) return
  createName.value = query.value.trim()
  createFile.value = props.filename
  if (props.lists.length === 1) void chooseList(props.lists[0]!)
  else step.value = 'list'
}

async function chooseList(list: EditableList) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    const kinds = (await getEditorList(list.space ?? null, list.id)).kinds
    if (kinds.length === 0) throw new Error(t('mediaFileDetails.unknownError'))
    if (kinds.length === 1) await create(list, kinds[0]!)
    else { pending.value = { list, kinds }; step.value = 'kind' }
  } catch (e: unknown) {
    error.value = t('mediaTags.createFailed', { reason: toErrorMessage(e, t('mediaFileDetails.unknownError')) })
  } finally { busy.value = false }
}

/** The name and the file are those of the moment Create was chosen, not of the moment the list answers. */
async function create(list: EditableList, kind: ListKind) {
  const name = createName.value
  const filename = createFile.value
  const { id } = await createTag(list.space ?? null, list.id, { name, kind: kind.id })
  props.onAdd({ id, list: list.id, kind: kind.id, name, hue: kind.hue, list_icon: list.icon }, filename)
  reset()
}

async function handleKind(kind: ListKind) {
  if (busy.value || !pending.value) return
  busy.value = true
  try { await create(pending.value.list, kind) }
  catch (e: unknown) { error.value = t('mediaTags.createFailed', { reason: toErrorMessage(e, t('mediaFileDetails.unknownError')) }) }
  finally { busy.value = false }
}

/** Places the popover under the field, or above it when the room below is short. */
function position() {
  const rect = inputEl.value?.getBoundingClientRect()
  if (!rect) return
  const below = window.innerHeight - rect.bottom - 8
  const above = rect.top - 8
  const placeAbove = below < 160 && above > below
  const style = {
    left: `${rect.left}px`,
    width: `${rect.width}px`,
    maxHeight: `${Math.max(120, Math.min(256, placeAbove ? above : below))}px`,
    ...(placeAbove ? { bottom: `${window.innerHeight - rect.top + 4}px` } : { top: `${rect.bottom + 4}px` }),
  }
  if (JSON.stringify(style) !== JSON.stringify(panelStyle.value)) panelStyle.value = style
}

/** Keeps the popover under the field while chips above it move the field. */
let frame = 0
function follow() {
  position()
  frame = requestAnimationFrame(follow)
}
function stopFollowing() {
  if (frame) cancelAnimationFrame(frame)
  frame = 0
}

watch(panelEl, el => {
  stopFollowing()
  if (!el) return
  position()
  el.showPopover?.()
  frame = requestAnimationFrame(follow)
})
// The first choice of a step takes focus, so the keys work in it.
watch(step, async value => {
  if (value === null) return
  await nextTick()
  panelEl.value?.querySelector<HTMLElement>('button:not(:disabled)')?.focus()
})
onBeforeUnmount(() => {
  clearTimeout(timer)
  stopFollowing()
})

const createLabel = computed(() => props.lists.length === 1
  ? t('mediaTags.createInList', { name: query.value.trim(), list: props.lists[0]!.name })
  : t('mediaTags.createIn', { name: query.value.trim() }))
</script>

<template>
  <div ref="rootEl" class="relative" @focusout="handleFocusOut" @keydown="handleEscape">
    <input
      ref="inputEl" v-model="query" type="text" data-testid="add-tag-input" class="input-base text-xs"
      role="combobox" aria-autocomplete="list" autocomplete="off"
      :aria-expanded="visible" :aria-controls="listId" :aria-activedescendant="step === null ? activeId : undefined"
      :placeholder="t('mediaTags.addTag')" :aria-label="t('mediaTags.addTag')"
      @input="handleInput" @focus="handleFocus" @keydown="handleKeydown"
    >
    <div v-if="error" data-testid="add-tag-error" class="mt-1.5 px-2.5 py-1.5 rounded-md text-xs bg-admin-danger-soft text-admin-danger-text">{{ error }}</div>
    <div v-if="visible" ref="panelEl" popover="manual" class="tag-menu" :style="panelStyle" @mousedown.prevent>
      <template v-if="step === 'kind' && pending">
        <CreateKindStep :kinds="pending.kinds" :busy="busy" @pick="handleKind" />
      </template>
      <template v-else-if="step === 'list'">
        <div data-testid="create-step-prompt" class="px-2.5 py-1 text-[11px] font-semibold text-admin-muted">{{ t('mediaTags.createInPrompt') }}</div>
        <button
          v-for="list in lists" :key="list.id" type="button" :data-testid="`create-list-${list.id}`" :disabled="busy"
          class="flex w-full items-center gap-2 px-2.5 py-1.5 border-0 bg-transparent text-left text-xs text-admin-fg cursor-pointer hover:bg-admin-accent-soft disabled:opacity-60 disabled:cursor-default"
          @click="chooseList(list)"
        >
          <span :class="listIconClass(list.icon)" aria-hidden="true" />
          {{ list.name }}
        </button>
      </template>
      <div v-else :id="listId" ref="listEl" role="listbox" :aria-label="t('mediaTags.addTag')">
        <div v-if="haveMatch" data-testid="tag-have" role="option" aria-disabled="true" class="flex items-center gap-2 px-2.5 py-1.5 text-xs text-admin-muted cursor-default">
          <span class="kind-dot" :style="kindDotStyle(haveMatch.hue)" aria-hidden="true" />
          <span class="truncate">{{ haveMatch.name }}</span>
          <span class="ml-auto shrink-0">{{ t('mediaTags.added') }}</span>
        </div>
        <div
          v-for="(entry, index) in entries" :id="optionId(index)" :key="entry.kind === 'tag' ? entry.option.tag : 'create'" role="option"
          :data-testid="entry.kind === 'tag' ? 'tag-option' : 'create-tag'" :aria-selected="index === activeIndex"
          class="flex items-center gap-2 px-2.5 py-1.5 text-xs text-admin-fg cursor-pointer"
          :class="[index === activeIndex ? 'bg-admin-accent-soft' : '', entry.kind === 'create' ? 'border-t border-admin-border mt-1 pt-2' : '']"
          @mousemove="activeIndex = index" @click="handleEntry(entry)"
        >
          <template v-if="entry.kind === 'tag'">
            <span class="kind-dot" :style="kindDotStyle(entry.option.hue)" data-testid="tag-option-dot" aria-hidden="true" />
            <span class="truncate">{{ entry.option.alias ? `${entry.option.name} (${entry.option.alias})` : entry.option.name }}</span>
            <span class="ml-auto flex items-center gap-1 shrink-0 text-admin-muted">
              <span :class="listIconClass(entry.option.list_icon)" aria-hidden="true" />{{ entry.option.list_name }}
            </span>
          </template>
          <template v-else>
            <span class="i-carbon-add" aria-hidden="true" />
            {{ createLabel }}
            <span v-if="lists.length > 1" class="ml-auto text-admin-muted">{{ t('mediaTags.listCount', { count: lists.length }) }}</span>
          </template>
        </div>
        <div v-if="options.length === 0 && !haveMatch && lists.length === 0 && !error && answered === query.trim()" class="px-2.5 py-1.5 text-xs text-admin-muted">{{ t('mediaTags.noMatches') }}</div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.tag-menu { position: fixed; inset: auto; margin: 0; padding: 4px 0; overflow-y: auto; border: 1px solid var(--admin-border); border-radius: 6px; background: var(--admin-surface); color: var(--admin-fg); box-shadow: 0 8px 28px #0003; }
</style>
