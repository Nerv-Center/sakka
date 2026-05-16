<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import PublishingBlock from './PublishingBlock.vue'
import LicenseBlock from './LicenseBlock.vue'
import CoverBlock from './CoverBlock.vue'
import PostIdentitySection from './PostIdentitySection.vue'
import PostDangerSection from './PostDangerSection.vue'

const emit = defineEmits<{
  publish: []
  schedule: []
  'rename-slug': [v: string]
  'move-post': [opts: { space: string; category: string }]
  delete: []
}>()

const { t } = useI18n()
</script>

<template>
  <div class="settings-tab">
    <section class="group">
      <h3 class="group-label">{{ t('editor.settingsTab.publishing.label') }}</h3>
      <PublishingBlock zone="panel" />
      <div class="actions">
        <button class="btn-primary" @click="emit('publish')">{{ t('editor.settingsTab.publishing.publishNow') }}</button>
        <button class="btn-secondary" @click="emit('schedule')">{{ t('editor.settingsTab.publishing.schedule') }}</button>
      </div>
    </section>

    <PostIdentitySection
      @rename-slug="emit('rename-slug', $event)"
      @move-post="emit('move-post', $event)"
    />

    <section class="group">
      <h3 class="group-label">{{ t('editor.settingsTab.presentation.label') }}</h3>
      <LicenseBlock zone="panel" />
      <CoverBlock zone="panel" />
    </section>

    <PostDangerSection @delete="emit('delete')" />
  </div>
</template>

<style scoped>
.settings-tab {
  flex: 1;
  overflow-y: auto;
  padding: 24px 48px;
  max-width: 760px;
  margin: 0 auto;
  width: 100%;
}
.group { padding: 14px 0; border-top: 1px solid #ece8db; }
.group:first-child { border-top: none; }
.group-label {
  font-family: 'JetBrains Mono', monospace;
  font-size: 10px;
  color: #5b6d8c;
  text-transform: uppercase;
  letter-spacing: 0.14em;
  margin: 0 0 10px;
}
.actions { display: flex; gap: 10px; margin-top: 12px; }
</style>
