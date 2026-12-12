<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import SettingsPublishingSection from './SettingsPublishingSection.vue'
import SettingsPresentationSection from './SettingsPresentationSection.vue'
import SettingsSharingSection from './SettingsSharingSection.vue'
import PostIdentitySection from './PostIdentitySection.vue'
import PostDangerSection from './PostDangerSection.vue'
import { useEditorKind } from '@/composables/useEditorKind'

const { isBlogMode, isLiveMode } = useEditorKind()

// Publish/Schedule buttons live in the tab strip — Settings holds only the
// parameters those actions consume (visibility, schedule date, sticky, etc.).
// The Publishing section is hidden in live modes (notes + wiki); only blog
// mode surfaces it. We use `isLiveMode` for predicates that read more
// naturally as "hide because the kind is live" and `isBlogMode` where the
// reader cares about the affirmative blog case.
const emit = defineEmits<{
  'rename-slug': [v: string]
  delete: []
}>()

const { t } = useI18n()
const route = useRoute()
const router = useRouter()

type SettingsSection = 'publishing' | 'identity' | 'sharing' | 'presentation' | 'danger'
const VALID_SECTIONS: readonly SettingsSection[] = ['publishing', 'identity', 'sharing', 'presentation', 'danger']

function isValidSection(v: unknown): v is SettingsSection {
  return typeof v === 'string' && (VALID_SECTIONS as readonly string[]).includes(v)
}

const activeSection = computed<SettingsSection>(() => {
  const raw = route.query.section
  const fallback: SettingsSection = isBlogMode.value ? 'publishing' : 'identity'
  if (!isValidSection(raw)) return fallback
  // Live modes (notes + wiki) hide Publishing; redirect to fallback if the
  // URL still points there.
  if (raw === 'publishing' && isLiveMode.value) return fallback
  return raw
})

function setSection(s: SettingsSection) {
  // Drop the section param when it's the default to keep the URL clean
  const query = { ...route.query, section: s === 'publishing' ? undefined : s }
  router.replace({ query })
}

const navItems = computed<{ key: SettingsSection; label: string; danger?: boolean }[]>(() => {
  const items: { key: SettingsSection; label: string; danger?: boolean }[] = []
  if (isBlogMode.value) {
    items.push({ key: 'publishing', label: 'editor.settingsTab.publishing.label' })
  }
  items.push(
    { key: 'identity', label: 'editor.settingsTab.identity.label' },
    { key: 'sharing', label: 'editor.settingsTab.sharing.label' },
    { key: 'presentation', label: 'editor.settingsTab.presentation.label' },
    { key: 'danger', label: 'editor.settingsTab.danger.label', danger: true },
  )
  return items
})
</script>

<template>
  <div class="settings-tab">
    <nav class="settings-nav" :aria-label="t('editor.settingsTab.navLabel')">
      <template v-for="(item, idx) in navItems" :key="item.key">
        <div v-if="item.danger && idx > 0" class="nav-divider"></div>
        <button
          :data-testid="`settings-nav-${item.key}`"
          class="nav-item"
          :class="{ active: activeSection === item.key, danger: item.danger }"
          :aria-current="activeSection === item.key ? 'page' : undefined"
          @click="setSection(item.key)"
        >{{ t(item.label) }}</button>
      </template>
    </nav>

    <div class="settings-content">
      <SettingsPublishingSection v-if="activeSection === 'publishing'" />
      <PostIdentitySection
        v-else-if="activeSection === 'identity'"
        @rename-slug="emit('rename-slug', $event)"
      />
      <SettingsSharingSection v-else-if="activeSection === 'sharing'" />
      <SettingsPresentationSection v-else-if="activeSection === 'presentation'" />
      <PostDangerSection v-else-if="activeSection === 'danger'" @delete="emit('delete')" />
    </div>
  </div>
</template>

<style scoped>
.settings-tab {
  flex: 1;
  display: flex;
  overflow: hidden;
  background: var(--admin-bg);
}
.settings-nav {
  width: 200px;
  flex-shrink: 0;
  border-right: 1px solid var(--admin-border);
  background: var(--admin-surface);
  display: flex;
  flex-direction: column;
  padding: 14px 0;
  gap: 1px;
}
.nav-item {
  background: transparent;
  border: none;
  border-left: 2px solid transparent;
  text-align: left;
  padding: 8px 18px;
  cursor: pointer;
  color: var(--admin-muted);
  font-family: ui-sans-serif, system-ui, sans-serif;
  font-size: 13px;
}
.nav-item:hover { background: var(--admin-accent-soft); color: var(--admin-accent-text); }
.nav-item.active {
  background: var(--admin-accent-soft);
  color: var(--admin-accent-text);
  border-left-color: var(--admin-accent);
  font-weight: 600;
}
.nav-item.danger { color: var(--admin-danger-text); }
.nav-item.danger:hover { background: color-mix(in srgb, var(--admin-danger) 12%, transparent); color: var(--admin-danger-text); }
.nav-item.danger.active { background: color-mix(in srgb, var(--admin-danger) 12%, transparent); border-left-color: var(--admin-danger); color: var(--admin-danger-text); }
.nav-divider {
  height: 1px;
  background: var(--admin-border);
  margin: 8px 18px;
}
.settings-content {
  flex: 1;
  overflow-y: auto;
  padding: 28px 36px;
  max-width: 720px;
}
@media (max-width: 699px) {
  .settings-tab { flex-direction: column; min-width: 0; min-height: 0; }
  .settings-nav {
    width: auto;
    flex-direction: row;
    overflow-x: auto;
    border-right: 0;
    border-bottom: 1px solid var(--admin-border);
    padding: 0 8px;
    gap: 4px;
  }
  .nav-item {
    flex: 0 0 auto;
    min-height: 44px;
    padding: 8px 12px;
    white-space: nowrap;
    border-left: 0;
    border-bottom: 2px solid transparent;
  }
  .nav-item.active { border-bottom-color: var(--admin-accent); }
  .nav-item.danger.active { border-bottom-color: var(--admin-danger); }
  .nav-divider { flex: 0 0 1px; height: 24px; margin: 10px 4px; }
  .settings-content { min-width: 0; max-width: none; padding: 16px 8px; }
}
</style>
