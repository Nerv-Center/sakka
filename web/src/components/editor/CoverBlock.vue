<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useEditorState } from '@/composables/useEditorState'
import { reconstructCoverUrl, coverBasename } from '@/editor/coverUrl'
import MediaPickerModal from '@/components/MediaPickerModal.vue'

const { t } = useI18n()

defineProps<{ zone: 'header' | 'panel' }>()

const { cover } = useEditorState()
const showPicker = ref(false)

const coverUrl = computed(() => reconstructCoverUrl(cover.value))
const coverFilename = computed(() => coverBasename(cover.value))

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
      <div class="i-carbon-image text-sm text-admin-muted shrink-0"></div>
      <span class="text-xs text-admin-muted">{{ cover ? coverFilename : t('editor.coverBlock.noCover') }}</span>
    </div>
  </template>

  <!-- Panel mode: full picker -->
  <template v-else>
    <div class="p-3 space-y-3">
      <label class="text-xs font-medium text-admin-muted mb-1.5 block">{{ t('editor.coverBlock.coverImage') }}</label>

      <!-- Thumbnail preview -->
      <div v-if="cover" class="space-y-2">
        <div class="rounded-md overflow-hidden border border-admin-border bg-admin-bg">
          <img
            :src="coverUrl!"
            :alt="coverFilename"
            class="w-full h-32 object-cover"
          />
        </div>
        <div class="flex items-center justify-between gap-3 min-w-0">
          <span class="text-xs text-admin-muted truncate min-w-0" :title="cover">{{ coverFilename }}</span>
          <button
            class="text-xs text-red-500 hover:text-red-700 bg-transparent border-none cursor-pointer p-0 shrink-0"
            @click="clear"
          >
            {{ t('editor.coverBlock.remove') }}
          </button>
        </div>
      </div>

      <!-- No cover placeholder -->
      <div v-else class="text-center py-4 rounded-md border border-dashed border-admin-border bg-admin-bg">
        <div class="i-carbon-image block text-2xl text-admin-muted mx-auto mb-1"></div>
        <p class="text-xs text-admin-muted">{{ t('editor.coverBlock.noCoverImageSet') }}</p>
      </div>

      <button
        class="w-full text-xs px-3 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-muted hover:bg-admin-accent-soft cursor-pointer"
        @click="showPicker = true"
      >
        {{ cover ? t('editor.coverBlock.changeCover') : t('editor.coverBlock.chooseFromMedia') }}
      </button>

      <p class="text-xs text-admin-muted leading-relaxed">
        {{ t('editor.coverBlock.ogImageHint') }}
      </p>
    </div>

    <MediaPickerModal
      v-if="showPicker"
      @select="handleSelect"
      @close="showPicker = false"
    />
  </template>
</template>
