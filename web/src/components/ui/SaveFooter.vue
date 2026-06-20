<script setup lang="ts">
import { useI18n } from 'vue-i18n'

const { t } = useI18n()

defineProps<{
  dirty: boolean
  saving: boolean
  saveStatus: 'idle' | 'saved' | 'error'
}>()

defineEmits<{
  save: []
  discard: []
}>()
</script>

<template>
  <Teleport to="body">
    <Transition name="save-footer">
      <div
        v-if="dirty || saving || saveStatus === 'saved'"
        class="fixed bottom-0 left-0 right-0 bg-admin-surface border-t border-admin-border px-8 py-3 flex items-center gap-3 z-50"
        style="box-shadow: 0 -2px 8px rgba(0,0,0,0.04)"
      >
        <div
          class="w-1.5 h-1.5 rounded-full shrink-0"
          :class="saveStatus === 'saved' ? 'bg-emerald-500' : 'bg-orange-400'"
        />
        <span class="text-xs" :class="saveStatus === 'saved' ? 'text-emerald-600' : 'text-admin-muted'">
          {{ saveStatus === 'saved' ? t('ui.saveFooter.saved') : t('ui.saveFooter.unsavedChanges') }}
        </span>
        <span v-if="saveStatus === 'error'" class="text-xs text-red-500 ml-1">{{ t('ui.saveFooter.saveFailed') }}</span>
        <div class="ml-auto flex items-center gap-3">
          <button
            class="text-xs text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer"
            @click="$emit('discard')"
          >{{ t('ui.saveFooter.discard') }}</button>
          <button
            class="btn-primary"
            :disabled="saving || !dirty"
            @click="$emit('save')"
          >{{ saving ? t('ui.saveFooter.saving') : t('ui.saveFooter.save') }}</button>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>

<style>
.save-footer-enter-active,
.save-footer-leave-active {
  transition: transform 0.2s ease, opacity 0.2s ease;
}
.save-footer-enter-from,
.save-footer-leave-to {
  transform: translateY(100%);
  opacity: 0;
}
</style>
