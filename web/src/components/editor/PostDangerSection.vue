<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import BaseModal from '@/components/ui/BaseModal.vue'

const emit = defineEmits<{ delete: [] }>()
const { t } = useI18n()
const confirmOpen = ref(false)

function doDelete() {
  emit('delete')
  confirmOpen.value = false
}
</script>

<template>
  <section class="danger-section">
    <h3 class="group-label">{{ t('editor.settingsTab.danger.label') }}</h3>
    <div class="row">
      <div class="desc">
        <strong>{{ t('editor.settingsTab.danger.deleteTitle') }}</strong>
        <p>{{ t('editor.settingsTab.danger.deleteDesc') }}</p>
      </div>
      <button class="btn-danger" @click="confirmOpen = true">{{ t('editor.settingsTab.danger.deleteBtn') }}</button>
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
.danger-section { padding: 14px 0; border-top: 1px solid #ece8db; }
.group-label { font-family: 'JetBrains Mono', monospace; font-size: 10px; color: #a04848; text-transform: uppercase; letter-spacing: 0.14em; margin: 0 0 10px; }
.row { display: flex; gap: 16px; align-items: center; }
.desc { flex: 1; font-size: 12px; color: #5b6b7a; }
.desc strong { display: block; color: #2a2620; margin-bottom: 2px; }
.desc p { margin: 0; font-size: 11px; }
.btn-danger { background: white; color: #a04848; border: 1px solid #a04848; padding: 6px 14px; border-radius: 3px; font-size: 11px; cursor: pointer; }
.btn-danger:hover { background: #fef2f2; }
</style>
