<script setup lang="ts">
import { ref, computed } from 'vue'
import { useEditorState } from '@/composables/useEditorState'
import MediaPickerModal from '@/components/MediaPickerModal.vue'

defineProps<{ zone: 'header' | 'panel' }>()

const { cover } = useEditorState()
const showPicker = ref(false)

// Stored cover may be a full URL/path (e.g. "/media/example/photo.jpg") for
// new posts, or just a basename ("photo.jpg") from posts saved before this
// fix. Treat anything starting with "/" or "http" as already-a-URL; otherwise
// assume it's a basename at the media root.
const coverUrl = computed(() => {
  if (!cover.value) return null
  return /^(https?:|\/)/.test(cover.value) ? cover.value : `/media/${cover.value}`
})

const coverFilename = computed(() => {
  if (!cover.value) return ''
  const parts = cover.value.split('/')
  return parts[parts.length - 1]
})

function handleSelect(url: string) {
  // Store the full URL so reconstruction works for space-scoped media.
  // (Stripping to basename loses the "/example/" prefix and breaks rendering.)
  cover.value = url
  showPicker.value = false
}

function clear() {
  cover.value = null
}
</script>

<template>
  <!-- Header mode: compact inline -->
  <template v-if="zone === 'header'">
    <div class="flex items-center gap-2">
      <div class="i-carbon-image text-sm text-gray-400 shrink-0"></div>
      <span class="text-xs text-gray-500">{{ cover ? coverFilename : 'No cover' }}</span>
    </div>
  </template>

  <!-- Panel mode: full picker -->
  <template v-else>
    <div class="p-3 space-y-3">
      <label class="text-xs font-medium text-gray-500 mb-1.5 block">Cover Image</label>

      <!-- Thumbnail preview -->
      <div v-if="cover" class="space-y-2">
        <div class="rounded-md overflow-hidden border border-gray-200 bg-gray-50">
          <img
            :src="coverUrl!"
            :alt="coverFilename"
            class="w-full h-32 object-cover"
          />
        </div>
        <div class="flex items-center justify-between gap-3 min-w-0">
          <span class="text-xs text-gray-500 truncate min-w-0" :title="cover">{{ coverFilename }}</span>
          <button
            class="text-xs text-red-500 hover:text-red-700 bg-transparent border-none cursor-pointer p-0 shrink-0"
            @click="clear"
          >
            Remove
          </button>
        </div>
      </div>

      <!-- No cover placeholder -->
      <div v-else class="text-center py-4 rounded-md border border-dashed border-gray-300 bg-gray-50">
        <div class="i-carbon-image text-2xl text-gray-300 mx-auto mb-1"></div>
        <p class="text-xs text-gray-400">No cover image set</p>
      </div>

      <button
        class="w-full text-xs px-3 py-1.5 rounded-md border border-gray-200 bg-white text-gray-600 hover:bg-gray-50 cursor-pointer"
        @click="showPicker = true"
      >
        {{ cover ? 'Change cover' : 'Choose from media' }}
      </button>

      <p class="text-xs text-gray-400 leading-relaxed">
        Used as the background for social card previews (og:image).
      </p>
    </div>

    <MediaPickerModal
      v-if="showPicker"
      @select="handleSelect"
      @close="showPicker = false"
    />
  </template>
</template>
