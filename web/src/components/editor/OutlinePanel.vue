<script setup lang="ts">
import { computed, watch, nextTick, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { deriveOutline, type OutlineItem } from '@/editor/outlineDerivation'

const props = defineProps<{ body: string; cursorLine: number; side?: 'left' | 'right' }>()
const emit = defineEmits<{ 'jump-to-line': [line: number] }>()
const { t } = useI18n()

const items = computed(() => deriveOutline(props.body))

const activeIdx = computed(() => {
  let active = -1
  for (let i = 0; i < items.value.length; i++) {
    if (items.value[i]!.line <= props.cursorLine) active = i
    else break
  }
  return active
})

// Reference to the active item itself (rather than an index) so the
// active marker travels with the item when the list is filtered.
const activeItem = computed<OutlineItem | null>(
  () => activeIdx.value >= 0 ? items.value[activeIdx.value]! : null,
)

// Set of ancestor items (by reference, for the same reason). Walks
// backwards from the active item, picking up each strictly-shallower
// heading until a level-1 is found.
const activePathItems = computed(() => {
  const set = new Set<OutlineItem>()
  const idx = activeIdx.value
  if (idx < 0) return set
  let minLevel = items.value[idx]!.level
  for (let i = idx - 1; i >= 0; i--) {
    if (items.value[i]!.level < minLevel) {
      set.add(items.value[i]!)
      minLevel = items.value[i]!.level
      if (minLevel === 1) break
    }
  }
  return set
})

// Search / filter. Case-insensitive substring match on the heading text.
const query = ref('')
const filteredItems = computed(() => {
  const q = query.value.trim().toLowerCase()
  if (!q) return items.value
  return items.value.filter(item => item.text.toLowerCase().includes(q))
})

// Collapse/expand. Set of line numbers for parent headings that are
// currently collapsed; their deeper-level descendants are hidden from
// visibleItems. Ephemeral (per-mount) — pageloads start fully expanded.
const collapsedLines = ref<Set<number>>(new Set())

function toggleCollapse(line: number) {
  const next = new Set(collapsedLines.value)
  if (next.has(line)) next.delete(line)
  else next.add(line)
  collapsedLines.value = next
}

// A heading "has children" if it's immediately followed by a strictly
// deeper-level heading (before any sibling-or-shallower). Computed
// against the unfiltered list so chevrons stay stable regardless of
// search state.
const hasChildren = computed<Set<number>>(() => {
  const set = new Set<number>()
  for (let i = 0; i < items.value.length; i++) {
    const next = items.value[i + 1]
    if (next && next.level > items.value[i]!.level) {
      set.add(items.value[i]!.line)
    }
  }
  return set
})

// Final render list. When a query is active, collapse is ignored —
// search results take precedence over manual fold state. Without a
// query, walk filteredItems and skip any item whose ancestor is
// collapsed.
const visibleItems = computed(() => {
  if (query.value.trim()) return filteredItems.value
  const result: OutlineItem[] = []
  let skipBelowLevel = 0
  for (const item of filteredItems.value) {
    if (skipBelowLevel > 0 && item.level > skipBelowLevel) continue
    skipBelowLevel = 0
    result.push(item)
    if (collapsedLines.value.has(item.line) && hasChildren.value.has(item.line)) {
      skipBelowLevel = item.level
    }
  }
  return result
})

const listEl = ref<HTMLElement | null>(null)

// Roving-tabindex focus state for keyboard navigation. -1 means no
// tree item currently holds focus (focus is on search, the editor,
// or outside the panel entirely).
const focusedIdx = ref(-1)
const itemEls = ref<(HTMLElement | null)[]>([])

function focusItem(idx: number) {
  const visible = visibleItems.value
  if (idx < 0 || idx >= visible.length) return
  focusedIdx.value = idx
  // Wait a tick so the [tabindex] attribute is up-to-date before focus().
  nextTick(() => itemEls.value[idx]?.focus())
}

function onTreeKeydown(e: KeyboardEvent) {
  const visible = visibleItems.value
  if (visible.length === 0) return
  const i = focusedIdx.value
  const item = i >= 0 ? visible[i] : null

  switch (e.key) {
    case 'ArrowDown':
      e.preventDefault()
      focusItem(Math.min(i + 1, visible.length - 1))
      break
    case 'ArrowUp':
      e.preventDefault()
      focusItem(Math.max(i - 1, 0))
      break
    case 'Home':
      e.preventDefault()
      focusItem(0)
      break
    case 'End':
      e.preventDefault()
      focusItem(visible.length - 1)
      break
    case 'Enter':
      // Browser default would already activate the button — but we
      // intercept so behavior is identical whether the cursor moved via
      // arrows (no click) or was clicked.
      if (item) {
        e.preventDefault()
        emit('jump-to-line', item.line)
      }
      break
    case 'Escape':
      e.preventDefault()
      ;(itemEls.value[i] ?? null)?.blur()
      focusedIdx.value = -1
      break
    case 'ArrowLeft':
      if (item && hasChildren.value.has(item.line) && !collapsedLines.value.has(item.line)) {
        e.preventDefault()
        toggleCollapse(item.line)
      }
      break
    case 'ArrowRight':
      if (item && hasChildren.value.has(item.line) && collapsedLines.value.has(item.line)) {
        e.preventDefault()
        toggleCollapse(item.line)
      }
      break
  }
}

// When the visible list changes (filter or collapse), the focused index
// may now point past the end or to a different item. Clamp it.
watch(visibleItems, (next) => {
  if (focusedIdx.value >= next.length) focusedIdx.value = next.length - 1
})

// Auto-scroll the active item into view when it changes
watch(activeIdx, async () => {
  await nextTick()
  if (!listEl.value) return
  const activeBtn = listEl.value.querySelector('.item.active') as HTMLElement | null
  if (activeBtn) {
    const containerRect = listEl.value.getBoundingClientRect()
    const btnRect = activeBtn.getBoundingClientRect()
    if (btnRect.top < containerRect.top || btnRect.bottom > containerRect.bottom) {
      activeBtn.scrollIntoView({ block: 'nearest', behavior: 'smooth' })
    }
  }
})
</script>

<template>
  <aside class="outline-panel" :class="`side-${side ?? 'right'}`">
    <header class="header">
      <span class="title">{{ t('editor.outlinePanel.title') }}</span>
      <span v-if="items.length > 0" class="count">
        ({{ query ? `${filteredItems.length}/${items.length}` : items.length }})
      </span>
    </header>
    <div v-if="items.length > 0" class="search">
      <span class="i-carbon-search search-icon" aria-hidden="true"></span>
      <input
        v-model="query"
        type="search"
        class="search-input"
        :placeholder="t('editor.outlinePanel.searchPlaceholder')"
        :aria-label="t('editor.outlinePanel.searchPlaceholder')"
        @keydown.escape="query = ''"
      />
      <button
        v-if="query"
        type="button"
        class="search-clear"
        :aria-label="t('editor.outlinePanel.searchClear')"
        @click="query = ''"
      >
        <span class="i-carbon-close" aria-hidden="true"></span>
      </button>
    </div>
    <div ref="listEl" class="items" role="tree" :aria-label="t('editor.outlinePanel.title')" @keydown="onTreeKeydown">
      <div v-if="items.length === 0" class="empty">
        <p class="empty-title">{{ t('editor.outlinePanel.emptyTitle') }}</p>
        <p class="empty-hint">
          {{ t('editor.outlinePanel.emptyHintBefore') }}
          <code class="empty-code">= {{ t('editor.outlinePanel.emptyHintExample') }}</code>
          {{ t('editor.outlinePanel.emptyHintAfter') }}
        </p>
      </div>
      <div v-else-if="filteredItems.length === 0" class="empty">
        <p class="empty-title">{{ t('editor.outlinePanel.noMatches') }}</p>
        <p class="empty-hint">{{ t('editor.outlinePanel.noMatchesHint', { query }) }}</p>
      </div>
      <button
        v-for="(item, idx) in visibleItems"
        :key="`${item.line}-${item.text}`"
        :data-testid="`outline-item-${idx}`"
        :ref="(el) => itemEls[idx] = (el as HTMLElement | null)"
        role="treeitem"
        :aria-level="item.level"
        :aria-selected="item === activeItem"
        :aria-expanded="hasChildren.has(item.line) ? !collapsedLines.has(item.line) : undefined"
        :tabindex="focusedIdx === idx || (focusedIdx === -1 && idx === 0) ? 0 : -1"
        class="item"
        :class="[
          `level-${item.level}`,
          { active: item === activeItem, 'in-path': activePathItems.has(item) },
        ]"
        :title="item.text"
        @click="emit('jump-to-line', item.line)"
        @focus="focusedIdx = idx"
      ><span
          v-if="hasChildren.has(item.line)"
          class="item-chevron"
          :class="{ collapsed: collapsedLines.has(item.line) }"
          :aria-label="collapsedLines.has(item.line) ? t('editor.outlinePanel.expand') : t('editor.outlinePanel.collapse')"
          @click.stop="toggleCollapse(item.line)"
        >
          <span class="i-carbon-chevron-down" aria-hidden="true"></span>
        </span><span
          v-else
          class="item-chevron-spacer"
          aria-hidden="true"
        ></span><span class="item-text">{{ item.text }}</span></button>
    </div>
  </aside>
</template>

<style scoped>
.outline-panel {
  width: 220px;
  height: 100%;
  background: var(--admin-surface);
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
  /* Explicit UI sans stack — `ui-sans-serif` alone can resolve to a
     blocky system font on Windows. */
  font-family: 'Inter', system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif;
  min-width: 0;
}
.outline-panel.side-right { border-left: 1px solid var(--admin-border); }
.outline-panel.side-left  { border-right: 1px solid var(--admin-border); }

/* Header — quiet monospace label matching the rest of the admin chrome
   (group-label pattern). The count tones down further. */
.header {
  padding: 14px 14px 8px;
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 0.14em;
  text-transform: uppercase;
  color: var(--admin-muted);
  display: flex;
  align-items: baseline;
  gap: 6px;
  border-bottom: 1px solid var(--admin-border);
}
.header .title { color: var(--admin-muted); }
.header .count { color: var(--admin-muted); font-weight: 400; opacity: 0.6; }

/* Search / filter input. Type to live-filter the headings; Esc clears. */
.search {
  position: relative;
  padding: 4px 10px 8px;
  border-bottom: 1px solid var(--admin-border);
}
.search-icon {
  position: absolute;
  left: 18px;
  top: 50%;
  transform: translateY(-50%);
  font-size: 11px;
  color: var(--admin-muted);
  pointer-events: none;
}
.search-input {
  width: 100%;
  padding: 4px 22px 4px 22px;
  border: 1px solid var(--admin-border);
  border-radius: 3px;
  background: var(--admin-bg);
  color: var(--admin-fg);
  font-family: inherit;
  font-size: 11px;
  outline: none;
  transition: border-color 0.1s;
}
.search-input::placeholder { color: var(--admin-muted); opacity: 0.7; }
.search-input:focus-visible { border-color: var(--admin-accent); }
.search-input::-webkit-search-cancel-button { display: none; }
.search-clear {
  position: absolute;
  right: 14px;
  top: 50%;
  transform: translateY(-50%);
  background: transparent;
  border: none;
  color: var(--admin-muted);
  padding: 2px;
  cursor: pointer;
  display: flex;
  align-items: center;
  border-radius: 2px;
}
.search-clear:hover { color: var(--admin-fg); background: var(--admin-accent-soft); }
.search-clear .i-carbon-close { font-size: 11px; }

.items {
  flex: 1;
  overflow-y: auto;
  padding: 4px 0 10px;
}

.empty {
  padding: 22px 16px;
  color: var(--admin-muted);
  line-height: 1.5;
  display: flex;
  flex-direction: column;
  gap: 10px;
  align-items: stretch;
}
.empty-title {
  margin: 0;
  font-size: 12px;
  font-weight: 500;
  color: var(--admin-fg);
  text-align: center;
}
.empty-hint {
  margin: 0;
  font-size: 11px;
  text-align: center;
}
.empty-code {
  display: inline-block;
  background: var(--admin-accent-soft);
  color: var(--admin-accent);
  padding: 1px 6px;
  border-radius: 3px;
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 10.5px;
  white-space: nowrap;
}

/* Item — truncates on overflow so long headings don't wrap and bloat
   the row; full text shown via native title tooltip. */
.item {
  display: flex;
  align-items: center;
  width: 100%;
  text-align: left;
  background: transparent;
  border: none;
  border-left: 2px solid transparent;
  padding: 5px 14px;
  font-family: inherit;
  font-size: 12px;
  line-height: 1.4;
  color: var(--admin-muted);
  cursor: pointer;
  min-width: 0;
  transition: background-color 0.1s, color 0.1s, border-color 0.1s;
}
.item-text {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* Chevron + spacer keep the text column aligned across items with /
   without children, so siblings line up vertically. */
.item-chevron, .item-chevron-spacer {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 14px;
  height: 14px;
  margin-right: 4px;
  flex-shrink: 0;
}
.item-chevron {
  cursor: pointer;
  color: var(--admin-muted);
  border-radius: 2px;
  transition: color 0.1s, background-color 0.1s, transform 0.12s;
}
.item-chevron:hover { color: var(--admin-fg); background: var(--admin-accent-soft); }
.item-chevron .i-carbon-chevron-down { font-size: 11px; transition: transform 0.12s; }
.item-chevron.collapsed .i-carbon-chevron-down { transform: rotate(-90deg); }
.item:hover {
  background: var(--admin-accent-soft);
  color: var(--admin-fg);
}
.item.active {
  border-left-color: var(--admin-accent);
  background: var(--admin-accent-soft);
  color: var(--admin-accent);
}
/* Active-path emphasis — ancestor headings of the active item get a
   subtle accent tint so the cursor's place in the hierarchy reads at
   a glance without competing with the actual active marker. */
.item.in-path:not(.active) {
  color: var(--admin-fg);
  border-left-color: var(--admin-accent-soft);
}

/* Hierarchy: bold heading at level-1, descending size + lighter weight
   for sub-levels. Indent compounds with each level so the tree shape
   reads visually. Typst supports h1..h6 so we style all six. */
.item.level-1 {
  font-weight: 600;
  color: var(--admin-fg);
}
.item.level-1.active { color: var(--admin-accent); }

.item.level-2 {
  padding-left: 28px;
  font-size: 11.5px;
}
.item.level-3 {
  padding-left: 42px;
  font-size: 11px;
  opacity: 0.88;
}
.item.level-4 {
  padding-left: 56px;
  font-size: 10.5px;
  opacity: 0.78;
}
.item.level-5 {
  padding-left: 70px;
  font-size: 10.5px;
  opacity: 0.72;
}
.item.level-6 {
  padding-left: 84px;
  font-size: 10.5px;
  opacity: 0.66;
}
</style>
