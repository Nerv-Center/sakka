<script setup lang="ts">
import { ref, computed, inject, watch, type Ref } from 'vue'
import { useI18n } from 'vue-i18n'
import ColorSeedInput from '@/components/ui/ColorSeedInput.vue'
import { useAdminTheme } from '@/composables/useAdminTheme'
import { useEditorTheme, type EditorThemeOverride } from '@/composables/useEditorTheme'
import {
  BG_PRESETS,
  type AdminThemeMode,
  type AdminRailStyle,
  type AdminFontDisplay,
  type AdminBgPreset,
} from '@/utils/admin-tokens'

const { t } = useI18n()
const {
  seed, mode, resolvedMode, railStyle, fontDisplay, bgPreset,
  setSeed, setMode, setRailStyle, setFontDisplay, setBgPreset, resetToDefaults,
} = useAdminTheme()
const { override: editorThemeOverride, setOverride: setEditorThemeOverride } = useEditorTheme()

const advancedOpen = ref(false)

const modeOptions: { value: AdminThemeMode; label: string }[] = [
  { value: 'auto', label: 'admin.theme.modeAuto' },
  { value: 'light', label: 'admin.theme.modeLight' },
  { value: 'dark', label: 'admin.theme.modeDark' },
]

const railOptions: { value: AdminRailStyle; label: string; desc: string }[] = [
  { value: 'dark', label: 'admin.theme.railDark', desc: 'admin.theme.railDarkDesc' },
  { value: 'follow', label: 'admin.theme.railFollow', desc: 'admin.theme.railFollowDesc' },
]

const editorThemeOptions: { value: EditorThemeOverride; label: string; desc: string }[] = [
  { value: 'auto',  label: 'admin.theme.editorAuto',  desc: 'admin.theme.editorAutoDesc' },
  { value: 'light', label: 'admin.theme.editorLight', desc: 'admin.theme.editorLightDesc' },
  { value: 'dark',  label: 'admin.theme.editorDark',  desc: 'admin.theme.editorDarkDesc' },
]

const fontDisplayOptions: { value: AdminFontDisplay; label: string; preview: string }[] = [
  { value: 'serif', label: 'admin.theme.fontSerif', preview: "'Source Serif 4', ui-serif, Georgia, serif" },
  { value: 'sans',  label: 'admin.theme.fontSans',  preview: "ui-sans-serif, system-ui, -apple-system, 'Segoe UI', Inter, sans-serif" },
]

// Expose for parent (EditorSettingsDialog) to pop the Advanced
// collapsible when search navigates to a setting nested inside it.
defineExpose({
  expandAdvanced: () => { advancedOpen.value = true },
})

// Search context provided by EditorSettingsDialog so this component
// can hide non-matching sections under an active filter and auto-pop
// the Advanced section when nested settings match.
interface SettingsSearchContext {
  isFiltering: Readonly<Ref<boolean>>
  matchingIds: Readonly<Ref<Set<string>>>
  isSettingVisible: (id: string) => boolean
}
const searchCtx = inject<SettingsSearchContext>('settingsSearchContext', {
  isFiltering: ref(false) as Readonly<Ref<boolean>>,
  matchingIds: ref(new Set<string>()) as Readonly<Ref<Set<string>>>,
  isSettingVisible: () => true,
})
const isSettingVisible = searchCtx.isSettingVisible

// Auto-expand Advanced when search matches a setting nested inside it,
// so the user can see the result land in place while typing — not only
// after clicking a result.
watch(
  () => searchCtx.isFiltering.value && (searchCtx.matchingIds.value.has('rail-style') || searchCtx.matchingIds.value.has('editor-theme')),
  (nested) => { if (nested) advancedOpen.value = true },
)

// Each entry's swatch shows the preset's bg / surface / border at a
// glance. 'auto' has no preset triple — render a small label instead.
const bgPresetOptions: { value: AdminBgPreset; label: string }[] = [
  { value: 'auto',  label: 'admin.theme.bgAuto' },
  { value: 'paper', label: 'admin.theme.bgPaper' },
  { value: 'slate', label: 'admin.theme.bgSlate' },
  { value: 'white', label: 'admin.theme.bgWhite' },
  { value: 'sepia', label: 'admin.theme.bgSepia' },
]

function bgPresetSwatchStyle(preset: AdminBgPreset) {
  const def = BG_PRESETS[preset]
  if (!def) return {}
  const triple = resolvedMode.value === 'dark' ? def.dark : def.light
  return {
    backgroundColor: triple.bg,
    borderColor: triple.border,
  }
}

// Debounced seed apply for picker drag responsiveness
let seedTimer: ReturnType<typeof setTimeout> | null = null
function handleSeedChange(hex: string) {
  if (seedTimer) clearTimeout(seedTimer)
  seedTimer = setTimeout(() => setSeed(hex), 100)
}
</script>

<template>
  <div class="appearance-settings">
    <!-- Mode -->
    <section class="group" data-setting-id="theme-mode" v-show="isSettingVisible('theme-mode')">
      <h3 class="group-label">{{ t('admin.theme.modeHeading') }}</h3>
      <div class="mode-options" role="radiogroup" :aria-label="t('admin.theme.modeHeading')">
        <label
          v-for="opt in modeOptions"
          :key="opt.value"
          class="mode-option"
          :class="{ active: mode === opt.value }"
        >
          <input
            type="radio"
            :checked="mode === opt.value"
            :value="opt.value"
            name="admin-theme-mode"
            @change="setMode(opt.value)"
          />
          <span>{{ t(opt.label) }}</span>
        </label>
      </div>
      <p class="hint">{{ t('admin.theme.modeCurrentlyResolved', { resolved: t(`admin.theme.mode${resolvedMode.charAt(0).toUpperCase() + resolvedMode.slice(1)}`) }) }}</p>
    </section>

    <!-- Seed -->
    <section class="group" data-setting-id="seed" v-show="isSettingVisible('seed')">
      <h3 class="group-label">{{ t('admin.theme.seedHeading') }}</h3>
      <ColorSeedInput
        :model-value="seed"
        @update:model-value="handleSeedChange"
      />
      <p class="hint">{{ t('admin.theme.seedHint') }}</p>
    </section>

    <!-- Background -->
    <section class="group" data-setting-id="bg-preset" v-show="isSettingVisible('bg-preset')">
      <h3 class="group-label">{{ t('admin.theme.bgHeading') }}</h3>
      <div class="bg-options" role="radiogroup" :aria-label="t('admin.theme.bgHeading')">
        <label
          v-for="opt in bgPresetOptions"
          :key="opt.value"
          class="bg-option"
          :class="{ active: bgPreset === opt.value }"
        >
          <input
            type="radio"
            :checked="bgPreset === opt.value"
            :value="opt.value"
            name="admin-bg-preset"
            @change="setBgPreset(opt.value)"
          />
          <span
            class="bg-swatch"
            :class="{ 'bg-swatch-auto': opt.value === 'auto' }"
            :style="bgPresetSwatchStyle(opt.value)"
          >
            <span v-if="opt.value === 'auto'" class="bg-swatch-auto-label">auto</span>
          </span>
          <span class="bg-label">{{ t(opt.label) }}</span>
        </label>
      </div>
      <p class="hint">{{ t('admin.theme.bgHint') }}</p>
    </section>

    <!-- Display font -->
    <section class="group" data-setting-id="font-display" v-show="isSettingVisible('font-display')">
      <h3 class="group-label">{{ t('admin.theme.fontHeading') }}</h3>
      <div class="font-options" role="radiogroup" :aria-label="t('admin.theme.fontHeading')">
        <label
          v-for="opt in fontDisplayOptions"
          :key="opt.value"
          class="font-option"
          :class="{ active: fontDisplay === opt.value }"
        >
          <input
            type="radio"
            :checked="fontDisplay === opt.value"
            :value="opt.value"
            name="admin-font-display"
            @change="setFontDisplay(opt.value)"
          />
          <span class="font-sample" :style="{ fontFamily: opt.preview }">Aa</span>
          <span class="font-label">{{ t(opt.label) }}</span>
        </label>
      </div>
      <p class="hint">{{ t('admin.theme.fontHint') }}</p>
    </section>

    <!-- Advanced (collapsible). Hidden during filtering when neither
         nested setting matches, so users don't see a stranded toggle. -->
    <section class="group" v-show="isSettingVisible('rail-style') || isSettingVisible('editor-theme')">
      <button class="advanced-toggle" @click="advancedOpen = !advancedOpen">
        <span class="i-carbon-chevron-right" :class="{ rotated: advancedOpen }"></span>
        {{ t('admin.theme.advanced') }}
      </button>
      <div v-if="advancedOpen" class="advanced-content">
        <div v-show="isSettingVisible('rail-style')" data-setting-id="rail-style">
        <h4 class="sub-label">{{ t('admin.theme.railStyleHeading') }}</h4>
        <div class="rail-options" role="radiogroup" :aria-label="t('admin.theme.railStyleHeading')">
          <label
            v-for="opt in railOptions"
            :key="opt.value"
            class="rail-option"
            :class="{ active: railStyle === opt.value }"
          >
            <input
              type="radio"
              :checked="railStyle === opt.value"
              :value="opt.value"
              name="admin-rail-style"
              @change="setRailStyle(opt.value)"
            />
            <div>
              <div class="rail-option-label">{{ t(opt.label) }}</div>
              <div class="rail-option-desc">{{ t(opt.desc) }}</div>
            </div>
          </label>
        </div>
        </div>

        <div v-show="isSettingVisible('editor-theme')" data-setting-id="editor-theme">
        <h4 class="sub-label">{{ t('admin.theme.editorThemeHeading') }}</h4>
        <div class="rail-options" role="radiogroup" :aria-label="t('admin.theme.editorThemeHeading')">
          <label
            v-for="opt in editorThemeOptions"
            :key="opt.value"
            class="rail-option"
            :class="{ active: editorThemeOverride === opt.value }"
          >
            <input
              type="radio"
              :checked="editorThemeOverride === opt.value"
              :value="opt.value"
              name="editor-theme-override"
              @change="setEditorThemeOverride(opt.value)"
            />
            <div>
              <div class="rail-option-label">{{ t(opt.label) }}</div>
              <div class="rail-option-desc">{{ t(opt.desc) }}</div>
            </div>
          </label>
        </div>
        </div><!-- /editor-theme wrapper -->
      </div>
    </section>

    <!-- Reset -->
    <button class="reset-btn" @click="resetToDefaults">
      {{ t('admin.theme.reset') }}
    </button>
  </div>
</template>

<style scoped>
.appearance-settings { display: flex; flex-direction: column; gap: 22px; padding: 4px 0; }
.group { display: flex; flex-direction: column; gap: 10px; }
.group-label {
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 10px;
  letter-spacing: 0.14em;
  text-transform: uppercase;
  color: var(--admin-muted);
  margin: 0 0 4px;
}
.sub-label {
  font-size: 12px;
  font-weight: 600;
  color: var(--admin-fg);
  margin: 0 0 6px;
}
.mode-options, .rail-options { display: flex; flex-direction: column; gap: 6px; }
.bg-options {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(78px, 1fr));
  gap: 6px;
}
.bg-option {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 8px;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  cursor: pointer;
  font-size: 11px;
  color: var(--admin-fg);
  transition: border-color 0.12s, background-color 0.12s;
}
.bg-option:hover { border-color: var(--admin-accent); }
.bg-option.active { border-color: var(--admin-accent); background: var(--admin-accent-soft); color: var(--admin-accent); font-weight: 500; }
.bg-option input { display: none; }
.bg-swatch {
  width: 100%;
  height: 32px;
  border: 1px solid var(--admin-border);
  border-radius: 3px;
}
.bg-swatch-auto {
  background: linear-gradient(135deg, #f7f7f9 0%, #f9f7f7 50%, #f7f9f7 100%); /* theme-token-allow: decorative near-white gradient */
  display: flex;
  align-items: center;
  justify-content: center;
}
.bg-swatch-auto-label {
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 9px;
  color: #5b6b7a; /* theme-token-allow: fixed dark label on the always-light AUTO preview swatch */
  text-transform: uppercase;
  letter-spacing: 0.06em;
}
.bg-label { line-height: 1; }
.font-options { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; }
.font-option {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  cursor: pointer;
  font-size: 13px;
  color: var(--admin-fg);
  transition: border-color 0.12s, background-color 0.12s;
}
.font-option:hover { border-color: var(--admin-accent); background: var(--admin-accent-soft); }
.font-option.active { border-color: var(--admin-accent); background: var(--admin-accent-soft); color: var(--admin-accent); font-weight: 500; }
.font-option input { margin: 0; }
.font-sample { font-size: 22px; line-height: 1; min-width: 30px; text-align: center; color: var(--admin-fg); }
.font-option.active .font-sample { color: var(--admin-accent); }
.font-label { font-size: 12px; }
.mode-option, .rail-option {
  display: flex;
  gap: 10px;
  align-items: flex-start;
  padding: 8px 12px;
  border: 1px solid var(--admin-border);
  border-radius: 4px;
  cursor: pointer;
  font-size: 13px;
  color: var(--admin-fg);
  transition: border-color 0.12s, background-color 0.12s;
}
.mode-option:hover, .rail-option:hover { border-color: var(--admin-accent); background: var(--admin-accent-soft); }
.mode-option.active, .rail-option.active { border-color: var(--admin-accent); background: var(--admin-accent-soft); color: var(--admin-accent); font-weight: 500; }
.mode-option input, .rail-option input { margin-top: 1px; }
.rail-option-label { font-size: 13px; }
.rail-option-desc { font-size: 11px; color: var(--admin-muted); margin-top: 2px; }
.hint { font-size: 11px; color: var(--admin-muted); margin: 4px 0 0; font-style: italic; }
.advanced-toggle {
  background: transparent;
  border: none;
  color: var(--admin-muted);
  cursor: pointer;
  font-size: 12px;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 6px 0;
  font-family: ui-sans-serif, system-ui, sans-serif;
}
.advanced-toggle:hover { color: var(--admin-accent); }
.advanced-toggle .i-carbon-chevron-right { transition: transform 0.12s; font-size: 12px; }
.advanced-toggle .i-carbon-chevron-right.rotated { transform: rotate(90deg); }
.advanced-content { padding: 10px 0 0 18px; display: flex; flex-direction: column; gap: 10px; }
.reset-btn {
  align-self: flex-start;
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  color: var(--admin-muted);
  padding: 6px 14px;
  border-radius: 3px;
  font-size: 11px;
  cursor: pointer;
  font-family: ui-sans-serif, system-ui, sans-serif;
}
.reset-btn:hover { background: var(--admin-accent-soft); color: var(--admin-accent); }
</style>
