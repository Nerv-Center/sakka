<script setup lang="ts">
import { mediaDisplayUrl, reloadMediaUrls } from '@/composables/useMediaUrls'

/** `src`: a stored media value, `<name>` or `/media/<name>`, or another address. */
defineProps<{ src: string }>()
</script>

<template>
  <img :src="mediaDisplayUrl(src)" @error="reloadMediaUrls(src)">
</template>
