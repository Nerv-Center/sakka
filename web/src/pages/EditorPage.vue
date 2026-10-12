<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from 'vue-router'
import { useAuth } from '@/composables/useAuth'
import EditorDocument from './editor/EditorDocument.vue'

const route = useRoute()
const { user } = useAuth()
const documentKey = computed(() => JSON.stringify([
  user.value?.id ?? null, route.params.space, route.params.category, route.params.slug,
]))
</script>

<template>
  <EditorDocument v-if="user" :key="documentKey" />
</template>
