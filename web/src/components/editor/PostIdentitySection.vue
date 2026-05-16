<script setup lang="ts">
import { ref, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import BaseModal from '@/components/ui/BaseModal.vue'
import { useEditorState } from '@/composables/useEditorState'

const emit = defineEmits<{
  'rename-slug': [newSlug: string]
  'move-post': [opts: { space: string; category: string }]
}>()

const { t } = useI18n()
const { slug, customSlug, slugEditing, selectedSpace, selectedCategory, clientSlugify } = useEditorState()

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
    <h3 class="group-label">{{ t('editor.settingsTab.identity.label') }}</h3>

    <div class="row">
      <span class="key">{{ t('editor.settingsTab.identity.slug') }}</span>
      <template v-if="slugEditing">
        <input
          ref="slugInputEl"
          v-model="customSlug"
          class="slug-input"
          @input="customSlug = clientSlugify(customSlug)"
          @keydown.enter="confirmRename"
          @keydown.escape="cancelRename"
        />
        <button class="btn-link" @click="confirmRename">{{ t('common.confirm') }}</button>
        <button class="btn-link" @click="cancelRename">{{ t('common.cancel') }}</button>
      </template>
      <template v-else>
        <code class="val">{{ slug }}</code>
        <button class="btn-link" @click="startRename">{{ t('editor.settingsTab.identity.rename') }}</button>
      </template>
    </div>

    <div class="row">
      <span class="key">{{ t('editor.settingsTab.identity.location') }}</span>
      <code class="val">{{ selectedSpace }} / {{ selectedCategory }}</code>
      <button class="btn-link" @click="moveModalOpen = true">{{ t('editor.settingsTab.identity.move') }}</button>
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
.identity-section { padding: 14px 0; border-top: 1px solid #ece8db; }
.group-label {
  font-family: 'JetBrains Mono', monospace;
  font-size: 10px;
  color: #5b6d8c;
  text-transform: uppercase;
  letter-spacing: 0.14em;
  margin: 0 0 10px;
}
.row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 6px 0;
  font-size: 12px;
}
.key { color: #5b6b7a; width: 130px; }
.val { background: #f5f3ec; padding: 1px 6px; border-radius: 3px; font-family: 'JetBrains Mono', monospace; font-size: 11px; color: #1a1813; }
.btn-link {
  background: transparent;
  border: none;
  color: #1e3d6f;
  cursor: pointer;
  text-decoration: underline;
  font-size: 11px;
  padding: 0;
}
.slug-input {
  font-family: 'JetBrains Mono', monospace;
  font-size: 12px;
  padding: 2px 6px;
  border: 1px solid #fbbf24;
  background: #fffbeb;
  border-radius: 3px;
}
</style>
