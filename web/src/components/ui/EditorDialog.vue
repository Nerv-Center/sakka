<script setup lang="ts">
import { computed } from 'vue'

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
    // fills the screen minus a small inset instead of capping height.
    case 'full': return 'max-w-none h-full'
    // xl is the settings-page surface: grow on bigger viewports so we
    // don't sit in a sea of empty space on a 4K monitor, but cap
    // somewhere reasonable so reading flow doesn't become wide-line ugly.
    case 'xl': return 'max-w-3xl xl:max-w-4xl 2xl:max-w-5xl max-h-[85vh]'
    case 'lg': return 'max-w-lg max-h-[85vh]'
    default:   return 'max-w-md max-h-[85vh]'
  }
})

const overlayClass = computed(() =>
  props.size === 'full' ? 'p-4' : 'items-start pt-20',
)

const emit = defineEmits<{
  close: []
}>()

function onOverlayClick(e: MouseEvent) {
  if (e.target === e.currentTarget) emit('close')
}

function onKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape') emit('close')
}
</script>

<template>
  <Teleport to="body">
    <div
      class="fixed inset-0 z-100 flex justify-center bg-black/15"
      :class="overlayClass"
      @click="onOverlayClick"
      @keydown="onKeydown"
    >
      <div class="bg-admin-surface rounded-xl shadow-xl w-full flex flex-col overflow-hidden" :class="sizeClass" @click.stop>
        <div class="flex items-center gap-3 px-4 py-3 border-b border-admin-border shrink-0">
          <span class="text-sm font-semibold text-admin-fg shrink-0">{{ title }}</span>
          <!-- Optional centered action area — consumers (e.g. settings)
               can slot a search input here so it lives in the chrome
               instead of competing with content. Empty by default; the
               flex-1 wrapper keeps the close button right-aligned. -->
          <div class="flex-1 flex items-center justify-center min-w-0">
            <slot name="header" />
          </div>
          <button
            class="w-6 h-6 flex items-center justify-center rounded text-admin-muted hover:text-admin-fg hover:bg-admin-accent-soft bg-transparent border-none cursor-pointer transition-colors shrink-0"
            @click="emit('close')"
          >
            <div class="i-carbon-close text-sm"></div>
          </button>
        </div>
        <div :class="flushBody ? 'flex-1 min-h-0 flex flex-col' : 'px-4 py-4 overflow-y-auto'">
          <slot />
        </div>
      </div>
    </div>
  </Teleport>
</template>
