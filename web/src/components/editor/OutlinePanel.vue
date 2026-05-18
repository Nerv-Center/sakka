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
      <div v-if="items.length === 0" class="empty">{{ t('editor.outlinePanel.empty') }}</div>
      <button
        v-for="(item, idx) in items"
        :key="`${item.line}-${item.text}`"
        :data-testid="`outline-item-${idx}`"
        class="item"
        :class="[`level-${item.level}`, { active: idx === activeIdx }]"
        @click="emit('jump-to-line', item.line)"
      >{{ item.text }}</button>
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
}
.outline-panel.side-right { border-left: 1px solid var(--admin-border); }
.outline-panel.side-left { border-right: 1px solid var(--admin-border); }

.header {
  padding: 10px 12px;
  border-bottom: 1px solid var(--admin-border);
  font-size: 11px;
  color: var(--admin-accent);
  letter-spacing: 0.12em;
  text-transform: uppercase;
  font-family: ui-sans-serif;
}

.header .title {
  font-weight: 600;
}

.header .count {
  color: var(--admin-muted);
  margin-left: 6px;
}

.items {
  flex: 1;
  overflow-y: auto;
  padding: 6px 0;
}

.empty {
  padding: 16px;
  color: var(--admin-muted);
  font-size: 11px;
  text-align: center;
  line-height: 1.5;
}

.item {
  display: block;
  width: 100%;
  text-align: left;
  background: transparent;
  border: none;
  border-left: 2px solid transparent;
  padding: 4px 12px;
  font-size: 12px;
  color: var(--admin-muted);
  cursor: pointer;
  font-family: ui-sans-serif;
}

.item:hover {
  background: var(--admin-accent-soft);
}

.item.active {
  border-left-color: var(--admin-accent);
  background: var(--admin-accent-soft);
  color: var(--admin-accent);
}

.item.level-1 {
  font-weight: 600;
  color: var(--admin-fg);
}

.item.level-2 {
  padding-left: 24px;
}

.item.level-3 {
  padding-left: 36px;
}

.item.level-2.active,
.item.level-3.active {
  color: var(--admin-accent);
}
</style>
