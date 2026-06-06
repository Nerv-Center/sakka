<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from 'vue-router'
import SpaceMembersSection from '@/components/space/SpaceMembersSection.vue'

const route = useRoute()
const space = computed(() => route.params.space as string)
</script>

<template>
  <div class="max-w-2xl mx-auto px-4 py-6">
    <div class="mb-4">
      <div class="text-xs text-admin-muted uppercase tracking-wider">Spaces / {{ space }}</div>
      <h1 class="text-lg font-bold text-admin-fg mt-1">Manage space</h1>
      <p class="text-xs text-admin-muted mt-1 max-w-md">
        Invite and manage the members of this space. Space settings — theme,
        visibility, deletion — are managed by a system admin.
      </p>
    </div>
    <SpaceMembersSection :space="space" />
  </div>
</template>
