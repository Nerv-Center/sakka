<script setup lang="ts">
import { ref, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { useDialog } from 'mood-web/vue'

const props = withDefaults(defineProps<{
  title: string
  width?: string
  maxHeight?: string
  initialFocus?: string
  dismissible?: boolean
}>(), {
  width: '400px',
  maxHeight: 'calc(100dvh - 2rem)',
  dismissible: true,
})

const emit = defineEmits<{
  close: []
}>()

const { t } = useI18n()
const titleId = useId()

const dialogRef = ref<HTMLDialogElement | null>(null)

// mood-web reads dismissible and closeOnBackdrop once, when it attaches; a
// modal that turns busy while open refuses the close request here.
function _handleClose() {
  if (props.dismissible) emit('close')
}

useDialog(dialogRef, () => ({
  dismissible: props.dismissible,
  closeOnBackdrop: props.dismissible,
  initialFocus: props.initialFocus,
  onRequestClose: _handleClose,
}))
</script>

<template>
  <!-- Keys typed in the modal stay out of page-level shortcuts. -->
  <dialog
    ref="dialogRef"
    class="text-admin-fg open:flex open:flex-col overflow-y-auto"
    @keydown.stop
    :aria-labelledby="titleId"
    :style="{ width, maxHeight, maxWidth: 'calc(100vw - 2rem)' }"
  >
    <!-- Header -->
    <div class="px-5 py-4 border-b border-admin-border flex items-center gap-3 shrink-0">
      <h2 :id="titleId" class="text-sm font-semibold text-admin-fg">{{ title }}</h2>
      <div class="flex-1"></div>
      <slot name="header-actions" />
      <button
        type="button"
        class="text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer p-2 rounded-md disabled:opacity-50 disabled:cursor-not-allowed"
        :disabled="!dismissible"
        :aria-label="t('common.close')"
        @click="_handleClose"
      >
        <div class="i-carbon-close block text-lg"></div>
      </button>
    </div>

    <!-- Body -->
    <slot />

    <!-- Footer (standard button bar, only rendered when slot provided) -->
    <div v-if="$slots.footer" class="px-5 py-3 border-t border-admin-border flex justify-end gap-2 shrink-0">
      <slot name="footer" />
    </div>
  </dialog>
</template>
