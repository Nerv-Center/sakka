<script setup lang="ts">
import { ref, computed, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { TYPST_INSERTIONS } from '@/editor/typstInsertions'
import EditorToolbarButton from './EditorToolbarButton.vue'

const emit = defineEmits<{ insert: [id: string] }>()
const { t } = useI18n()
const moreOpen = ref(false)
const moreId = useId()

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
    <div class="toolbar-controls">
    <div class="toolbar-scroll">
    <div data-testid="toolbar-group-format" class="group" role="group" :aria-label="t('editor.toolbar.groups.text')">
      <EditorToolbarButton
        v-for="item in formatItems"
        :key="item.id"
        :data-testid="`toolbar-btn-${item.id}`"
        :label="t(`editor.toolbar.${item.label}`)"
        :group="t('editor.toolbar.groups.text')"
        :icon="item.icon"
        @click="pick(item.id)"
      />
    </div>
    <div data-testid="toolbar-group-structure" class="group" role="group" :aria-label="t('editor.toolbar.groups.paragraphs')">
      <EditorToolbarButton
        v-for="item in structureItems"
        :key="item.id"
        :data-testid="`toolbar-btn-${item.id}`"
        :label="t(`editor.toolbar.${item.label}`)"
        :group="t('editor.toolbar.groups.paragraphs')"
        :icon="item.icon"
        @click="pick(item.id)"
      />
    </div>
    <div data-testid="toolbar-group-insert" class="group" role="group" :aria-label="t('editor.toolbar.groups.insert')">
      <EditorToolbarButton
        v-for="item in insertItems"
        :key="item.id"
        :data-testid="`toolbar-btn-${item.id}`"
        :label="t(`editor.toolbar.${item.label}`)"
        :group="t('editor.toolbar.groups.insert')"
        :icon="item.icon"
        @click="pick(item.id)"
      />
      <EditorToolbarButton
        data-testid="toolbar-more-btn"
        :label="t('editor.toolbar.more')"
        :group="t('editor.toolbar.groups.insert')"
        icon="i-carbon-overflow-menu-horizontal"
        :aria-expanded="moreOpen"
        :aria-controls="moreId"
        @click="moreOpen = !moreOpen"
      />
    </div>
    </div>
      <div v-if="moreOpen" :id="moreId" class="more-popover" @click.stop>
        <button
          v-for="item in moreItems"
          :key="item.id"
          :data-testid="`toolbar-more-btn-${item.id}`"
          class="more-item"
          @click="pick(item.id)"
        >
          <span :class="item.icon" aria-hidden="true"></span>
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
  border: 1px solid color-mix(in srgb, var(--admin-fg) 20%, var(--admin-surface));
  border-radius: 4px;
  padding: 2px;
  position: relative;
}
.toolbar-controls { position: relative; min-width: 0; max-width: 100%; }
.toolbar-scroll { display: flex; gap: 8px; }
@media (max-width: 699px) {
  .toolbar { padding: 4px 12px; }
  .toolbar-scroll { overflow-x: auto; scrollbar-width: thin; }
  .group { flex-shrink: 0; }
  .more-item { min-height: 44px; }
}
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
