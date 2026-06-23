<script setup lang="ts">
import { useProxyPreview } from '@/composables/useProxyPreview'

const props = defineProps<{
  /** Extra sandbox permissions (default: allow-same-origin allow-scripts) */
  sandbox?: string
}>()

const emit = defineEmits<{
  load: []
}>()

const { previewRef, previewSrc, onPreviewLoad } = useProxyPreview()

function handleLoad() {
  onPreviewLoad()
  emit('load')
}

/** Expose ref + refresh so parents can access the iframe if needed. */
defineExpose({ previewRef })
</script>

<template>
  <iframe
    ref="previewRef"
    :src="previewSrc"
    :sandbox="sandbox ?? 'allow-same-origin allow-scripts'"
    class="proxy-preview"
    @load="handleLoad"
  ></iframe>
</template>

<style scoped>
.proxy-preview {
  width: 100%;
  height: 100%;
  border: none;
  background: var(--admin-bg);
}
</style>
