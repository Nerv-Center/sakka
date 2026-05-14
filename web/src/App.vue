<script setup lang="ts">
import { computed, onMounted } from 'vue'
import { useRoute } from 'vue-router'
import BundleLayout from './layouts/BundleLayout.vue'
import { useAuth } from './composables/useAuth'

const route = useRoute()
const { loadUser } = useAuth()

const isPublic = computed(() => route.meta.public === true)
// Routes that take over the full viewport with their own chrome
// (no bundle sidebar). Used by the writing surface.
const isBare = computed(() => route.meta.bareLayout === true)

onMounted(loadUser)
</script>

<template>
  <RouterView v-if="isPublic || isBare" />
  <BundleLayout v-else />
</template>
