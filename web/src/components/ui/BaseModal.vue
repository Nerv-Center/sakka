<script setup lang="ts">
import { nextTick, onBeforeMount, onMounted, onUnmounted, ref, useId } from 'vue'
import { useI18n } from 'vue-i18n'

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

const dialogRef = ref<HTMLElement | null>(null)
let returnFocus: HTMLElement | null = null

function isTopDialog() {
  const dialogs = document.querySelectorAll('[role="dialog"][aria-modal="true"]')
  return dialogs.item(dialogs.length - 1) === dialogRef.value
}

function isVisible(el: HTMLElement) {
  for (let current: HTMLElement | null = el; current; current = current.parentElement) {
    const style = getComputedStyle(current)
    if (style.display === 'none' || style.visibility === 'hidden' || style.visibility === 'collapse') return false
  }
  return true
}

function focusableElements() {
  return Array.from(dialogRef.value?.querySelectorAll<HTMLElement>(
    'a[href], button, input:not([type="hidden"]), select, textarea, [tabindex], [contenteditable="true"]',
  ) ?? []).filter(el => el.tabIndex >= 0 && !el.matches(':disabled')
    && !el.closest('[hidden], [inert]') && isVisible(el))
}

function _handleClose() {
  if (props.dismissible) emit('close')
}

function _handleKeydown(e: KeyboardEvent) {
  if (e.defaultPrevented || !isTopDialog()) return
  if (e.key === 'Escape') {
    e.preventDefault()
    _handleClose()
  } else if (e.key === 'Tab') {
    const items = focusableElements()
    const first = items[0]
    const last = items.at(-1)
    if (!first) {
      e.preventDefault()
      dialogRef.value?.focus()
    } else if (!dialogRef.value?.contains(document.activeElement)
      || document.activeElement === dialogRef.value
      || (e.shiftKey && document.activeElement === first)
      || (!e.shiftKey && document.activeElement === last)) {
      e.preventDefault()
      ;(e.shiftKey ? last : first)?.focus()
    }
  }
}

onBeforeMount(() => {
  returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null
})
onMounted(async () => {
  document.addEventListener('keydown', _handleKeydown)
  await nextTick()
  if (!isTopDialog()) return
  if (!props.initialFocus && dialogRef.value?.contains(document.activeElement)) return
  const initial = dialogRef.value?.querySelector<HTMLElement>(props.initialFocus ?? '[autofocus]')
  ;(initial ?? focusableElements()[0] ?? dialogRef.value)?.focus()
})
onUnmounted(() => {
  document.removeEventListener('keydown', _handleKeydown)
  if (returnFocus?.isConnected) returnFocus.focus()
})
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-[9998] flex items-center justify-center">
      <!-- Backdrop -->
      <div data-modal-backdrop class="absolute inset-0 bg-black/40" @mousedown="_handleClose"></div>

      <!-- Modal -->
      <div
        ref="dialogRef"
        class="relative bg-admin-surface text-admin-fg rounded-lg shadow-xl flex flex-col overflow-y-auto"
        tabindex="-1"
        @keydown.stop="_handleKeydown"
        role="dialog"
        aria-modal="true"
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
      </div>
    </div>
  </Teleport>
</template>
