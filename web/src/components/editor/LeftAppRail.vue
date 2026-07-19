<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useAdminTheme } from '@/composables/useAdminTheme'
import type { AdminThemeMode } from '@/utils/admin-tokens'

defineProps<{
  saveState: 'saved' | 'dirty' | 'error'
  showPreview: boolean
  showRail: boolean
  focusModeAvailable: boolean
  userInitial: string
  showNavigator?: boolean
  navigatorOpen?: boolean
}>()

const emit = defineEmits<{
  'go-back': []
  'force-save': []
  'toggle-preview': []
  'toggle-rail': []
  'toggle-navigator': []
  'enter-focus': []
  'open-prefs': [e: MouseEvent]
  'open-avatar-menu': []
}>()

const { t } = useI18n()

const { mode, resolvedMode, setMode } = useAdminTheme()

// Auto → Light → Dark → Auto. Auto shows a contrast glyph; explicit
// modes show their literal icon so users can tell at a glance.
const THEME_CYCLE: AdminThemeMode[] = ['auto', 'light', 'dark']
const themeIcon = computed(() => ({
  auto:  'i-carbon-contrast',
  light: 'i-carbon-sun',
  dark:  'i-carbon-asleep',
}[mode.value]))
const themeTitle = computed(() => {
  if (mode.value === 'auto') {
    return t('editor.rail.theme.auto', { resolved: t(`editor.rail.theme.${resolvedMode.value}`) })
  }
  return t(`editor.rail.theme.${mode.value}`)
})
function cycleTheme() {
  const i = THEME_CYCLE.indexOf(mode.value)
  setMode(THEME_CYCLE[(i + 1) % THEME_CYCLE.length]!)
}
</script>

<template>
  <aside class="left-rail">
    <!-- Logo (decorative) -->
    <div class="logo" aria-hidden="true">S</div>

    <button
      data-testid="left-rail-back"
      class="rail-btn"
      :title="t('editor.rail.back')"
      :aria-label="t('editor.rail.back')"
      @click="emit('go-back')"
    >
      <div class="i-carbon-arrow-left text-lg"></div>
    </button>

    <div class="divider"></div>

    <!-- Save state dot — click to force save -->
    <button
      data-testid="left-rail-save-dot"
      class="rail-btn save-dot"
      :title="t(`editor.rail.saveDot.${saveState}`)"
      :aria-label="t(`editor.rail.saveDot.${saveState}`)"
      @click="emit('force-save')"
    >
      <span
        data-testid="left-rail-save-dot-indicator"
        class="dot"
        :class="{
          'bg-admin-success': saveState === 'saved',
          'bg-admin-warning': saveState === 'dirty',
          'bg-admin-danger': saveState === 'error',
        }"
      ></span>
    </button>

    <button
      data-testid="left-rail-preview"
      class="rail-btn"
      :class="{ active: showPreview }"
      :title="t('editor.rail.preview')"
      :aria-label="t('editor.rail.preview')"
      @click="emit('toggle-preview')"
    >
      <div class="i-carbon-view text-lg"></div>
    </button>

    <button
      data-testid="left-rail-rail"
      class="rail-btn"
      :class="{ active: showRail }"
      :title="t('editor.rail.outline')"
      :aria-label="t('editor.rail.outline')"
      @click="emit('toggle-rail')"
    >
      <div class="i-carbon-side-panel-open text-lg"></div>
    </button>

    <button
      v-if="showNavigator"
      data-testid="rail-navigator-toggle"
      class="rail-btn"
      :class="{ active: navigatorOpen }"
      :title="t('editor.rail.toggleNavigator')"
      :aria-label="t('editor.rail.toggleNavigator')"
      @click="emit('toggle-navigator')"
    >
      <div class="i-carbon-list-boxes text-lg"></div>
    </button>

    <button
      data-testid="left-rail-focus"
      class="rail-btn"
      :title="focusModeAvailable ? t('editor.rail.focus') : t('editor.rail.focusUnavailable')"
      :aria-label="focusModeAvailable ? t('editor.rail.focus') : t('editor.rail.focusUnavailable')"
      :aria-disabled="!focusModeAvailable"
      @click="focusModeAvailable && emit('enter-focus')"
    >
      <div class="i-carbon-maximize text-lg" :class="{ 'opacity-40': !focusModeAvailable }"></div>
    </button>

    <div class="flex-1"></div>

    <button
      data-testid="left-rail-theme"
      class="rail-btn"
      :title="themeTitle"
      :aria-label="themeTitle"
      @click="cycleTheme"
    >
      <div :class="themeIcon" class="text-lg"></div>
    </button>

    <button
      data-testid="left-rail-prefs"
      class="rail-btn"
      :title="t('editor.rail.prefs')"
      :aria-label="t('editor.rail.prefs')"
      @click="emit('open-prefs', $event)"
    >
      <div class="i-carbon-settings text-lg"></div>
    </button>

    <button
      data-testid="left-rail-avatar"
      class="rail-btn avatar-btn"
      :title="t('editor.rail.account')"
      :aria-label="t('editor.rail.account')"
      @click="emit('open-avatar-menu')"
    >
      <span class="avatar">{{ userInitial }}</span>
    </button>
  </aside>
</template>

<style scoped>
.left-rail {
  width: 52px;
  background: var(--admin-rail-bg);
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: 14px 0;
  gap: 4px;
  flex-shrink: 0;
}
.logo {
  width: 32px; height: 32px;
  background: var(--admin-accent); color: white;
  font-family: var(--admin-font-display);
  font-size: 16px; font-weight: 700;
  border-radius: 4px;
  display: flex; align-items: center; justify-content: center;
  margin-bottom: 16px;
}
.rail-btn {
  width: 36px; height: 36px;
  display: flex; align-items: center; justify-content: center;
  border: 1px solid transparent;
  background: transparent;
  color: var(--admin-rail-fg);
  border-radius: 4px;
  cursor: pointer;
  transition: background-color 0.12s, color 0.12s;
}
.rail-btn:hover { background: rgba(255,255,255,0.06); color: white; }
.rail-btn.active { background: rgba(140,176,232,0.15); color: white; }
.rail-btn[aria-disabled="true"] { cursor: not-allowed; }
.divider { width: 24px; height: 1px; background: rgba(255,255,255,0.1); margin: 6px 0; }
.save-dot .dot {
  width: 8px; height: 8px; border-radius: 50%;
}
.avatar {
  width: 26px; height: 26px; border-radius: 50%;
  background: linear-gradient(135deg, #d4a64a, #a06030);
  color: white;
  font-family: var(--admin-font-display);
  font-size: 12px; font-weight: 600;
  display: flex; align-items: center; justify-content: center;
}
</style>
