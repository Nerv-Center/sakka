<script setup lang="ts">
import { ref, computed, nextTick, onMounted, onBeforeUnmount, toRef } from 'vue'
import { useI18n } from 'vue-i18n'
import { useListboxNavigation } from '@/composables/useListboxNavigation'
import { useSpaceNotesCache } from '@/composables/useSpaceNotesCache'
import EmptyState from '@/components/ui/EmptyState.vue'

const props = withDefaults(defineProps<{
  spaceSlug:       string
  currentSlug:     string
  currentCategory: string
  parentCategory:  string | null
  parentSlug:      string | null
  /** Only the search field and the list, open on mount with the search focused; the first option clears the parent. Escape emits `close`. */
  listOnly?:       boolean
  /** Name and placeholder of the search field. */
  searchLabel?:    string
  /** Shown when no post matches the search. */
  emptyLabel?:     string
  /** The list-only option that clears the parent. */
  noneLabel?:      string
  disabled?:       boolean
}>(), { listOnly: false })

const emit = defineEmits<{
  'update:parent': [v: { category: string | null; slug: string | null }]
  close: []
}>()

const { t } = useI18n()
const searchText = computed(() => props.searchLabel ?? t('editor.settingsTab.identity.searchParents'))
const emptyText = computed(() => props.emptyLabel ?? t('editor.settingsTab.identity.noParentCandidates'))
/** A parent written without its category is in this post's own category. */
const parentKey = computed(() => props.parentSlug ? `${props.parentCategory ?? props.currentCategory}/${props.parentSlug}` : null)
const spaceSlugRef = toRef(props, 'spaceSlug')
const cache = useSpaceNotesCache(spaceSlugRef)

const dropdownOpen = ref(false)
const search = ref('')
const rootEl = ref<HTMLElement | null>(null)
const searchEl = ref<HTMLInputElement | null>(null)
const triggerEl = ref<HTMLButtonElement | null>(null)

/** Collect this post's descendants to exclude from the picker — selecting a
 *  descendant as parent would create a cycle. */
const descendantKeys = computed(() => {
  const keys = new Set<string>()
  function walk(cat: string, sl: string, depth: number) {
    if (depth > 32) return  // defensive
    const kids = cache.notes.value.filter(
      n => n.parent_category === cat && n.parent_slug === sl,
    )
    for (const k of kids) {
      const key = `${k.category_slug}/${k.slug}`
      if (keys.has(key)) continue  // cycle defense
      keys.add(key)
      walk(k.category_slug, k.slug, depth + 1)
    }
  }
  walk(props.currentCategory, props.currentSlug, 0)
  return keys
})

const candidates = computed(() => {
  const selfKey = `${props.currentCategory}/${props.currentSlug}`
  const q = search.value.trim().toLowerCase()
  return cache.notes.value.filter(n => {
    const key = `${n.category_slug}/${n.slug}`
    if (key === selfKey) return false
    if (descendantKeys.value.has(key)) return false
    if (!q) return true
    return n.title.toLowerCase().includes(q) || n.slug.toLowerCase().includes(q)
  })
})

/** The listed options: in list-only mode a first option that clears the parent, then the candidates. */
type Entry = { key: string; title: string; category: string | null; slug: string | null }
const entries = computed<Entry[]>(() => [
  ...(props.listOnly ? [{ key: '', title: props.noneLabel ?? t('editor.settingsTab.identity.noParent'), category: null, slug: null }] : []),
  ...candidates.value.map(n => ({ key: `${n.category_slug}/${n.slug}`, title: n.title, category: n.category_slug, slug: n.slug })),
])
const isChosen = (entry: Entry) => entry.slug === null ? !parentKey.value : entry.key === parentKey.value

const { listId, listEl, activeIndex, activeId, optionId, _handleNavigation, _resetNavigation } = useListboxNavigation(() => entries.value, p => p.title)

function _closeDropdown(restoreFocus = false) {
  if (props.listOnly) { emit('close'); return }
  dropdownOpen.value = false
  _resetNavigation()
  if (restoreFocus) nextTick(() => triggerEl.value?.focus())
}

function _handleFocusOut(event: FocusEvent) {
  if (props.listOnly) return
  if (!rootEl.value?.contains(event.relatedTarget as Node | null)) _closeDropdown()
}

function _handleKey(event: KeyboardEvent) {
  if (event.isComposing) return
  if (_handleNavigation(event, true)) return
  if (event.key === 'Enter') {
    event.preventDefault()
    const parent = entries.value[activeIndex.value]
    if (parent) selectParent(parent.category, parent.slug)
  } else if (event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    _closeDropdown(true)
  }
}

const currentParentPost = computed(() => {
  if (!props.parentSlug || !props.parentCategory) return null
  return cache.notes.value.find(
    n => n.category_slug === props.parentCategory && n.slug === props.parentSlug,
  ) ?? null
})

async function toggleDropdown() {
  if (dropdownOpen.value) {
    _closeDropdown()
    return
  }
  dropdownOpen.value = true
  search.value = ''
  await nextTick()
  searchEl.value?.focus()
}

function selectParent(category: string | null, slug: string | null) {
  emit('update:parent', { category, slug })
  if (!props.listOnly) _closeDropdown(true)
}

function clearParent() {
  emit('update:parent', { category: null, slug: null })
  nextTick(() => triggerEl.value?.focus())
}

function handleClickOutside(e: MouseEvent) {
  if (!dropdownOpen.value || props.listOnly) return
  if (rootEl.value && !rootEl.value.contains(e.target as Node)) {
    _closeDropdown()
  }
}

onMounted(() => {
  document.addEventListener('mousedown', handleClickOutside)
  if (props.listOnly) void toggleDropdown()
})

onBeforeUnmount(() => {
  document.removeEventListener('mousedown', handleClickOutside)
})
</script>

<template>
  <div ref="rootEl" class="parent-picker" :class="{ 'list-only': listOnly }" @focusout="_handleFocusOut">
    <template v-if="listOnly"></template>
    <template v-else-if="parentSlug && currentParentPost">
      <span data-testid="parent-picker-chip" class="chip">
        {{ currentParentPost.title }}
        <button
          type="button"
          data-testid="parent-picker-clear"
          :disabled="disabled"
          class="chip-clear"
          :aria-label="t('editor.settingsTab.identity.clearParent')"
          @click="clearParent"
        >×</button>
      </span>
      <button
        ref="triggerEl" type="button"
        aria-haspopup="listbox" :aria-expanded="dropdownOpen" :aria-controls="dropdownOpen ? listId : undefined"
        @keydown.down.prevent="toggleDropdown"
        data-testid="parent-picker-trigger"
        :disabled="disabled"
        class="change-link"
        @click="toggleDropdown"
      >{{ t('editor.settingsTab.identity.changeParent') }}</button>
    </template>
    <template v-else>
      <span data-testid="parent-picker-empty" class="empty-placeholder">
        {{ t('editor.settingsTab.identity.noParent') }}
      </span>
      <button
        ref="triggerEl" type="button"
        aria-haspopup="listbox" :aria-expanded="dropdownOpen" :aria-controls="dropdownOpen ? listId : undefined"
        @keydown.down.prevent="toggleDropdown"
        data-testid="parent-picker-trigger"
        :disabled="disabled"
        class="empty-trigger"
        @click="toggleDropdown"
      >{{ t('editor.settingsTab.identity.changeParent') }}</button>
    </template>

    <div v-if="dropdownOpen" data-testid="parent-picker-dropdown" class="dropdown">
      <input
        ref="searchEl"
        v-model="search" role="combobox" aria-autocomplete="list" autocomplete="off"
        :aria-label="searchText"
        :aria-expanded="dropdownOpen" :aria-controls="listId" :aria-activedescendant="activeId"
        :placeholder="searchText"
        class="search-input"
        @keydown="_handleKey"
      />
      <ul ref="listEl" :id="listId" class="options" role="listbox" :aria-label="searchText">
        <li
          v-for="(opt, index) in entries"
          :id="optionId(index)" role="option" :aria-selected="isChosen(opt)"
          :class="{ highlighted: index === activeIndex }"
          @mousemove="activeIndex = index"
          @mousedown.prevent
          :key="opt.key"
          :data-testid="`parent-picker-option-${opt.slug ?? 'none'}`"
          class="option"
          @click="selectParent(opt.category, opt.slug)"
        >
          <span class="option-title">{{ opt.title }}</span>
          <span v-if="opt.slug" class="option-path">{{ opt.category }} / {{ opt.slug }}</span>
        </li>
      </ul>
      <EmptyState v-if="candidates.length === 0" compact data-testid="parent-option-empty" role="status">{{ emptyText }}</EmptyState>
    </div>
  </div>
</template>

<style scoped>
.option.highlighted { background: var(--admin-accent-soft); outline: 1px solid var(--admin-accent); outline-offset: -1px; }
.parent-picker { display: flex; align-items: center; gap: 8px; position: relative; flex-wrap: wrap; }
.chip {
  display: inline-flex; align-items: center; gap: 6px;
  padding: 2px 10px;
  background: var(--admin-accent-soft); color: var(--admin-accent-text);
  border-radius: 12px; font-size: 12px;
}
.chip-clear {
  background: transparent; border: none; cursor: pointer;
  color: var(--admin-muted); padding: 0 2px; font-size: 14px; line-height: 1;
}
.chip-clear:disabled, .empty-trigger:disabled, .change-link:disabled { opacity: .5; cursor: default; }
.chip-clear:hover:not(:disabled) { color: var(--admin-danger-text); }
.empty-placeholder {
  font-size: 12px; color: var(--admin-muted); font-style: italic;
}
.empty-trigger {
  background: transparent; border: 1px dashed var(--admin-border);
  border-radius: 4px; padding: 4px 8px; font-size: 12px;
  color: var(--admin-muted); cursor: pointer;
}
.empty-trigger:hover:not(:disabled) { color: var(--admin-accent); border-color: var(--admin-accent); }
.change-link {
  background: transparent; border: none; cursor: pointer;
  color: var(--admin-accent); font-size: 11px; padding: 0;
}
.dropdown {
  position: absolute; top: 100%; left: 0; right: 0; z-index: 10;
  background: var(--admin-surface); border: 1px solid var(--admin-border);
  border-radius: 4px; padding: 6px; box-shadow: 0 4px 12px rgba(0,0,0,0.08);
  margin-top: 4px;
}
.list-only .dropdown { position: static; flex: 1 1 100%; margin-top: 0; box-shadow: none; }
@media (max-width: 700px) { .list-only .option, .list-only .search-input { min-height: 44px; box-sizing: border-box; } .list-only .option { justify-content: center; } }
.search-input {
  width: 100%; padding: 4px 8px; font-size: 13px;
  border: 1px solid var(--admin-border); border-radius: 3px;
  background: var(--admin-bg);
}
.options { list-style: none; padding: 0; margin: 4px 0 0; max-height: 260px; overflow-y: auto; }
.option { padding: 4px 8px; cursor: pointer; display: flex; flex-direction: column; }
.option:hover { background: var(--admin-accent-soft); }
.option-title { font-size: 13px; color: var(--admin-fg); }
.option-path { font-size: 10.5px; color: var(--admin-muted); font-family: ui-monospace, monospace; }
</style>
