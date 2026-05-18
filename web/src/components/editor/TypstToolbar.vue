<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { TYPST_INSERTIONS } from '@/editor/typstInsertions'

const emit = defineEmits<{ insert: [id: string] }>()
const { t } = useI18n()
const moreOpen = ref(false)

const formatItems = computed(() => TYPST_INSERTIONS.filter(i => i.group === 'format'))
const structureItems = computed(() => TYPST_INSERTIONS.filter(i => i.group === 'structure'))
const insertItems = computed(() => TYPST_INSERTIONS.filter(i => i.group === 'insert'))
const moreItems = computed(() => TYPST_INSERTIONS.filter(i => i.group === 'more'))

function pick(id: string) {
  emit('insert', id)
  moreOpen.value = false
}
</script>

<template>
  <div class="toolbar">
    <div data-testid="toolbar-group-format" class="group">
      <button
        v-for="item in formatItems"
        :key="item.id"
        :data-testid="`toolbar-btn-${item.id}`"
        class="tbtn"
        :title="t(`editor.toolbar.${item.label}`)"
        :aria-label="t(`editor.toolbar.${item.label}`)"
        @click="pick(item.id)"
      >
        <span :class="item.icon"></span>
      </button>
    </div>

    <div data-testid="toolbar-group-structure" class="group">
      <button
        v-for="item in structureItems"
        :key="item.id"
        :data-testid="`toolbar-btn-${item.id}`"
        class="tbtn"
        :title="t(`editor.toolbar.${item.label}`)"
        :aria-label="t(`editor.toolbar.${item.label}`)"
        @click="pick(item.id)"
      >
        <span :class="item.icon"></span>
      </button>
    </div>

    <div data-testid="toolbar-group-insert" class="group">
      <button
        v-for="item in insertItems"
        :key="item.id"
        :data-testid="`toolbar-btn-${item.id}`"
        class="tbtn"
        :title="t(`editor.toolbar.${item.label}`)"
        :aria-label="t(`editor.toolbar.${item.label}`)"
        @click="pick(item.id)"
      >
        <span :class="item.icon"></span>
      </button>
      <button
        data-testid="toolbar-more-btn"
        class="tbtn more"
        :title="t('editor.toolbar.more')"
        :aria-label="t('editor.toolbar.more')"
        @click="moreOpen = !moreOpen"
      >&#x22EF;</button>
      <div v-if="moreOpen" class="more-popover" @click.stop>
        <button
          v-for="item in moreItems"
          :key="item.id"
          :data-testid="`toolbar-more-btn-${item.id}`"
          class="more-item"
          @click="pick(item.id)"
        >
          <span :class="item.icon"></span>
          <span>{{ t(`editor.toolbar.${item.label}`) }}</span>
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.toolbar {
  background: var(--admin-accent-soft);
  border-bottom: 1px solid var(--admin-border);
  padding: 5px 24px;
  display: flex;
  gap: 8px;
  align-items: center;
  flex-shrink: 0;
  position: relative;
}
.group {
  display: flex;
  gap: 1px;
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  padding: 2px;
  position: relative;
}
.tbtn {
  background: transparent;
  border: none;
  padding: 4px 8px;
  color: var(--admin-muted);
  cursor: pointer;
  border-radius: 2px;
  font-size: 13px;
  min-width: 26px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
.tbtn:hover { background: var(--admin-accent-soft); color: var(--admin-accent); }
.tbtn.more { font-weight: 700; padding: 4px 6px; }
.more-popover {
  position: absolute;
  top: 100%;
  right: 0;
  margin-top: 4px;
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  box-shadow: 0 6px 20px rgba(0,0,0,0.1);
  z-index: 50;
  padding: 4px 0;
  min-width: 160px;
}
.more-item {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 6px 12px;
  border: none;
  background: transparent;
  cursor: pointer;
  text-align: left;
  font-size: 12px;
  color: var(--admin-fg);
}
.more-item:hover { background: var(--admin-accent-soft); }
</style>
