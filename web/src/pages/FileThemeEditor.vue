<script lang="ts">
// Pure predicate for the background override banner (and Clear action): a
// scope counts as "overridden" when its effect is non-default OR it carries a
// backdrop with media — a backdrop-only override never touches bgEffect, so
// checking the effect alone under-reports overrides. Visibility is deliberately
// NOT part of the test: a hidden-but-populated backdrop is still a persisted
// override row that whole-object-shadows the inherited background, so it must
// stay clearable from the banner (matches the composable's persistence rule).
// Lives in a plain <script> block (not <script setup>, which may not contain
// runtime ES exports) so it stays importable and unit-testable.
import { backdropHasMedia, type BackdropConfig } from '@/composables/useThemePageScope'

export function isBgOverridden(effect: string, backdrop: BackdropConfig | null): boolean {
  return effect !== 'none' || backdropHasMedia(backdrop)
}
</script>

<script setup lang="ts">
import EmptyState from '@/components/ui/EmptyState.vue'
import { patchPreview } from '@/composables/previewBridge'
import { ref, reactive, computed, nextTick, watch } from 'vue'
import { useRoute } from 'vue-router'
import { ChromePicker } from 'vue-color'
import 'vue-color/style.css'
import {
  getThemeFile, updateThemeFile, triggerBuild, getComponentConfig, updateComponentConfig,
  getThemeTokens, putThemeTokens, getThemeStructure, putThemeStructure,
  type ThemeManifest, type StructureVariant, type ThemeScope,
} from '@/api/client'
import ColorScopeOverview from '@/components/ui/ColorScopeOverview.vue'
import type { ColorGroup } from '@/components/ui/ColorScopeOverview.vue'
import ColorScopeDetail from '@/components/ui/ColorScopeDetail.vue'
import { colorToHex, editableVarGroups, varLabel, TOKEN_VAR_GROUPS, VAR_GROUPS } from '@/utils/css-vars'
import { optionLabel } from '@/utils/option-label'
import ColorSeedInput from '@/components/ui/ColorSeedInput.vue'
import { tokensToCss, cssVarsToTokenPaths, fullOverrideSet } from '@/utils/tokens-to-css'
import { useSaveState } from '@/composables/useSaveState'
import { useLeaveGuard } from '@/composables/useLeaveGuard'
import LeavePrompt from '@/components/ui/LeavePrompt.vue'
import { usePageLoad } from '@/composables/usePageLoad'
import { useColorPicker } from '@/composables/useColorPicker'
import { useThemeFonts } from '@/composables/useThemeFonts'
import { useThemeVars } from '@/composables/useThemeVars'
import { useThemePageScope } from '@/composables/useThemePageScope'
import { useTokenScope } from '@/composables/useTokenScope'
import MediaPickerModal from '@/components/MediaPickerModal.vue'
import { mediaStylesheetUrl } from '@/composables/useMediaUrls'
import VarFieldList from '@/components/theme/VarFieldList.vue'
import FontManager from '@/components/theme/FontManager.vue'
import ManifestField, { type ManifestFieldSpec } from '@/components/theme/ManifestField.vue'
import BackgroundPanel from '@/components/theme/BackgroundPanel.vue'
import BodyPanel from '@/components/theme/BodyPanel.vue'
import DecorationPanel from '@/components/theme/DecorationPanel.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import UiEditor from '@/components/ui/UiEditor.vue'
import type { UiEditorGroup } from '@/components/ui/UiEditor.vue'
import EditorToolbarNav from '@/components/ui/EditorToolbarNav.vue'
import FixturePreview from '@/components/ui/FixturePreview.vue'
import { useI18n } from 'vue-i18n'
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'

// Local alias matching SearchSelect's internal OptionRecord type.
type OptionRecord = Record<string, string | number | boolean | null | undefined>

const { t } = useI18n()
const { t: publishText } = usePageEditorI18n()

const props = withDefaults(defineProps<{
  // Token mode: edit a manifest-driven theme via token overrides instead of a
  // style.css file. The rich UI is identical; only the data source/sink change
  // (load a virtual stylesheet from the tokens, save diffed overrides).
  tokenMode?: boolean
  manifest?: ThemeManifest | null
}>(), {
  tokenMode: false,
  manifest: null,
})

const route = useRoute()

const themeSlug = route.params.slug as string

// --- Read-only mode for the built-in default theme ---
// Token overrides are editable even for themes whose *files* are read-only
// (token themes own no style.css), so token mode is never read-only.
const isReadOnly = computed(() => !props.tokenMode && themeSlug === 'vanilla-base')

// Whether the manifest declares structural switches (terminal: chrome/prompts/
// scanlines). Drives the extra "Structure" group + config section in token mode.
const structureEntries = computed<[string, StructureVariant][]>(() =>
  props.tokenMode ? Object.entries(props.manifest?.structure ?? {}) : [],
)
const hasStructure = computed(() => structureEntries.value.length > 0)

// --- Shared state ---
const building = ref(false)
const { saving, saveStatus, error, save: doSave } = useSaveState()
// A token publish writes tokens, structure and page scope one after another,
// and each write is live at once. Set when a write lands before a later one
// fails; cleared when a publish completes.
const partlyLive = ref(false)
const fixtureRef = ref<InstanceType<typeof FixturePreview> | null>(null)
const previewRef = computed(() => fixtureRef.value?.previewRef ?? null)
const editMode = ref<'light' | 'dark'>('light')

// --- Color picker (shared composable) ---
const { openPicker, pickerPanel, togglePicker, handlePickerChange } = useColorPicker()

// --- Media picker ---
const mediaPickerVar = ref<string | null>(null)

// --- Theme vars (CSS file, parsing, updating, background helpers) ---
const tv = useThemeVars(isReadOnly, editMode, previewRef)

// --- Fonts ---
const fonts = useThemeFonts(themeSlug, tv.currentFontVar, tv.updateCssVar)

// --- Per-scope bg effects, card style, decoration layers ---
const ps = useThemePageScope(themeSlug)

// --- Token scope (token + structure overrides: site-wide / homepage / a space).
// Only meaningful in token mode; drives which scope load/save target. ---
const tscope = useTokenScope(themeSlug)

// --- Token mode state ---
// Original resolved token values, keyed by token path (the save baseline).
const tokenOriginals = ref<Record<string, string>>({})
// Dark-mode parallels: resolved dark values + the loaded light/dark override
// deltas. The full-set save (below) sends the complete override set per mode, so
// the backend's "replace" can't drop overrides left untouched this session.
const tokenDarkOriginals = ref<Record<string, string>>({})
const loadedLightOverrides = ref<Record<string, string>>({})
const loadedDarkOverrides = ref<Record<string, string>>({})
// CSS var name (bare, no `--`) -> token path, for mapping changed vars on save.
const varNameToPath = ref<Record<string, string>>({})

// Structure: resolved values + this scope's overrides + dirty baseline. Edited
// in memory and injected onto the preview body live; persisted in the token save.
const structureValues = reactive<Record<string, string>>({})
const structureOverrides = reactive<Record<string, string>>({})
// Loaded baselines (serialized), for dirty tracking and Reset. `values` is the
// full resolved set (defaults + overrides); `overrides` is the explicit subset.
const structureValuesOriginal = ref('{}')
const structureOriginal = ref('{}')
const isStructureDirty = computed(
  () => JSON.stringify(structureOverrides) !== structureOriginal.value,
)

/** Set `data-<key>` on the preview body so the theme's neutralizers respond. */
function applyStructure(key: string, val: string) {
  patchPreview(previewRef.value, { bodyData: { [key]: val } })
}

function injectAllStructure() {
  for (const [key, val] of Object.entries(structureValues)) applyStructure(key, val)
}

function structureChecked(key: string): boolean {
  return structureValues[key] !== 'off'
}

function structureSelectValue(key: string, variant: StructureVariant): string {
  const cur = structureValues[key] ?? ''
  const opts = variant.options ?? []
  return opts.includes(cur) ? cur : (opts[0] ?? '')
}

function onEditStructure(key: string, val: string) {
  structureValues[key] = val
  structureOverrides[key] = val
  applyStructure(key, val)
}

// --- Color picker ---
function openPickerAt(name: string, event: MouseEvent) {
  if (isReadOnly.value) return
  togglePicker(name, event.currentTarget as HTMLElement)
}

const pickerVar = computed(() => {
  if (!openPicker.value) return null
  return tv.cssVars.value.find(v => v.name === openPicker.value) ?? null
})

const pickerColor = computed(() => {
  if (!pickerVar.value) return '#000000'
  return colorToHex(tv.resolveVarRef(pickerVar.value.value))
})

// --- Groups ---
const activeGroup = ref('colors')
const editorRef = ref<InstanceType<typeof UiEditor> | null>(null)

// The toolbar always uses the unified token scope selector. File-mode themes
// don't support per-scope bg/deco overrides, so the selector is hidden there.
const toolbarScopeIcon = computed(
  () => tscope.options.value.find(o => o.value === tscope.scope.value)?.icon ?? 'i-carbon-earth',
)

const STRUCTURE_GROUP: UiEditorGroup = {
  key: 'structure',
  label: 'Structure',
  icon: 'i-carbon-cube',
}

const LAYOUT_GROUP: UiEditorGroup = {
  key: 'layout',
  label: 'Layout',
  icon: 'i-carbon-ruler',
}

// token path -> CSS var name (the inverse of varNameToPath), so a manifest
// [editable] entry can find the var it drives.
const pathToVar = computed<Record<string, string>>(() => {
  const m: Record<string, string> = {}
  for (const [varName, path] of Object.entries(varNameToPath.value)) m[path] = varName
  return m
})

/** Live value of a CSS var (bare name), or '' if absent. */
function varValue(name: string): string {
  return tv.cssVars.value.find(v => v.name === name)?.value ?? ''
}

// The manifest's [editable] tokens under the given path namespaces, each paired
// with the var it drives + its declared control. This renders proper
// selects/sliders (not text boxes), and only *curated* tokens show — never the
// whole token vocabulary.
function manifestFields(prefixes: string[], exclude: string[] = []): ManifestFieldSpec[] {
  if (!props.tokenMode) return []
  const editable = props.manifest?.editable ?? {}
  const out: ManifestFieldSpec[] = []
  for (const [path, spec] of Object.entries(editable)) {
    if (exclude.includes(path)) continue
    if (!prefixes.some(p => path.startsWith(p))) continue
    const varName = pathToVar.value[path]
    if (varName) out.push({ varName, label: spec.label || path, spec })
  }
  return out
}

// Type tab gets the type.* + ornament.* controls (font-body is owned by the
// rich font picker above them); Layout tab gets the dimension.* controls.
// color.* stays with the Colours tab + scoping.
const typeFields = computed(() => manifestFields(['type.', 'ornament.'], ['type.font-body']))
const dimensionFields = computed(() => manifestFields(['dimension.']))

// Token mode appends a Layout group when the theme declares dimension tokens,
// and a Structure group when it declares structural variants.
const editorGroups = computed<UiEditorGroup[]>(() => {
  const groups: UiEditorGroup[] = editableVarGroups(ps.visibleGroups.value, props.tokenMode)
  if (dimensionFields.value.length) groups.push(LAYOUT_GROUP)
  if (hasStructure.value) groups.push(STRUCTURE_GROUP)
  return groups
})

const activeGroupVars = computed(() =>
  tv.activeGroupVars(
    activeGroup.value,
    editorRef.value?.filterText ?? '',
    props.tokenMode ? TOKEN_VAR_GROUPS : VAR_GROUPS,
  ),
)

// --- Color drill-down state ---
const colorDrillGroup = ref<string | null>(null)
const colorOverview = ref<InstanceType<typeof ColorScopeOverview> | null>(null)
const colorDetail = ref<InstanceType<typeof ColorScopeDetail> | null>(null)

// Each view replaces the other, and with it the button that had the focus.
async function openColorGroup(name: string) {
  colorDrillGroup.value = name
  await nextTick()
  colorDetail.value?.focusBack()
}
async function closeColorGroup() {
  const name = colorDrillGroup.value
  colorDrillGroup.value = null
  await nextTick()
  if (name) colorOverview.value?.focusGroup(name)
}

/** Known component color fields — matches the Rust KeyDef registry. */
const COMPONENT_COLOR_FIELDS: Record<string, { label: string; fields: { key: string; label: string }[] }> = {
  spoiler: { label: 'Spoiler', fields: [
    { key: 'placeholder_bg', label: 'Placeholder background' },
    { key: 'placeholder_fg', label: 'Placeholder text' },
  ]},
  compare: { label: 'Compare', fields: [
    { key: 'handle_color', label: 'Handle' },
  ]},
}

const componentColors = ref<Record<string, Record<string, string>>>({})

async function loadComponentColors() {
  for (const [name] of Object.entries(COMPONENT_COLOR_FIELDS)) {
    try {
      componentColors.value[name] = (await getComponentConfig(name, themeSlug)).values
    } catch { /* ignore — no overrides */ }
  }
}

const colorGroups = computed<ColorGroup[]>(() => {
  const groups: ColorGroup[] = []

  // Site colors — from CSS variables
  const siteColors = activeGroupVars.value
    .filter(v => v.kind === 'color')
    .map(v => ({ name: v.name, label: varLabel(v.name), value: v.value }))
  if (siteColors.length) {
    groups.push({ name: 'site', label: 'Site', colors: siteColors })
  }

  // Component colors
  for (const [compName, def] of Object.entries(COMPONENT_COLOR_FIELDS)) {
    const cfg = componentColors.value[compName]
    if (!cfg) continue
    const colors = def.fields.map(f => ({
      name: `${compName}.${f.key}`,
      label: f.label,
      value: cfg[f.key] ?? '',
    })).filter(c => c.value)
    if (colors.length) {
      groups.push({ name: `component.${compName}`, label: def.label, colors })
    }
  }

  return groups
})

async function handleColorScopeChange(name: string, value: string) {
  // Site CSS variable
  if (!name.includes('.')) {
    tv.updateCssVar(name, value)
    return
  }
  // Component color — write only the edited field (writing the whole
  // resolved map would turn every theme default into an override).
  const [compName, field] = name.split('.')
  if (compName && field) {
    const st = await updateComponentConfig(compName, { set: { [field]: value } }, themeSlug)
    componentColors.value[compName] = st.values
  }
}

// --- Computed ---
const isDirty = computed(() =>
  tv.isFileDirty.value || ps.isBgDirty.value || ps.isDecoDirty.value || isStructureDirty.value,
)

// Current token scope (convenience alias for readability in the template)
const currentScope = computed(() => tscope.scope.value)

// True when the current scope carries ANY background override (effect or
// backdrop) relative to site-wide defaults. A backdrop-only override never
// touches bgEffect, so the override/inherit banner (and what Clear resets)
// must check both.
const hasBgOverride = computed(() => isBgOverridden(ps.bgEffect.value.effect, ps.backdrop.value))

/** Clears both halves of a scope's background override so the banner falls
 *  back to "Inheriting from site-wide". */
function clearBgOverride() {
  ps.bgEffect.value = { ...ps.DEFAULT_BG_EFFECT }
  ps.backdrop.value = null
  // Also drop any reader-only extras so a legacy key can't resurrect the row and
  // shadow the inherited background after the user clicked Clear.
  ps.bgExtras.value = {}
}

// --- Token + structure load for a scope ---
// Re-runnable: switching the scope selector reloads the editor model against
// that scope's resolved values + stored overrides. Structure keys are cleared
// first so a switch doesn't leak the previous scope's variants.
async function loadTokens(scope: ThemeScope) {
  const t = await getThemeTokens(themeSlug, scope)
  tv.loadContent(tokensToCss(t.values, t.cssVars, t.darkValues))
  tv.initSeedFromAccent()
  tokenOriginals.value = { ...t.values }
  tokenDarkOriginals.value = { ...(t.darkValues ?? {}) }
  loadedLightOverrides.value = { ...(t.overrides ?? {}) }
  loadedDarkOverrides.value = { ...(t.darkOverrides ?? {}) }
  varNameToPath.value = cssVarsToTokenPaths(t.cssVars)
  // Mark cssString vars (e.g. the ornament glyph) so the live preview quotes
  // them — the editor model stays raw so saves round-trip cleanly. Guarded
  // with `?? []` because a not-yet-rebuilt backend omits the field.
  tv.cssStrings.value = new Set((t.cssStrings ?? []).map(v => v.replace(/^--/, '')))

  // Structure variants (e.g. terminal chrome/prompts/scanlines), if declared.
  if (hasStructure.value) {
    const s = await getThemeStructure(themeSlug, scope)
    for (const k of Object.keys(structureValues)) delete structureValues[k]
    for (const k of Object.keys(structureOverrides)) delete structureOverrides[k]
    Object.assign(structureValues, s.values)
    Object.assign(structureOverrides, s.overrides)
    structureValuesOriginal.value = JSON.stringify(s.values)
    structureOriginal.value = JSON.stringify(structureOverrides)
  }
}

// Leaving the editor, or switching the edited scope, with unsaved edits asks
// first: Stay, Discard, or Save.
const leave = useLeaveGuard({ isDirty: () => isDirty.value, save })

// Scope-switch handling. `scopeReady` gates out the initial programmatic set
// (loaded explicitly below); `suppressScopeWatch` lets the selector go back
// without re-triggering a reload. With unsaved edits the selector goes back to
// the edited scope while the prompt is open, so Save writes the edits to the
// scope they belong to; on Discard or a successful save it moves on.
let scopeReady = false
// True while a scope switch reloads the controls; an edit made meanwhile
// would be overwritten by the load.
const scopeLoading = ref(false)
let suppressScopeWatch = false
let scopeSwitchConfirmed = false
watch(() => tscope.scope.value, async (newScope, oldScope) => {
  if (suppressScopeWatch) { suppressScopeWatch = false; return }
  if (!scopeReady || newScope === oldScope) return
  if (isDirty.value && !scopeSwitchConfirmed) {
    suppressScopeWatch = true
    tscope.scope.value = oldScope
    if (await leave.confirmLeave()) {
      scopeSwitchConfirmed = true
      tscope.scope.value = newScope
    }
    return
  }
  scopeSwitchConfirmed = false
  scopeLoading.value = true
  try {
    await Promise.all([loadTokens(newScope), ps.loadForScope(newScope)])
  } finally {
    scopeLoading.value = false
  }
  refreshPreview()
})

// --- Load ---
const { loading } = usePageLoad(async () => {
  if (props.tokenMode) {
    // Feed the rich editor a virtual stylesheet synthesised from the token
    // values; its whole UI (colour scoping, seed, type, panels) then works
    // against these CSS vars. On save we diff the vars back to overrides.
    await tscope.loadScopes()
    // Honour a `?scope=` deep link (e.g. the customization map's Edit button),
    // otherwise start site-wide. Set before `scopeReady` so the watch ignores it.
    if (route.query.scope) tscope.setScope(String(route.query.scope))
    await Promise.all([
      loadTokens(tscope.scope.value),
      ps.loadForScope(tscope.scope.value),
    ])
    scopeReady = true

    // Fonts are file-based (FontManager uploads into the theme dir); a token
    // theme owns no such dir, so the upload UI is skipped. Component colours
    // and page-scope settings still apply.
    await loadComponentColors()
  } else {
    const styleFile = await getThemeFile(themeSlug, 'static/style.css')
    tv.loadContent(styleFile.content)
    tv.initSeedFromAccent()

    await fonts.loadFonts()
    await loadComponentColors()
    await ps.loadForScope('default')
    fonts.ensureFontsLoaded()
  }

  try {
    await ps.loadCardStyle()
  } catch {
    // Non-critical
  }
}, error)

watch(editMode, () => {
  openPicker.value = null
  tv.syncPreviewMode()
})

watch(activeGroup, () => {
  // Auto-switch preview to homepage when entering Background tab
  // Don't override the preview tab when switching panels — respect the user's selection
})

// --- Save ---
/** Saves the edits; resolves whether the save succeeded. */
function save(): Promise<boolean> {
  if (isReadOnly.value) return Promise.resolve(false)
  if (props.tokenMode) return saveTokens()
  return doSave(async () => {
    building.value = true
    try {
      await updateThemeFile(themeSlug, 'static/style.css', tv.fileContent.value)
      tv.markSaved()
      await ps.saveForScope('default')
      await triggerBuild()
      refreshPreview()
    } finally {
      building.value = false
    }
  })
}

// Token-mode save: diff the current CSS vars against the loaded originals, map
// each changed var name back to its token path, and persist as overrides plus
// any structure changes. No triggerBuild — token + structure overrides apply
// live (preview injection) and resolve server-side at render time.
function saveTokens(): Promise<boolean> {
  return doSave(async () => {
    // Full override set per mode: keep every originally-overridden path (at its
    // current value) plus any var changed from its loaded value. Sending the full
    // set rather than a diff makes the backend's replace correct — sequential
    // saves can't drop earlier overrides, and an untouched mode re-sends its own
    // set instead of being wiped.
    const light = fullOverrideSet(tv.cssVarsLight.value, varNameToPath.value, loadedLightOverrides.value, tokenOriginals.value)
    const dark = fullOverrideSet(tv.cssVarsDark.value, varNameToPath.value, loadedDarkOverrides.value, tokenDarkOriginals.value)

    if (
      JSON.stringify(light) !== JSON.stringify(loadedLightOverrides.value) ||
      JSON.stringify(dark) !== JSON.stringify(loadedDarkOverrides.value)
    ) {
      await putThemeTokens(themeSlug, { light, dark }, tscope.scope.value)
      partlyLive.value = true
      loadedLightOverrides.value = light
      loadedDarkOverrides.value = dark
      tv.markSaved()
    }

    if (isStructureDirty.value) {
      await putThemeStructure(themeSlug, { ...structureOverrides }, tscope.scope.value)
      partlyLive.value = true
      structureOriginal.value = JSON.stringify(structureOverrides)
      structureValuesOriginal.value = JSON.stringify(structureValues)
    }

    await ps.saveForScope(tscope.scope.value)
    partlyLive.value = false
  })
}

function refreshPreview() {
  fixtureRef.value?.renderPreview()
  // syncPreviewMode is called via @loaded event after the double-buffer swap
}

// The preview iframe rebuilds on tab switch / refresh, so re-apply everything
// it can't carry across the swap: the CSS vars (via syncPreviewMode) and, in
// token mode, the structure body attributes.
function onPreviewLoaded() {
  tv.syncPreviewMode()
  if (props.tokenMode && hasStructure.value) injectAllStructure()
}

function resetAll() {
  tv.resetAll(onPreviewLoaded)
  if (props.tokenMode && hasStructure.value) {
    // Revert structure (resolved values + overrides) to the loaded baselines
    // and re-apply to the preview body.
    const baseOverrides = JSON.parse(structureOriginal.value) as Record<string, string>
    const baseValues = JSON.parse(structureValuesOriginal.value) as Record<string, string>
    for (const k of Object.keys(structureOverrides)) delete structureOverrides[k]
    Object.assign(structureOverrides, baseOverrides)
    for (const k of Object.keys(structureValues)) delete structureValues[k]
    Object.assign(structureValues, baseValues)
    injectAllStructure()
  }
}

</script>

<template>
  <!-- Loading -->
  <template v-if="loading">
    <div class="px-8 py-5 bg-admin-surface border-b border-admin-border shrink-0">
      <h1 class="text-xl font-semibold text-admin-fg">{{ t('pages.fileThemeEditor.loading') }}</h1>
    </div>
    <div class="flex-1 flex items-center justify-center">
      <span class="text-sm text-admin-muted">{{ t('pages.fileThemeEditor.loadingTheme') }}</span>
    </div>
  </template>

  <template v-else>
    <!-- Read-only banner -->
    <div v-if="isReadOnly" class="px-6 py-2 bg-admin-warning-soft text-admin-warning-text text-sm border-b border-admin-warning-border flex items-center gap-2 shrink-0">
      <div class="i-carbon-information text-base"></div>
      {{ t('pages.fileThemeEditor.readOnlyBanner') }}
    </div>

    <!-- Error -->
    <div v-if="error" class="px-6 py-2 bg-admin-danger-soft text-admin-danger-text text-sm border-b border-admin-danger-border flex items-center gap-2 shrink-0">
      {{ error }}
      <button class="ml-auto text-admin-danger-text hover:underline bg-transparent border-none cursor-pointer text-xs" @click="error = ''">{{ t('pages.fileThemeEditor.dismiss') }}</button>
    </div>

    <UiEditor
      ref="editorRef"
      :groups="editorGroups"
      v-model:activeGroup="activeGroup"
      :read-only="isReadOnly"
      :is-dirty="isDirty"
      :saving="saving"
      :save-status="saveStatus"
      :partly-live="partlyLive"
      :building="building"
      :busy="scopeLoading"
      publishes
      :hide-config="false"
      @save="save"
      @reset="resetAll"
      @refresh-preview="refreshPreview"
    >
      <template #toolbar-start>
        <EditorToolbarNav
          :back-label="themeSlug"
          :back-to="`/admin/themes/${themeSlug}`"
          title=""
          :badge="isReadOnly ? t('pages.fileThemeEditor.builtInBadge') : undefined"
          :badge-icon="isReadOnly ? 'i-carbon-locked' : undefined"
        >
          <div class="w-px h-5 bg-admin-border mx-1.5"></div>
        </EditorToolbarNav>

        <!-- Light / Dark toggle. File themes always show it; token themes show it
             once they expose a dark palette (dark-valued tokens) to edit. -->
        <div v-if="!tokenMode || tv.cssVarsDark.value.length > 0" class="flex items-center rounded-md ring-1 ring-admin-border overflow-hidden">
          <button
            class="px-2.5 py-1 text-xs border-none cursor-pointer transition-colors focus-visible:-outline-offset-2"
            :class="editMode === 'light'
              ? 'bg-admin-accent-soft text-admin-accent-text font-medium'
              : 'bg-admin-surface text-admin-muted hover:text-admin-fg'"
            @click="editMode = 'light'"
          >
            <div class="i-carbon-sun inline-block text-sm align-middle mr-0.5"></div>
            {{ t('pages.fileThemeEditor.light') }}
          </button>
          <button
            class="px-2.5 py-1 text-xs border-none cursor-pointer transition-colors focus-visible:-outline-offset-2"
            :class="editMode === 'dark'
              ? 'bg-admin-rail-bg text-white font-medium [--admin-focus-ring:var(--admin-rail-fg)]'
              : 'bg-admin-surface text-admin-muted hover:text-admin-fg'"
            @click="editMode = 'dark'"
          >
            <div class="i-carbon-moon inline-block text-sm align-middle mr-0.5"></div>
            {{ t('pages.fileThemeEditor.dark') }}
          </button>
        </div>

        <!-- Scope: unified token scope selector (default / homepage / space.*).
             Only shown in token mode — file-mode themes have no scope concept. -->
        <SearchSelect
          v-if="tokenMode"
          v-model="tscope.scope.value"
          :options="(tscope.options.value as unknown as OptionRecord[])"
          label-key="label"
          value-key="value"
          icon-key="icon"
          :icon="toolbarScopeIcon"
          :placeholder="t('pages.fileThemeEditor.placeholderSiteWide')"
          :clearable="false"
        />
      </template>

      <template #preview>
        <FixturePreview
          ref="fixtureRef"
          :theme="themeSlug"
          :bg-effect="ps.bgEffect.value.effect !== 'none' ? { ...ps.bgEffect.value, target: 'body' } : null"
          :card-style="ps.cardStyle.value"
          :deco-layers="ps.decoLayers.value"
          :bg-image="tv.previewBgImage.value"
          mode-controlled
          class="flex-1"
          @loaded="onPreviewLoaded"
        />
      </template>

      <template #config>
        <!-- Typography panel -->
        <div v-if="activeGroup === 'typography'">
          <div class="flex items-center gap-1 mb-2">
            <button
              class="px-2 py-1 text-xs rounded-md border-none cursor-pointer transition-colors"
              :class="fonts.fontPanelTab.value === 'select'
                ? 'bg-admin-accent-soft text-admin-accent-text font-medium'
                : 'bg-transparent text-admin-muted hover:text-admin-fg hover:bg-admin-accent-soft'"
              @click="fonts.fontPanelTab.value = 'select'"
            >{{ t('pages.fileThemeEditor.tabSelect') }}</button>
            <button
              class="px-2 py-1 text-xs rounded-md border-none cursor-pointer transition-colors"
              :class="fonts.fontPanelTab.value === 'manage'
                ? 'bg-admin-accent-soft text-admin-accent-text font-medium'
                : 'bg-transparent text-admin-muted hover:text-admin-fg hover:bg-admin-accent-soft'"
              @click="fonts.fontPanelTab.value = 'manage'"
            >
              {{ t('pages.fileThemeEditor.tabUpload') }}
              <span v-if="fonts.fontFamilies.value.length" class="text-[10px] text-admin-muted ml-0.5">{{ fonts.fontFamilies.value.length }}</span>
            </button>
          </div>

          <!-- Select tab -->
          <template v-if="fonts.fontPanelTab.value === 'select'">
            <label class="text-xs text-admin-muted block mb-1.5">{{ t('pages.fileThemeEditor.labelFontFamily') }}</label>
            <SearchSelect
              :model-value="fonts.currentFontValue.value"
              :options="(fonts.fontOptions.value as unknown as OptionRecord[])"
              :disabled="isReadOnly"
              :placeholder="t('pages.fileThemeEditor.placeholderSelectFont')"
              @update:model-value="fonts.selectFont($event as string)"
            />
            <div class="mt-4">
              <label class="text-xs text-admin-muted block mb-1.5">{{ t('pages.fileThemeEditor.labelFontPreview') }}</label>
              <div
                class="px-3 py-3 rounded-md border border-admin-border bg-admin-surface leading-relaxed"
                :style="{ fontFamily: fonts.previewFontCss.value }"
              >
                <div class="text-base mb-1 text-admin-fg">{{ t('pages.fileThemeEditor.fontPreviewSentence') }}</div>
                <div class="text-sm text-admin-muted mb-2">{{ t('pages.fileThemeEditor.fontPreviewAlpha') }}</div>
                <div class="text-xs text-admin-muted">
                  <span class="font-bold">{{ t('pages.fileThemeEditor.bold') }}</span>,
                  <span class="italic">{{ t('pages.fileThemeEditor.italic') }}</span>,
                  <span class="font-bold italic">{{ t('pages.fileThemeEditor.boldItalic') }}</span>
                </div>
              </div>
            </div>
          </template>

          <!-- Upload tab -->
          <FontManager
            v-if="fonts.fontPanelTab.value === 'manage'"
            :families="fonts.fontFamilies.value"
            :theme-slug="themeSlug"
            :read-only="isReadOnly"
            @refresh="fonts.loadFonts(); refreshPreview()"
          />

          <!-- Manifest-declared type controls: display/meta fonts, heading weight,
               body size, line height, prompt glyph — proper selects/sliders. -->
          <div
            v-if="typeFields.length"
            class="mt-4 pt-4 border-t border-admin-border flex flex-wrap gap-x-5 gap-y-3"
          >
            <ManifestField
              v-for="f in typeFields"
              :key="f.varName"
              :field="f"
              :value="varValue(f.varName)"
              :read-only="isReadOnly"
              @update="tv.updateCssVar"
              @pick-color="openPickerAt"
            />
          </div>
        </div>

        <!-- Override / inherit indicator (background panel, non-default scope only) -->
        <div v-if="activeGroup === 'background' && currentScope !== 'default'">
          <div v-if="hasBgOverride" class="flex items-center justify-between px-2.5 py-1.5 mb-3 rounded-md bg-admin-accent-soft ring-1 ring-admin-accent text-xs text-admin-accent-text">
            <span class="flex items-center gap-1.5">
              <div class="w-1.5 h-1.5 rounded-full bg-admin-accent" />
              {{ t('pages.fileThemeEditor.scopeOverride', { scope: tscope.options.value.find(o => o.value === currentScope)?.label }) }}
            </span>
            <button
              class="text-admin-accent hover:text-admin-accent bg-transparent border-none cursor-pointer text-xs underline underline-offset-2"
              @click="clearBgOverride"
            >{{ t('pages.fileThemeEditor.clear') }}</button>
          </div>
          <div v-else class="flex items-center gap-1.5 px-2.5 py-1.5 mb-3 rounded-md bg-admin-success-soft ring-1 ring-admin-success-border text-xs text-admin-success-text">
            <div class="i-carbon-arrow-left text-xs" />
            {{ t('pages.fileThemeEditor.inheritingFromSiteWide') }}
          </div>
        </div>

        <!-- Background panel (consolidated: solid + gradient + image + effect) -->
        <BackgroundPanel
          v-if="activeGroup === 'background'"
          :token-mode="tokenMode"
          :bg-color="tv.currentBgColor.value"
          :bg-image="tv.currentBgImage.value"
          :bg-effect="ps.bgEffect.value"
          :backdrop="ps.backdrop.value"
          :bg-size="tv.currentBgSize.value"
          :bg-position="tv.currentBgPosition.value"
          :bg-repeat="tv.currentBgRepeat.value"
          :bg-attachment="tv.currentBgAttachment.value"
          :bg-opacity="tv.currentBgOpacity.value"
          :bg-blend="tv.currentBgBlend.value"
          :bg-film="tv.currentBgFilm.value"
          :bg-crush="tv.currentBgCrush.value"
          :read-only="isReadOnly"
          :original-bg-color="tv.originalVars.value['bg']"
          :original-bg-image="tv.originalVars.value['bg-image']"
          @update:bg-color="tv.updateCssVar('bg', $event)"
          @update:bg-image="tv.updateBgImage($event)"
          @update:bg-effect="ps.bgEffect.value = $event"
          @update:backdrop="ps.backdrop.value = $event"
          @update:bg-prop="tv.updateBgProp"
        />

        <!-- Body panel (content area background) -->
        <BodyPanel
          v-if="activeGroup === 'body'"
          :content-bg="tv.currentContentBg.value"
          :content-radius="tv.currentContentRadius.value"
          :resolved-bg="tv.currentBgColor.value"
          :read-only="isReadOnly"
          :original-content-bg="tv.originalVars.value['content-bg']"
          :card-style="ps.cardStyle.value"
          :bg-effect="ps.bgEffect.value.effect"
          @update:content-bg="tv.updateCssVar('content-bg', $event)"
          @update:content-radius="tv.updateCssVar('content-radius', $event)"
          @update:card-style="ps.cardStyle.value = $event"
          @update:bg-effect="ps.bgEffect.value = $event"
        />

        <!-- Color scoping drill-down (Colors group only) -->
        <template v-if="activeGroup === 'colors'">
          <!-- Overview: cards with palette strips -->
          <template v-if="!colorDrillGroup">
            <!-- Seed section -->
            <template v-if="!isReadOnly">
              <h3 class="text-[10px] font-semibold text-admin-muted uppercase tracking-wider mb-2">{{ t('pages.fileThemeEditor.seedHeading') }}</h3>
              <div class="flex items-center gap-2 mb-3">
                <ColorSeedInput
                  :model-value="tv.seedColor.value"
                  @update:model-value="tv.seedColor.value = $event"
                />
                <button
                  class="px-2 py-1 text-xs rounded-md bg-admin-accent text-admin-accent-fg hover:opacity-90 border-none cursor-pointer transition-opacity whitespace-nowrap"
                  @click="tv.applySeed"
                >
                  {{ t('pages.fileThemeEditor.generate') }}
                </button>
              </div>
            </template>

            <h3 class="text-[10px] font-semibold text-admin-muted uppercase tracking-wider mb-2">{{ t('pages.fileThemeEditor.colorsHeading') }}</h3>
            <ColorScopeOverview
              ref="colorOverview"
              :groups="colorGroups"
              @select="openColorGroup"
            />
          </template>

          <!-- Detail: single group with full-width color pickers -->
          <template v-else>
            <ColorScopeDetail
              v-if="colorDrillGroup === 'site'"
              ref="colorDetail"
              group-label="Site"
              :colors="colorGroups.find(g => g.name === 'site')?.colors ?? []"
              :read-only="isReadOnly"
              @back="closeColorGroup"
              @change="tv.updateCssVar"
              @open-picker="openPickerAt"
            />
            <ColorScopeDetail
              v-else
              ref="colorDetail"
              :group-label="colorGroups.find(g => g.name === colorDrillGroup)?.label ?? ''"
              :colors="colorGroups.find(g => g.name === colorDrillGroup)?.colors ?? []"
              :read-only="isReadOnly"
              @back="closeColorGroup"
              @change="handleColorScopeChange"
              @open-picker="openPickerAt"
            />
          </template>
        </template>

        <!-- Decoration panel (layer-based, replaces VarFieldList for decoration group) -->
        <DecorationPanel
          v-if="activeGroup === 'decoration'"
          :layers="ps.decoLayers.value"
          :read-only="isReadOnly"
          @update:layers="ps.decoLayers.value = $event"
        />

        <!-- Structure variants (token mode only): structural gestures the theme
             owns; toggled live via `data-<key>` on the preview body. -->
        <template v-if="activeGroup === 'structure'">
          <div v-for="[key, variant] in structureEntries" :key="key" class="mb-3">
            <div class="flex items-center gap-2 mb-1.5">
              <span class="text-xs text-admin-fg font-medium">{{ variant.label || key }}</span>
              <span v-if="key in structureOverrides" class="w-1.5 h-1.5 rounded-full bg-admin-accent" :title="t('pages.fileThemeEditor.customizedHere')"></span>
              <span class="ml-auto text-[10px] text-admin-muted font-mono">{{ key }}</span>
            </div>

            <!-- select variant -->
            <select
              v-if="variant.control === 'select'"
              class="w-full px-2 py-1.5 text-xs rounded-md border border-admin-border bg-admin-surface outline-none focus:border-admin-accent"
              :value="structureSelectValue(key, variant)"
              @change="onEditStructure(key, ($event.target as HTMLSelectElement).value)"
            >
              <option v-for="o in (variant.options || [])" :key="o" :value="o">{{ optionLabel(o) }}</option>
            </select>

            <!-- toggle variant (on/off) -->
            <label v-else class="flex items-center gap-2 text-xs text-admin-fg cursor-pointer">
              <input
                type="checkbox"
                :checked="structureChecked(key)"
                @change="onEditStructure(key, ($event.target as HTMLInputElement).checked ? 'on' : 'off')"
              >
              <span>{{ structureChecked(key) ? t('pages.fileThemeEditor.on') : t('pages.fileThemeEditor.off') }}</span>
            </label>
          </div>
        </template>

        <!-- Layout panel (token mode): manifest dimension controls — corner
             radius, content width, density. -->
        <div v-if="activeGroup === 'layout'" class="flex flex-wrap gap-x-5 gap-y-3">
          <ManifestField
            v-for="f in dimensionFields"
            :key="f.varName"
            :field="f"
            :value="varValue(f.varName)"
            :read-only="isReadOnly"
            @update="tv.updateCssVar"
            @pick-color="openPickerAt"
          />
        </div>

        <!-- Variable fields (groups with custom UI are excluded) -->
        <div v-if="activeGroupVars.length > 0 && !['colors', 'typography', 'background', 'body', 'decoration', 'structure', 'layout'].includes(activeGroup)">
          <VarFieldList
            :vars="activeGroupVars"
            :read-only="isReadOnly"
            :has-deco-image="tv.hasDecoImage.value"
            :originals="tv.originalVars.value"
            @update="tv.updateCssVar"
            @pick-color="openPickerAt"
            @pick-image="mediaPickerVar = $event"
          />
        </div>
        <EmptyState v-else-if="!['colors', 'typography', 'background', 'body', 'decoration', 'structure', 'layout'].includes(activeGroup) && activeGroupVars.length === 0" compact>{{ t('pages.fileThemeEditor.noOverrides', { mode: editMode }) }}</EmptyState>
      </template>
    </UiEditor>

    <LeavePrompt
      v-if="leave.prompting.value"
      :save-label="publishText('publish')"
      :saving="saving"
      @stay="leave.finishLeave(false)"
      @discard="leave.finishLeave(true)"
      @save="leave.saveAndLeave"
    />

    <!-- Media picker modal -->
    <MediaPickerModal
      v-if="mediaPickerVar"
      @select="(url: string) => { tv.updateCssVar(mediaPickerVar!, `url(${mediaStylesheetUrl(url)})`); mediaPickerVar = null }"
      @close="mediaPickerVar = null"
    />
  </template>

  <!-- Color picker, shared by the color swatches; outside the loading switch so it is there from mount -->
  <div ref="pickerPanel" data-color-picker class="color-picker-panel">
    <ChromePicker
      v-if="pickerVar && !isReadOnly"
      :model-value="pickerColor"
      @update:model-value="handlePickerChange(pickerVar.name, $event, tv.updateCssVar)"
    />
  </div>
</template>

<style scoped>
.slide-panel-enter-active,
.slide-panel-leave-active {
  transition: transform 0.2s ease;
}
.slide-panel-enter-from,
.slide-panel-leave-to {
  transform: translateX(-100%);
}
</style>
