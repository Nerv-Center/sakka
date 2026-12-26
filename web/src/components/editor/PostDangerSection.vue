<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import BaseModal from '@/components/ui/BaseModal.vue'
import { useEditorState } from '@/composables/useEditorState'

const emit = defineEmits<{ delete: [] }>()
const { t } = useI18n()
const { limitedEditing } = useEditorState()
const confirmOpen = ref(false)

function doDelete() {
  emit('delete')
  confirmOpen.value = false
}
</script>

<template>
  <section class="danger-section">
    <!-- Settings nav already labels this section; no internal header needed. -->
    <div class="warning-card">
      <div class="warning-icon i-carbon-warning-alt"></div>
      <div class="warning-body">
        <strong>{{ t('editor.settingsTab.danger.deleteTitle') }}</strong>
        <p>{{ t('editor.settingsTab.danger.deleteDesc') }}</p>
      </div>
      <button class="btn-danger" :disabled="limitedEditing" @click="confirmOpen = true">{{ t('editor.settingsTab.danger.deleteBtn') }}</button>
    </div>
    <BaseModal v-if="confirmOpen" :title="t('editor.settingsTab.danger.confirmTitle')" @close="confirmOpen = false">
      <p>{{ t('editor.settingsTab.danger.confirmBody') }}</p>
      <template #footer>
        <button class="btn-secondary" @click="confirmOpen = false">{{ t('common.cancel') }}</button>
        <button class="btn-danger" @click="doDelete">{{ t('editor.settingsTab.danger.confirmYes') }}</button>
      </template>
    </BaseModal>
  </section>
</template>

<style scoped>
.danger-section { display: flex; flex-direction: column; }
.warning-card {
  display: flex;
  gap: 14px;
  align-items: flex-start;
  padding: 16px 18px;
  background: color-mix(in srgb, var(--admin-danger) 12%, var(--admin-surface));
  border: 1px solid color-mix(in srgb, var(--admin-danger) 40%, var(--admin-surface));
  border-radius: 6px;
}
.warning-icon {
  font-size: 22px;
  color: var(--admin-danger-text);
  flex-shrink: 0;
  margin-top: 1px;
}
.warning-body { flex: 1; font-size: 13px; color: var(--admin-fg); line-height: 1.5; }
.warning-body strong { display: block; color: var(--admin-fg); margin-bottom: 3px; font-size: 14px; }
.warning-body p { margin: 0; font-size: 12px; color: var(--admin-fg); }
.btn-danger {
  background: var(--admin-surface);
  color: var(--admin-danger-text);
  border: 1px solid var(--admin-danger);
  padding: 7px 16px;
  border-radius: 3px;
  font-size: 12px;
  cursor: pointer;
  flex-shrink: 0;
  font-family: ui-sans-serif, system-ui, sans-serif;
  transition: background-color 0.12s, color 0.12s;
}
.btn-danger:disabled { opacity: .5; cursor: default; }
.btn-danger:hover:not(:disabled) { background: var(--admin-danger); color: var(--admin-surface); }
</style>
