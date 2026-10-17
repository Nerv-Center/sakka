<script setup lang="ts">
import { computed } from 'vue'
import DocumentWorkspace from './DocumentWorkspace.vue'
import { pageAdapter } from './page-editor-adapter'
const props = defineProps<{ slug: string; sidebar?: boolean }>()
const adapter = computed(() => pageAdapter(props.slug, !!props.sidebar))
</script>
<template><DocumentWorkspace :key="`${adapter.kind}:${slug}`" :adapter="adapter" /></template>
