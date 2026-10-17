<script setup lang="ts">
import { useRoute } from 'vue-router'
import SectionPageEditor from '@/components/page-editor/SectionPageEditor.vue'
const route = useRoute()
</script>
<template><SectionPageEditor :key="String(route.params.slug)" :slug="String(route.params.slug)" sidebar /></template>
