<script setup lang="ts">
import { ref, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import BaseModal from '@/components/ui/BaseModal.vue'
import ParentPicker from './ParentPicker.vue'
import { useEditorState } from '@/composables/useEditorState'
import { useEditorKind } from '@/composables/useEditorKind'

const emit = defineEmits<{
  'rename-slug': [newSlug: string]
  'move-post': [opts: { space: string; category: string }]
}>()

const { t } = useI18n()
const {
  slug, customSlug, slugEditing, selectedSpace, selectedCategory, clientSlugify,
  parentCategory, parentSlug,
} = useEditorState()
const { isWikiMode } = useEditorKind()

function handleParentUpdate(v: { category: string | null; slug: string | null }) {
  parentCategory.value = v.category
  parentSlug.value = v.slug
}

const slugInputEl = ref<HTMLInputElement | null>(null)
const renameModalOpen = ref(false)
const moveModalOpen = ref(false)

async function startRename() {
  customSlug.value = slug.value
  slugEditing.value = true
  await nextTick()
  slugInputEl.value?.focus()
  slugInputEl.value?.select()
}

function confirmRename() {
  renameModalOpen.value = true
}

function doRename() {
  emit('rename-slug', customSlug.value)
  renameModalOpen.value = false
  slugEditing.value = false
}

function cancelRename() {
  slugEditing.value = false
  customSlug.value = ''
}
</script>

<template>
  <section class="identity-section">
    <div class="row">
      <span class="row-label">{{ t('editor.settingsTab.identity.slug') }}</span>
      <div class="row-body">
        <template v-if="slugEditing">
          <input
            ref="slugInputEl"
            v-model="customSlug"
            class="slug-input"
            @input="customSlug = clientSlugify(customSlug)"
            @keydown.enter.prevent="confirmRename"
            @keydown.escape="cancelRename"
          />
          <button class="row-action row-action-primary" @click="confirmRename">{{ t('common.confirm') }}</button>
          <button class="row-action" @click="cancelRename">{{ t('common.cancel') }}</button>
        </template>
        <template v-else>
          <code class="row-value">{{ slug }}</code>
          <button class="row-action" @click="startRename">{{ t('editor.settingsTab.identity.rename') }}</button>
        </template>
      </div>
    </div>

    <div class="row">
      <span class="row-label">{{ t('editor.settingsTab.identity.location') }}</span>
      <div class="row-body">
        <code class="row-value">{{ selectedSpace }} / {{ selectedCategory }}</code>
        <button class="row-action" @click="moveModalOpen = true">{{ t('editor.settingsTab.identity.move') }}</button>
      </div>
    </div>

    <div v-if="isWikiMode" class="row">
      <span class="row-label">{{ t('editor.settingsTab.identity.parentLabel') }}</span>
      <div class="row-body">
        <ParentPicker
          :space-slug="selectedSpace"
          :current-slug="slug"
          :current-category="selectedCategory"
          :parent-category="parentCategory"
          :parent-slug="parentSlug"
          @update:parent="handleParentUpdate"
        />
      </div>
    </div>

    <BaseModal v-if="renameModalOpen" :title="t('editor.settingsTab.identity.renameTitle')" @close="renameModalOpen = false">
      <p>{{ t('editor.settingsTab.identity.renameBody', { from: slug, to: customSlug }) }}</p>
      <template #footer>
        <button class="btn-secondary" @click="renameModalOpen = false">{{ t('common.cancel') }}</button>
        <button class="btn-primary" @click="doRename">{{ t('editor.settingsTab.identity.renameConfirm') }}</button>
      </template>
    </BaseModal>

    <BaseModal v-if="moveModalOpen" :title="t('editor.settingsTab.identity.moveTitle')" @close="moveModalOpen = false">
      <p>{{ t('editor.settingsTab.identity.movePlaceholder') }}</p>
      <template #footer>
        <button class="btn-secondary" @click="moveModalOpen = false">{{ t('common.close') }}</button>
      </template>
    </BaseModal>
  </section>
</template>

<style scoped>
/* Settings nav already labels this section; no internal header needed. */
.identity-section {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.row {
  display: grid;
  grid-template-columns: 150px 1fr;
  gap: 16px;
  align-items: center;
  padding: 10px 0;
  border-bottom: 1px solid var(--admin-border);
}
.row:last-of-type { border-bottom: none; }
.row-label {
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 10px;
  color: var(--admin-muted);
  letter-spacing: 0.14em;
  text-transform: uppercase;
}
.row-body {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}
.row-value {
  background: var(--admin-accent-soft);
  border: 1px solid var(--admin-border);
  padding: 3px 8px;
  border-radius: 3px;
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 12px;
  color: var(--admin-fg);
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.row-action {
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  color: var(--admin-accent);
  padding: 4px 12px;
  border-radius: 3px;
  font-size: 11px;
  cursor: pointer;
  font-family: ui-sans-serif, system-ui, sans-serif;
  flex-shrink: 0;
  transition: background-color 0.12s, border-color 0.12s;
}
.row-action:hover { background: var(--admin-accent-soft); border-color: var(--admin-accent); }
.row-action-primary {
  background: var(--admin-accent);
  color: var(--admin-accent-fg);
  border-color: var(--admin-accent);
}
.row-action-primary:hover { background: var(--admin-fg); border-color: var(--admin-fg); }
.slug-input {
  flex: 1;
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 12px;
  padding: 4px 8px;
  border: 1px solid var(--admin-warning);
  background: #fffbeb;
  border-radius: 3px;
  outline: none;
  min-width: 0;
}
.slug-input:focus { border-color: #f59e0b; box-shadow: 0 0 0 2px rgba(245, 158, 11, 0.15); }
</style>
