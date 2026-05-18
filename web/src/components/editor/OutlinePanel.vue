<script setup lang="ts">
import { computed, watch, nextTick, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { deriveOutline } from '@/editor/outlineDerivation'

const props = defineProps<{ body: string; cursorLine: number; side?: 'left' | 'right' }>()
const emit = defineEmits<{ 'jump-to-line': [line: number] }>()
const { t } = useI18n()

const items = computed(() => deriveOutline(props.body))

const activeIdx = computed(() => {
  let active = -1
  for (let i = 0; i < items.value.length; i++) {
    if (items.value[i].line <= props.cursorLine) active = i
    else break
  }
  return active
})

// Indices of headings that are ancestors of the active item, so we can
// faintly highlight the cursor's path through the hierarchy. Walks
// backwards from the active item, picking up each strictly-shallower
// heading until a level-1 is found.
const activePathIndices = computed(() => {
  const set = new Set<number>()
  const idx = activeIdx.value
  if (idx < 0) return set
  let minLevel = items.value[idx].level
  for (let i = idx - 1; i >= 0; i--) {
    if (items.value[i].level < minLevel) {
      set.add(i)
      minLevel = items.value[i].level
      if (minLevel === 1) break
    }
  }
  return set
})

const listEl = ref<HTMLElement | null>(null)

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
      <span v-if="items.length > 0" class="count">({{ items.length }})</span>
    </header>
    <div ref="listEl" class="items">
      <div v-if="items.length === 0" class="empty">
        <p class="empty-title">{{ t('editor.outlinePanel.emptyTitle') }}</p>
        <p class="empty-hint">
          {{ t('editor.outlinePanel.emptyHintBefore') }}
          <code class="empty-code">= {{ t('editor.outlinePanel.emptyHintExample') }}</code>
          {{ t('editor.outlinePanel.emptyHintAfter') }}
        </p>
      </div>
      <button
        v-for="(item, idx) in items"
        :key="`${item.line}-${item.text}`"
        :data-testid="`outline-item-${idx}`"
        class="item"
        :class="[
          `level-${item.level}`,
          { active: idx === activeIdx, 'in-path': activePathIndices.has(idx) },
        ]"
        :title="item.text"
        @click="emit('jump-to-line', item.line)"
      ><span class="item-text">{{ item.text }}</span></button>
    </div>
  </aside>
</template>

<style scoped>
.outline-panel {
  width: 220px;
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
