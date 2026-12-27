<script setup lang="ts">
import { ref, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { useModalDialog } from '@/composables/useModalDialog'

const props = withDefaults(defineProps<{
  title: string
  width?: string
  maxHeight?: string
  initialFocus?: string
  dismissible?: boolean
  /** Where the focus goes on closing when the element that opened the modal is gone. */
  fallbackFocus?: () => HTMLElement | null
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

// A modal that is not dismissible (busy) ignores Escape and backdrop clicks;
// mood-web reads the prop each time.
useModalDialog(dialogRef, () => emit('close'), () => ({
  dismissible: props.dismissible,
  initialFocus: props.initialFocus,
  fallbackFocus: props.fallbackFocus,
}))
</script>

<template>
  <!-- At the end of <body>: out of the parent's CSS, click handlers and any
       display:none ancestor. m-auto restores the browser's centring, which
       base.css's margin reset removes. Keys typed in the modal stay out of
       page-level shortcuts. -->
  <Teleport to="body">
    <dialog
      ref="dialogRef"
      class="m-auto text-admin-fg open:flex open:flex-col overflow-y-auto"
      @keydown.stop
      :aria-labelledby="titleId"
      :style="{ width, maxHeight, maxWidth: 'calc(100vw - 2rem)' }"
    >
      <!-- Header -->
      <div class="px-5 py-4 border-b border-admin-border flex items-center gap-3 shrink-0">
        <h2 :id="titleId" class="text-sm font-semibold text-admin-fg min-w-0 break-words">{{ title }}</h2>
        <div class="flex-1"></div>
        <slot name="header-actions" />
        <button
          type="button"
          class="text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer p-2 rounded-md disabled:opacity-50 disabled:cursor-not-allowed"
          :disabled="!dismissible"
          :aria-label="t('common.close')"
          @click="emit('close')"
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
  </Teleport>
</template>
