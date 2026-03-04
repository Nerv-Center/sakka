<script setup lang="ts">
import { computed, onMounted } from 'vue'
import { useRoute } from 'vue-router'
import AdminLayout from './layouts/AdminLayout.vue'
import { useAuth } from './composables/useAuth'

const route = useRoute()
const { loadUser } = useAuth()

// Public routes (e.g. /login) render bare — no sidebar/header.
const isPublic = computed(() => route.meta.public === true)

// Load user info once on mount so the sidebar shows the correct name
// without an extra round-trip on every page navigation.
onMounted(loadUser)
</script>

<template>
  <RouterView v-if="isPublic" />
  <AdminLayout v-else />
</template>
