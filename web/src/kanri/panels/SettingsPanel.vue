<script setup lang="ts">
/**
 * Space Settings tab. Members management folds in the shipped
 * SpaceMembersSection (M5) for space-admins / system admins. Space config
 * (theme, visibility, deletion) stays in the site console (admin), mirroring
 * the standalone /spaces/:space/manage page.
 */
import SpaceMembersSection from '@/components/space/SpaceMembersSection.vue'
import type { SpaceInfo } from '@/api/types'

defineProps<{ space: SpaceInfo; canManage: boolean }>()
</script>

<template>
  <div class="settings">
    <div class="crumb">{{ space.slug }} <span class="sep">/</span> settings</div>
    <h2 class="title">Space settings</h2>

    <template v-if="canManage">
      <SpaceMembersSection :space="space.slug" />
      <p class="note">
        Theme, visibility, and deletion are managed by a site admin in the site console.
      </p>
    </template>
    <p v-else class="muted" data-testid="kanri-settings-readonly">
      Settings for this space are managed by a space admin.
    </p>
  </div>
</template>

<style scoped>
.settings { padding: 28px; max-width: 720px; }
.crumb {
  font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 10px;
  letter-spacing: .12em; text-transform: uppercase; color: var(--admin-accent);
}
.crumb .sep { opacity: .4; margin: 0 5px; }
.title { font-size: 22px; font-weight: 600; letter-spacing: -0.01em; margin: 6px 0 18px; color: var(--admin-fg); }
.note { font-size: 12px; color: var(--admin-muted); margin-top: 14px; }
.muted { color: var(--admin-muted); font-size: 14px; }
</style>
