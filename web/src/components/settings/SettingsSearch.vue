<script setup lang="ts">
/**
 * Manifest-driven settings search: filters a flat index of settings
 * entries by label / description / keywords / section, with keyboard
 * navigation (ArrowUp/Down, Enter, Escape) mirroring the proven UX from
 * EditorSettingsDialog's search box (web/src/components/editor/EditorSettingsDialog.vue).
 *
 * Dependency-light by design: no i18n (t()) calls in here — every visible
 * string comes from the caller via props or index entries, so the same
 * component works for the admin hub, editor settings, and profile
 * searches regardless of locale. Navigation is the caller's job too: this
 * component only emits `jump`, it never touches the router or the DOM
 * outside itself.
 */
import { computed, ref, watch } from 'vue'

export interface SettingsSearchEntry {
  /** Matches a `data-setting-id` in the content pane, for scroll-to + highlight. */
  id: string
  /** The rail section that hosts this setting. */
  sectionId: string
  /** Human-readable section name for display and search matching; falls back to `sectionId` when omitted. */
  sectionLabel?: string
  label: string
  description?: string
  /** Extra search terms not visible in the label/description. */
  keywords?: string[]
  /** Short value-shape hint shown on the result row, e.g. "10–24 px" / "on / off" / "choice". */
  typeChip?: string
  /** When set, the page's jump handler navigates here instead of scrolling — for settings whose control lives outside the shell. */
  route?: string
}

const props = defineProps<{
  index: SettingsSearchEntry[]
  placeholder?: string
  /** Text for the idle-state keyboard-shortcut chip, e.g. "Ctrl K". Omit while no global shortcut is wired — the chip must never advertise a keybinding that doesn't actually work. */
  shortcutHint?: string
}>()

const emit = defineEmits<{ jump: [entry: SettingsSearchEntry]; 'query-change': [query: string] }>()

const MAX_RESULTS = 12

const query = ref('')
const inputRef = ref<HTMLInputElement | null>(null)

/** Imperative focus target for SettingsShell's '/' hotkey — the shell sits
 *  on the other side of the component boundary from this component's own
 *  <input>, so it calls this instead of reaching into internals. Every
 *  other interaction stays event-driven (`jump` / `query-change`). */
defineExpose({
  focus: () => inputRef.value?.focus(),
})

// Live query text, for callers that need to drive their own content-pane
// filtering in step with what's typed (e.g. EditorSettingsPage.vue mirrors
// this into a provided 'settingsSearchContext' so AppearanceSettings.vue's
// rows filter as-you-type, same as when it filtered against
// EditorSettingsDialog's in-dialog search box). Purely additive — existing
// consumers that only listen for `jump` are unaffected.
watch(query, (q) => emit('query-change', q))

const results = computed<SettingsSearchEntry[]>(() => {
  const q = query.value.trim().toLowerCase()
  if (!q) return []
  return props.index
    .filter((entry) => {
      const haystack = [entry.label, entry.description ?? '', ...(entry.keywords ?? []), entry.sectionLabel ?? entry.sectionId]
        .join(' ')
        .toLowerCase()
      return haystack.includes(q)
    })
    .slice(0, MAX_RESULTS)
})

// Precomputes the <mark>-highlight split for each visible result so the
// template just reads data instead of re-running the match on every access.
interface DisplayHit {
  entry: SettingsSearchEntry
  before: string
  match: string | null
  after: string
}
const displayResults = computed<DisplayHit[]>(() => {
  const q = query.value.trim()
  return results.value.map((entry) => {
    const idx = q ? entry.label.toLowerCase().indexOf(q.toLowerCase()) : -1
    if (idx === -1) return { entry, before: entry.label, match: null, after: '' }
    return {
      entry,
      before: entry.label.slice(0, idx),
      match: entry.label.slice(idx, idx + q.length),
      after: entry.label.slice(idx + q.length),
    }
  })
})

const highlightedIdx = ref(0)
watch(results, () => { highlightedIdx.value = 0 })

function selectResult(entry: SettingsSearchEntry) {
  emit('jump', entry)
  query.value = ''
}

function onKeydown(event: KeyboardEvent) {
  if (!results.value.length) return
  switch (event.key) {
    case 'ArrowDown':
      event.preventDefault()
      highlightedIdx.value = Math.min(highlightedIdx.value + 1, results.value.length - 1)
      break
    case 'ArrowUp':
      event.preventDefault()
      highlightedIdx.value = Math.max(highlightedIdx.value - 1, 0)
      break
    case 'Enter':
      event.preventDefault()
      selectResult(results.value[highlightedIdx.value]!)
      break
  }
}
</script>

<template>
  <div class="relative">
    <div
      class="shell-search flex items-center gap-2 mx-[6px] mb-2.5 py-[7px] px-2.5 rounded-[7px] text-[13px]
             bg-[#ffffff0f] text-[#cdd6f4bf] transition-colors
             focus-within:bg-[#ffffff1a] focus-within:text-white
             focus-within:ring-[1.5px] focus-within:ring-admin-accent"
    >
      <span class="i-carbon-search text-xs opacity-70 shrink-0"></span>
      <input
        ref="inputRef"
        v-model="query"
        type="search"
        data-testid="settings-search-input"
        class="flex-1 min-w-0 bg-transparent border-none outline-none text-[13px] text-inherit placeholder:text-current placeholder:opacity-70"
        :placeholder="placeholder"
        :aria-label="placeholder"
        role="combobox"
        aria-autocomplete="list"
        :aria-expanded="query.trim() !== '' && displayResults.length > 0"
        aria-controls="settings-search-listbox"
        :aria-activedescendant="results.length ? `search-hit-${results[highlightedIdx]!.id}` : undefined"
        @keydown.escape="query = ''"
        @keydown="onKeydown"
      >
      <span
        v-if="shortcutHint"
        data-testid="settings-search-shortcut-hint"
        class="ml-auto shrink-0 text-[10px] py-[1px] px-1.5 rounded shadow-[inset_0_0_0_1px_#cdd6f440]"
      >{{ shortcutHint }}</span>
    </div>

    <div
      v-if="query.trim() && displayResults.length"
      id="settings-search-listbox"
      role="listbox"
      class="search-pop absolute top-[40px] left-[6px] right-[6px] z-10 overflow-hidden
             bg-admin-surface text-admin-fg border border-admin-border rounded-[9px]
             shadow-[0_12px_32px_rgba(0,0,0,0.35)]"
    >
      <div class="flex justify-end px-3 pt-[7px]">
        <span
          data-testid="settings-search-esc-hint"
          class="text-[10px] text-admin-muted py-[1px] px-1.5 rounded shadow-[inset_0_0_0_1px_var(--admin-border)]"
        >esc</span>
      </div>

      <slot name="results-header" :count="results.length" :query="query" />

      <button
        v-for="(hit, idx) in displayResults"
        :id="`search-hit-${hit.entry.id}`"
        :key="hit.entry.id"
        type="button"
        role="option"
        :aria-selected="idx === highlightedIdx"
        :data-testid="`search-hit-${hit.entry.id}`"
        class="hit flex items-baseline gap-2.5 w-full text-left py-[9px] px-3 text-[13px] cursor-pointer"
        :class="idx === highlightedIdx ? 'on bg-admin-accent-soft' : 'hover:bg-admin-accent-soft'"
        @mouseenter="highlightedIdx = idx"
        @click="selectResult(hit.entry)"
      >
        <span class="truncate">{{ hit.before }}<mark v-if="hit.match" class="bg-transparent text-admin-accent font-semibold">{{ hit.match }}</mark>{{ hit.after }}</span>
        <span class="path text-admin-muted text-[11.5px] shrink-0">{{ hit.entry.sectionLabel ?? hit.entry.sectionId }}</span>
        <span
          v-if="hit.entry.typeChip"
          class="ty ml-auto text-[10px] text-admin-muted py-[1px] px-1.5 rounded shadow-[inset_0_0_0_1px_var(--admin-border)] shrink-0"
        >{{ hit.entry.typeChip }}</span>
      </button>
    </div>
  </div>
</template>
