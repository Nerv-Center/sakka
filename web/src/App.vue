<script setup lang="ts">
import { computed, onMounted } from 'vue'
import { useRoute } from 'vue-router'
import BundleLayout from './layouts/BundleLayout.vue'
import { useAuth } from './composables/useAuth'

const route = useRoute()
const { loadUser } = useAuth()

const isPublic = computed(() => route.meta.public === true)

onMounted(loadUser)
</script>

<template>
  <RouterView v-if="isPublic" />
  <BundleLayout v-else />
</template>
