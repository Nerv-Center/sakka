<script setup lang="ts">
import { computed, onBeforeUnmount, ref, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { useDialog } from 'mood-web/vue'

const props = defineProps<{
  title: string
  size?: 'md' | 'lg' | 'xl' | 'full'
  /** Skip the default body padding + overflow:auto. Use when the
   *  consumer needs to lay out a custom flex split (e.g. a left-nav
   *  + content settings page) where each child manages its own scroll. */
  flushBody?: boolean
}>()

const sizeClass = computed(() => {
  switch (props.size) {
    // full is a viewport takeover (picker/stage surfaces): the dialog
    // fills the screen minus a 1rem inset instead of capping height.
    case 'full': return 'm-4 w-auto h-auto max-w-none max-h-none'
    // xl is the settings-page surface: grow on bigger viewports so we
    // don't sit in a sea of empty space on a 4K monitor, but cap
    // somewhere reasonable so reading flow doesn't become wide-line ugly.
    // The other sizes sit 5rem from the top, centred across; base.css's
    // margin reset removes the browser's margin:auto, so each side is set.
    case 'xl': return 'mt-20 mx-auto mb-auto w-full max-w-3xl xl:max-w-4xl 2xl:max-w-5xl max-h-[85vh]'
    case 'lg': return 'mt-20 mx-auto mb-auto w-full max-w-lg max-h-[85vh]'
    default:   return 'mt-20 mx-auto mb-auto w-full max-w-md max-h-[85vh]'
  }
})

const emit = defineEmits<{
  close: []
}>()

const { t } = useI18n()
const titleId = useId()
const dialogRef = ref<HTMLDialogElement | null>(null)

// Unmounting closes the dialog too; registered before useDialog so it is
// set when mood-web reports that close.
let unmounting = false
onBeforeUnmount(() => { unmounting = true })

useDialog(dialogRef, () => ({
  dismissible: true,
  closeOnBackdrop: true,
  onRequestClose: () => emit('close'),
  // A close the browser made on its own (a second Escape with no user
  // activation in between) is reported, so the parent unmounts the dialog.
  onClose: () => {
    if (!unmounting) emit('close')
  },
}))
</script>

<template>
  <!-- At the end of <body>: out of the parent's CSS, click handlers and any
       display:none ancestor (EditorDocument's tabs use v-show). Keys reach
       the editor's Ctrl+S; shortcuts that must not act behind a modal check
       isModalDialogOpen(). -->
  <Teleport to="body">
    <dialog
      ref="dialogRef"
      class="rounded-xl backdrop:bg-black/15 open:flex open:flex-col overflow-hidden"
      :class="sizeClass"
      :aria-labelledby="titleId"
    >
      <div class="flex items-center gap-3 px-4 py-3 border-b border-admin-border shrink-0">
        <span :id="titleId" class="text-sm font-semibold text-admin-fg shrink-0">{{ title }}</span>
        <!-- Optional centered action area — consumers (e.g. settings)
             can slot a search input here so it lives in the chrome
             instead of competing with content. Empty by default; the
             flex-1 wrapper keeps the close button right-aligned. -->
        <div class="flex-1 flex items-center justify-center min-w-0">
          <slot name="header" />
        </div>
        <button
          class="w-6 h-6 flex items-center justify-center rounded text-admin-muted hover:text-admin-fg hover:bg-admin-accent-soft bg-transparent border-none cursor-pointer transition-colors shrink-0"
          :aria-label="t('common.close')"
          @click="emit('close')"
        >
          <div class="i-carbon-close text-sm"></div>
        </button>
      </div>
      <div :class="flushBody ? 'flex-1 min-h-0 flex flex-col' : 'px-4 py-4 overflow-y-auto'">
        <slot />
      </div>
    </dialog>
  </Teleport>
</template>
