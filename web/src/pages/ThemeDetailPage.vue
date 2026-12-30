<script setup lang="ts">
// A theme's own page: identity up top, then every surface the theme is applied
// to (with how each is tuned) and a single Edit per surface. Folds in the old
// customization map + the assign-to-scopes modal + theme-level actions; the
// editor is the tool opened from a row's Edit (deep-linked with ?scope=).
import { ref, computed, nextTick, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { HttpError } from '@/api/http-error'
import { getThemeManifest } from '@/api/theme-manifest'
import {
  getThemeOverrides, putThemeTokens,
  exportTheme, waitForBuild, getSettings,
  listComponents, getComponentConfig, updateComponentConfig,
  type ThemeOverrides, type ThemeScopeOverrides, type ThemeManifest, type ThemeScope,
} from '@/api/client'
import type { ThemeInfo } from '@/api/types'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import Badge from '@/components/ui/Badge.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import AssignThemeModal from '@/components/theme/AssignThemeModal.vue'
import DeleteThemeDialog from '@/components/theme/DeleteThemeDialog.vue'
import DuplicateThemeDialog from '@/components/theme/DuplicateThemeDialog.vue'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'

const route = useRoute()
const router = useRouter()
const { t } = useI18n()
const slug = computed(() => String(route.params.slug || ''))
const isBuiltin = computed(() => slug.value === 'vanilla-base')

const data = ref<ThemeOverrides | null>(null)
const manifest = ref<ThemeManifest | null>(null)
const isDefault = ref(false)
const error = ref('')
const busy = ref('')
const showAssign = ref(false)
const showDuplicate = ref(false)
const showDelete = ref(false)
// The row whose saved values the open dialog asks to delete, and its theme.
const resetting = ref<{ theme: string; scope: string; name: string } | null>(null)
const resetPending = ref(false)
const resetError = ref('')

// Chrome overrides for this theme: component name → keys overridden in the DB
// (source === 'instance'), hiding the theme's own defaults.
const chromeOverrides = ref<{ name: string; label: string; keys: string[] }[]>([])
const chromeOverrideCount = computed(() =>
  chromeOverrides.value.reduce((n, c) => n + c.keys.length, 0),
)

async function fetchChromeOverrides(theme: string) {
  const comps = await listComponents()
  const entries = await Promise.all(comps.map(async (c) => {
    const st = await getComponentConfig(c.name, theme)
    const keys = Object.entries(st.sources)
      .filter(([, src]) => src === 'instance')
      .map(([key]) => key)
    return { name: c.name, label: c.label, keys }
  }))
  return entries.filter(e => e.keys.length > 0)
}

/** Report a failed action on the page of the theme it was for. */
function showError(theme: string, e: unknown, fallback: string) {
  if (slug.value === theme) error.value = toErrorMessage(e, fallback)
}

async function resetChrome(name: string, keys: string[]) {
  const theme = slug.value
  busy.value = `chrome-${name}`
  error.value = ''
  try {
    await updateComponentConfig(name, { reset: keys }, theme)
    if (slug.value === theme) {
      chromeOverrides.value = chromeOverrides.value.filter(c => c.name !== name)
      // A new run, so an older one cannot bring the reset values back.
      await reload()
      await recoverFocus()
    }
  } catch (e: unknown) {
    showError(theme, e, 'Could not reset component overrides. Try again.')
  } finally {
    if (slug.value === theme) busy.value = ''
  }
}

// Only the newest reload may change the page; an older one can answer later.
let newestReload = 0
let reloadError = ''
const themeName = ref<HTMLElement | null>(null)

/** Give the focus to the theme's name when the element that had it is gone. */
async function recoverFocus() {
  await nextTick()
  if (document.activeElement === document.body) themeName.value?.focus()
}

/** Load the theme shown. A failure ends in the page's error banner. */
async function reload() {
  const run = ++newestReload
  const isOld = () => run !== newestReload
  const theme = slug.value
  const failures: unknown[] = []
  try {
    // A theme edited as a stylesheet has no token data, which the server
    // answers with 400. Every other failure is reported, and data already
    // loaded stays.
    try {
      const overrides = await getThemeOverrides(theme)
      if (isOld()) return
      data.value = overrides
    } catch (e: unknown) {
      if (data.value || !(e instanceof HttpError && e.status === 400)) failures.push(e)
    }
    try {
      const loaded = await getThemeManifest(theme)
      if (isOld()) return
      manifest.value = loaded
    } catch (e: unknown) {
      failures.push(e)
    }
    // The site default is set in Settings, Appearance; the server resolves it.
    const settings = await getSettings()
    if (isOld()) return
    isDefault.value = (settings.config.default_theme ?? 'vanilla-base') === theme
    const overridden = await fetchChromeOverrides(theme)
    if (isOld()) return
    chromeOverrides.value = overridden
  } catch (e: unknown) {
    failures.push(e)
  }
  if (isOld()) return
  if (failures.length) {
    reloadError = toErrorMessage(failures[0], 'Could not load this page. Reload the page to try again.')
    error.value = reloadError
  } else if (error.value === reloadError) {
    error.value = ''
  }
  if (switchingTheme.value) {
    switchingTheme.value = false
    await recoverFocus()
  }
}

const { loading } = usePageLoad(reload, error)
// The page has no data between a slug change and the end of its reload.
const switchingTheme = ref(false)

// The page stays mounted when it moves to another theme (Duplicate opens the
// copy), so load that theme. An open dialog was about the old one.
watch(slug, () => {
  // Without a slug the page is being left.
  if (!slug.value) return
  error.value = ''
  busy.value = ''
  showAssign.value = false
  showDuplicate.value = false
  showDelete.value = false
  closeReset()
  data.value = null
  manifest.value = null
  isDefault.value = false
  chromeOverrides.value = []
  switchingTheme.value = true
  // The initial request may still be pending for the previous theme.
  loading.value = false
  void reload()
})

// ── Identity ────────────────────────────────────────────────────────────────
const isTokenTheme = computed(() => !!data.value && Object.keys(data.value.base).length > 0)
const inheritsFrom = computed(() => manifest.value?.inherits || null)
const spaceCount = computed(() => data.value?.scopes.filter(s => s.kind === 'space').length ?? 0)

function isColor(path: string, val: string): boolean {
  return path.startsWith('color.') || /^(#|rgb|hsl)/i.test(val)
}
// The theme's own values with the ones saved for all pages over them.
const siteValues = computed<Record<string, string>>(() => ({
  ...data.value?.base,
  ...data.value?.scopes.find(s => s.scope === 'default')?.overrides,
}))
const siteDarkValues = computed<Record<string, string>>(() => ({
  ...data.value?.baseDark,
  ...data.value?.scopes.find(s => s.scope === 'default')?.overridesDark,
}))
const palette = computed<string[]>(() => {
  const base = siteValues.value
  const order = ['color.paper', 'color.ink', 'color.accent', 'color.rule', 'color.panel']
  const picked = order.map(p => base[p]).filter(Boolean) as string[]
  if (picked.length) return picked.slice(0, 6)
  return Object.entries(base).filter(([p, v]) => isColor(p, v)).map(([, v]) => v).slice(0, 6)
})
// A small palette-tinted preview window (bg / accent / ink).
const preview = computed(() => ({
  bg: siteValues.value['color.paper'] ?? '#0d100e',
  fg: siteValues.value['color.ink'] ?? '#cfe5d3',
  accent: siteValues.value['color.accent'] ?? '#7fdc8a',
  rule: siteValues.value['color.rule'] ?? '#1f3a25',
}))

// ── Applied-to rows ───────────────────────────────────────────────────────
function baseline(scope: string): Record<string, string> {
  return scope === 'default' ? data.value?.base ?? {} : siteValues.value
}
function darkBaseline(scope: string): Record<string, string> {
  return scope === 'default' ? data.value?.baseDark ?? {} : siteDarkValues.value
}
function tokenLabel(path: string): string {
  const label = manifest.value?.editable?.[path]?.label
  if (label) return label
  const name = (path.includes('.') ? path.split('.').slice(1).join('.') : path).replace(/-/g, ' ')
  return name.charAt(0).toUpperCase() + name.slice(1)
}
interface Deviation { path: string; label: string; from: string; to: string; color: boolean }
function deviation(path: string, to: string, bl: Record<string, string>, label: string): Deviation {
  return { path, label, from: bl[path] ?? '', to, color: isColor(path, to) }
}
/** One entry per changed value; a setting changed in light and dark has two. */
function deviations(s: ThemeScopeOverrides): Deviation[] {
  const light = baseline(s.scope)
  const dark = darkBaseline(s.scope)
  return [
    ...Object.entries(s.overrides)
      .map(([path, to]) => deviation(path, to, light, tokenLabel(path))),
    ...Object.entries(s.overridesDark)
      .map(([path, to]) => deviation(path, to, dark, t('pages.themeDetailPage.darkOnly', { name: tokenLabel(path) }))),
  ].sort((a, b) => a.path.localeCompare(b.path))
}
const iconFor: Record<string, string> = {
  site: 'i-carbon-earth',
  homepage: 'i-carbon-home',
  space: 'i-carbon-cube',
}

// ── Actions ──────────────────────────────────────────────────────────────
function edit(scope: string) {
  router.push(`/admin/themes/${slug.value}/edit?scope=${encodeURIComponent(scope)}`)
}
// The Edit button of the row Reset was opened from. It takes the focus after a
// reset, because the row's Reset button goes with its last change.
let resetRowEdit: HTMLElement | null = null
function askReset(row: ThemeScopeOverrides, event: MouseEvent) {
  resetRowEdit = (event.currentTarget as HTMLElement).closest('.row')?.querySelector<HTMLElement>('.edit') ?? null
  resetError.value = ''
  resetting.value = { theme: slug.value, scope: row.scope, name: row.name }
}
function closeReset() {
  resetting.value = null
  resetPending.value = false
}
async function confirmReset() {
  const target = resetting.value
  if (!target) return
  resetPending.value = true
  resetError.value = ''
  try {
    // target.scope always has one of ThemeScope's shapes at runtime (it came from
    // the engine's own scope-selection set); the generated contract types it
    // as plain `string` because the `space.<slug>` suffix isn't a closed set.
    await putThemeTokens(target.theme, { light: {}, dark: {} }, target.scope as ThemeScope)
  } catch (e: unknown) {
    if (resetting.value !== target) return
    resetPending.value = false
    resetError.value = toErrorMessage(e, t('pages.themeDetailPage.resetDialog.failed'))
    return
  }
  if (slug.value !== target.theme) return
  const row = data.value?.scopes.find(s => s.scope === target.scope)
  if (row) {
    row.overrides = {}
    row.overridesDark = {}
  }
  if (resetting.value === target) closeReset()
  // A new run, so an older one cannot bring the deleted values back.
  void reload()
}
async function openDuplicate(theme: ThemeInfo) {
  showDuplicate.value = false
  error.value = ''
  // The copy exists now, whatever happens to the rebuild that publishes its
  // stylesheet; open it, and report a failed build there.
  await router.push(`/admin/themes/${theme.slug}`)
  if (!theme.build_id) return
  try {
    await waitForBuild(theme.build_id)
  } catch (e: unknown) {
    showError(theme.slug, e, 'Build failed. Check the server logs.')
  }
}
async function doExport() {
  const theme = slug.value
  error.value = ''
  try {
    await exportTheme(theme)
  } catch (e: unknown) {
    showError(theme, e, 'Could not export theme. Try again.')
  }
}
</script>

<template>
  <div class="theme-workspace flex-1 overflow-y-auto p-8">
    <LoadingPlaceholder v-if="loading || switchingTheme" :text="t('pages.themeDetailPage.loading')" />

    <template v-else>
      <!-- Breadcrumb -->
      <nav class="crumb">
        <router-link to="/admin/themes">{{ t('pages.themeDetailPage.breadcrumbThemes') }}</router-link>
        <span class="sep">›</span>
        <span class="here">{{ slug }}</span>
      </nav>

      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Identity -->
      <div class="panel ident">
        <div class="thumb" :style="{ background: preview.bg, borderColor: preview.rule }">
          <div class="thumb-chrome" :style="{ background: preview.bg, borderColor: preview.rule }">
            <i style="background:#ff5f56"></i><i style="background:#ffbd2e"></i><i style="background:#27c93f"></i>
          </div>
          <div class="thumb-body">
            <div class="th" :style="{ background: preview.accent }"></div>
            <div class="tl" :style="{ background: preview.rule, width: '80%' }"></div>
            <div class="tl" :style="{ background: preview.rule, width: '55%' }"></div>
          </div>
        </div>

        <div class="ident-main">
          <div class="ident-name">
            <span ref="themeName" tabindex="-1">{{ slug }}</span>
            <span v-if="isTokenTheme" class="badge token">{{ t('pages.themeDetailPage.badgeToken') }}</span>
            <span v-if="isBuiltin" class="badge builtin">{{ t('pages.themeDetailPage.badgeBuiltin') }}</span>
            <RouterLink v-if="isDefault" to="/admin/settings/appearance" class="badge default site-default">{{ t('pages.themeDetailPage.badgeSiteDefault') }}</RouterLink>
          </div>
          <div class="ident-sub">
            <template v-if="inheritsFrom">{{ t('pages.themeDetailPage.inherits') }} <span class="mono">{{ inheritsFrom }}</span></template><template v-if="data">{{ inheritsFrom ? ', ' : '' }}{{ t('pages.themeDetailPage.appliedTo', { n: spaceCount }) }}</template>
          </div>
          <div v-if="palette.length" class="palette">
            <span class="lab">{{ t('pages.themeDetailPage.palette') }}</span>
            <span v-for="(c, i) in palette" :key="i" class="sw" :style="{ background: c }"></span>
          </div>
          <!-- Workspace tools: the theme's components, and the site home's
               Portal, which is one document for the whole site. -->
          <div class="tools">
            <router-link :to="`/admin/themes/${slug}/components`" class="tool" data-testid="theme-tool-components">
              <div class="i-carbon-cube"></div> {{ t('pages.themeDetailPage.toolComponents') }}
            </router-link>
            <router-link to="/admin/portal" class="tool" data-testid="theme-tool-portal">
              <div class="i-carbon-home"></div> {{ t('pages.themeDetailPage.toolPortal') }}
            </router-link>
          </div>
        </div>

        <div class="ident-actions">
          <button class="ibtn" :title="t('pages.themeDetailPage.actionDuplicate')" @click="showDuplicate = true"><div class="i-carbon-copy"></div></button>
          <button class="ibtn" :title="t('pages.themeDetailPage.actionExport')" @click="doExport"><div class="i-carbon-download"></div></button>
          <button v-if="!isBuiltin" class="ibtn danger" :title="t('pages.themeDetailPage.actionDelete')" @click="showDelete = true"><div class="i-carbon-trash-can"></div></button>
        </div>
      </div>

      <!-- Instance-level component settings hiding this theme's defaults -->
      <div v-if="chromeOverrideCount > 0" class="panel chrome-panel" data-testid="chrome-overrides">
        <div class="chrome-head">
          <Badge variant="amber">{{ chromeOverrideCount }}</Badge>
          {{ t('pages.themeDetailPage.chromeOverrides', { n: chromeOverrideCount }) }}
        </div>
        <div v-for="c in chromeOverrides" :key="c.name" class="chrome-row">
          <router-link :to="`/admin/themes/${slug}/components/${c.name}`" class="chrome-name">{{ c.label }}</router-link>
          <span class="chrome-keys">{{ c.keys.join(', ') }}</span>
          <button class="ghost" :disabled="busy === `chrome-${c.name}`" @click="resetChrome(c.name, c.keys)">{{ t('pages.themeDetailPage.reset') }}</button>
        </div>
      </div>

      <!-- Applied to -->
      <div v-if="data" class="panel">
        <div class="sec-head">
          <div class="sec-title">{{ t('pages.themeDetailPage.appliedToSection') }}</div>
          <button class="assign-btn" @click="showAssign = true"><div class="i-carbon-add text-sm"></div> {{ t('pages.themeDetailPage.assignBtn') }}</button>
        </div>

        <div
          v-for="s in data.scopes"
          :key="s.scope"
          class="row"
          :class="{ base: s.scope === 'default' }"
        >
          <div class="row-id">
            <div class="ico" :class="s.kind"><div :class="iconFor[s.kind]"></div></div>
            <div>
              <div class="row-nm">{{ s.name }}</div>
              <div class="row-sub">
                <template v-if="s.scope === 'default'">{{ t('pages.themeDetailPage.baseForEvery') }}</template>
                <span v-else class="pill mono">{{ s.scope }}</span>
              </div>
            </div>
          </div>
          <div class="devs">
            <template v-if="deviations(s).length">
              <span v-for="d in deviations(s)" :key="`${d.path} ${d.label}`" class="dev">
                <span class="tk">{{ d.label }}</span>
                <template v-if="d.color">
                  <span class="sw" :style="{ background: d.from }"></span><span class="ar">→</span><span class="sw" :style="{ background: d.to }"></span>
                </template>
                <template v-else>
                  <span class="old">{{ d.from || '—' }}</span><span class="ar">→</span><span class="new">{{ d.to }}</span>
                </template>
              </span>
            </template>
            <span v-else class="inherits"><span class="ar2">↳</span> {{ s.scope === 'default' ? t('pages.themeDetailPage.noGlobalOverrides') : t('pages.themeDetailPage.inheritsDefaults') }}</span>
          </div>
          <div class="row-actions">
            <span class="count" :class="{ zero: !deviations(s).length }">{{ deviations(s).length }}</span>
            <button v-if="deviations(s).length" class="ghost" @click="askReset(s, $event)">{{ t('pages.themeDetailPage.reset') }}</button>
            <button class="edit" @click="edit(s.scope)"><div class="i-carbon-edit text-sm"></div> {{ t('pages.themeDetailPage.edit') }}</button>
          </div>
        </div>
      </div>

      <!-- Non-token (file) theme: no per-scope token customization -->
      <div v-else class="panel filenote">
        <button class="edit" @click="edit('default')"><div class="i-carbon-edit text-sm"></div> {{ t('pages.themeDetailPage.openEditor') }}</button>
      </div>
    </template>

    <AssignThemeModal
      v-if="showAssign"
      :theme="slug"
      @close="showAssign = false"
      @changed="reload"
    />
    <DuplicateThemeDialog v-if="showDuplicate" :theme="slug" @created="openDuplicate" @close="showDuplicate = false" />
    <DeleteThemeDialog v-if="showDelete" :theme="slug" @deleted="router.push('/admin/themes')" @close="showDelete = false" />
    <ConfirmModal
      v-if="resetting"
      :title="t('pages.themeDetailPage.resetDialog.title', { name: resetting.name })"
      :details="[t('pages.themeDetailPage.resetDialog.lost'), t('pages.themeDetailPage.resetDialog.permanent')]"
      :confirm-label="t('pages.themeDetailPage.reset')"
      :loading="resetPending"
      :dismissible="!resetPending"
      :fallback-focus="() => resetRowEdit"
      @confirm="confirmReset"
      @cancel="closeReset"
    >
      <template #content>
        <ErrorBanner v-if="resetError" role="alert" :message="resetError" :dismissible="false" class="mt-3" />
      </template>
    </ConfirmModal>
  </div>
</template>

<style scoped>
/* A control scrolled into view (keyboard focus, find) stops clear of the
   edge instead of flush with it, where a sub-pixel offset clips it. */
.theme-workspace { container: theme-workspace / inline-size; scroll-padding-block: 1rem; }
.mono { font-family: ui-monospace, monospace; }
.crumb { font-size: 0.78rem; color: var(--admin-muted); margin-bottom: 0.9rem; display: flex; align-items: center; gap: 0.45rem; }
.crumb a { color: var(--admin-muted); text-decoration: none; }
.crumb a:hover { color: var(--admin-accent); }
.crumb .sep { color: var(--admin-border); }
.crumb .here { color: var(--admin-fg); font-weight: 600; }

.panel { background: var(--admin-surface); border: 1px solid var(--admin-border); border-radius: 12px; box-shadow: 0 4px 24px rgba(0,0,0,.05); margin-bottom: 1.4rem; }

.ident { display: flex; gap: 1.2rem; padding: 1.2rem 1.4rem; align-items: center; }
.thumb { width: 150px; height: 96px; border-radius: 9px; overflow: hidden; flex-shrink: 0; border: 1px solid var(--admin-border); }
.thumb-chrome { padding: 0.3rem 0.45rem; display: flex; gap: 0.25rem; border-bottom: 1px solid; }
.thumb-chrome i { width: 6px; height: 6px; border-radius: 50%; }
.thumb-body { padding: 0.5rem 0.55rem; }
.thumb-body .th { height: 7px; width: 70%; border-radius: 2px; margin-bottom: 6px; }
.thumb-body .tl { height: 4px; border-radius: 2px; margin-bottom: 5px; opacity: 0.8; }

.ident-main { flex: 1; min-width: 0; }
.ident-name { font-size: 1.5rem; font-weight: 700; display: flex; flex-wrap: wrap; align-items: center; gap: 0.55rem; overflow-wrap: anywhere; }
.badge { font-size: 0.58rem; font-weight: 600; padding: 0.12rem 0.45rem; border-radius: 10px; }
.badge.token { color: var(--admin-accent-text); background: var(--admin-accent-soft); }
.badge.builtin { color: var(--admin-muted); background: var(--admin-bg); }
.badge.default { color: var(--admin-accent-text); background: var(--admin-accent-soft); }
.site-default { text-decoration: none; }
.site-default:hover { text-decoration: underline; }
.ident-sub { font-size: 0.74rem; color: var(--admin-muted); margin-top: 0.2rem; }
.palette { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem; margin-top: 0.7rem; }
.palette .lab { font-size: 0.58rem; text-transform: uppercase; letter-spacing: 0.07em; color: var(--admin-muted); font-weight: 700; }
.palette .sw { width: 22px; height: 22px; flex-shrink: 0; border-radius: 6px; border: 1px solid color-mix(in srgb, var(--admin-fg) 25%, transparent); }

.ident-actions { display: flex; align-items: center; gap: 0.4rem; align-self: flex-start; }
.ibtn { width: 32px; height: 32px; border-radius: 7px; border: 1px solid var(--admin-border); background: var(--admin-surface); color: var(--admin-muted); cursor: pointer; display: flex; align-items: center; justify-content: center; }
.ibtn:hover { border-color: var(--admin-border); color: var(--admin-fg); }
.ibtn:disabled { opacity: 0.5; cursor: default; }
.ibtn.danger:hover { border-color: color-mix(in srgb, var(--admin-danger) 40%, var(--admin-surface)); color: var(--admin-danger-text); background: color-mix(in srgb, var(--admin-danger) 12%, var(--admin-surface)); }

.sec-head { display: flex; align-items: center; justify-content: space-between; padding: 1rem 1.4rem 0.2rem; }
.sec-title { font-size: 0.62rem; text-transform: uppercase; letter-spacing: 0.09em; color: var(--admin-muted); font-weight: 700; }
.assign-btn { font-size: 0.7rem; font-weight: 600; color: var(--admin-accent-text); background: var(--admin-accent-soft); border: 1px solid var(--admin-accent); border-radius: 7px; padding: 0.32rem 0.7rem; cursor: pointer; display: inline-flex; align-items: center; gap: 0.3rem; }
.assign-btn:hover { background: var(--admin-surface); }

.row { display: flex; align-items: center; gap: 1rem; padding: 0.85rem 1.4rem; border-top: 1px solid var(--admin-border); }
.row:hover { background: var(--admin-accent-soft); }
.row.base { background: var(--admin-accent-soft); }
.row-id { width: 210px; min-width: 210px; display: flex; align-items: center; gap: 0.65rem; }
.ico { width: 32px; height: 32px; border-radius: 8px; display: flex; align-items: center; justify-content: center; font-size: 0.95rem; flex-shrink: 0; }
.ico.site { background: var(--admin-accent-soft); color: var(--admin-accent-text); }
/* The homepage tile uses Badge's teal colours: teal-700 on teal-50, teal-300 on teal mixed into the dark surface,
   and the 900 and 200 shades in high contrast. */
.ico.homepage { background: #f0fdfa; color: #0f766e; } /* theme-token-allow: Badge teal palette */
[data-admin-theme="dark"] .ico.homepage { background: color-mix(in srgb, #14b8a6 20%, var(--admin-surface)); color: #5eead4; } /* theme-token-allow: Badge teal palette */
[data-contrast="high"][data-admin-theme="light"] .ico.homepage { color: #134e4a; } /* theme-token-allow: Badge teal palette */
[data-contrast="high"][data-admin-theme="dark"] .ico.homepage { color: #99f6e4; } /* theme-token-allow: Badge teal palette */
.ico.space { background: var(--admin-bg); color: var(--admin-muted); }
.row-nm { font-size: 0.85rem; font-weight: 600; color: var(--admin-fg); }
.row-sub { font-size: 0.63rem; color: var(--admin-muted); margin-top: 0.05rem; }
.row-sub .pill { background: var(--admin-bg); color: var(--admin-muted); border-radius: 8px; padding: 0.02rem 0.32rem; }

.devs { flex: 1; display: flex; flex-wrap: wrap; gap: 0.4rem; align-items: center; min-height: 30px; }
.dev { display: inline-flex; align-items: center; gap: 0.35rem; background: var(--admin-surface); border: 1px solid var(--admin-border); border-radius: 7px; padding: 0.2rem 0.5rem; font-size: 0.68rem; color: var(--admin-fg); }
.dev .tk { color: var(--admin-muted); }
.dev .ar { color: var(--admin-muted); }
.dev .sw { width: 13px; height: 13px; border-radius: 4px; border: 1px solid color-mix(in srgb, var(--admin-fg) 25%, transparent); }
.dev .old { color: var(--admin-muted); text-decoration: line-through; font-family: ui-monospace, monospace; }
.dev .new { color: var(--admin-fg); font-weight: 600; font-family: ui-monospace, monospace; }
.chrome-panel { padding: 0.85rem 1.1rem; }
.chrome-head { font-size: 0.82rem; color: var(--admin-fg); display: flex; align-items: center; gap: 0.45rem; margin-bottom: 0.5rem; }
.chrome-row { display: flex; align-items: center; gap: 0.6rem; font-size: 0.78rem; padding: 0.25rem 0; }
.chrome-name { color: var(--admin-accent, #4f46e5); text-decoration: none; font-weight: 600; min-width: 6rem; }
.chrome-keys { color: var(--admin-muted); font-family: ui-monospace, monospace; font-size: 0.7rem; flex: 1; }
.tools { display: flex; flex-wrap: wrap; gap: 0.5rem; margin-top: 0.65rem; }
.tool {
  display: inline-flex; align-items: center; gap: 0.35rem;
  font-size: 0.78rem; color: var(--admin-fg, #374151); text-decoration: none;
  border: 1px solid var(--admin-border, #e5e7eb); border-radius: 7px;
  padding: 0.3rem 0.65rem; transition: color 0.15s, border-color 0.15s;
}
.tool:hover { color: var(--admin-accent, #4f46e5); border-color: var(--admin-accent, #4f46e5); }
.inherits { font-size: 0.72rem; color: var(--admin-muted); font-style: italic; display: flex; align-items: center; gap: 0.4rem; }
.inherits .ar2 { color: var(--admin-success-text); font-style: normal; }

.row-actions { display: flex; align-items: center; gap: 0.4rem; }
.count { font-size: 0.62rem; font-weight: 700; color: var(--admin-accent-text); background: var(--admin-accent-soft); border-radius: 10px; padding: 0.1rem 0.45rem; min-width: 18px; text-align: center; }
.count.zero { color: var(--admin-muted); background: var(--admin-bg); }
.edit { font-size: 0.7rem; font-weight: 600; border-radius: 6px; padding: 0.32rem 0.8rem; cursor: pointer; border: none; background: var(--admin-accent); color: #fff; display: inline-flex; align-items: center; gap: 0.3rem; }
.ghost { font-size: 0.7rem; font-weight: 600; border-radius: 6px; padding: 0.32rem 0.7rem; cursor: pointer; background: var(--admin-surface); border: 1px solid var(--admin-border); color: var(--admin-muted); }
.ghost:hover { border-color: var(--admin-border); color: var(--admin-fg); }
.ghost:disabled { opacity: 0.5; cursor: default; }

.filenote { padding: 1.4rem; display: flex; align-items: center; justify-content: space-between; gap: 1rem; }

/* Narrow panes and phones: the identity card stacks (preview, name and
   details, actions) and rows wrap instead of running past the edge. */
@container theme-workspace (max-width: 42rem) {
  .ident { flex-direction: column; align-items: stretch; }
  .thumb { max-width: 100%; }
  .ident-actions { align-self: auto; flex-wrap: wrap; }
  .sec-head, .row, .chrome-row, .filenote { flex-wrap: wrap; }
  .sec-head { gap: 0.5rem; }
  .row-id { width: 100%; min-width: 0; }
  .devs { flex: 1 1 12rem; }
  .row-actions { margin-left: auto; }
  .ibtn { width: 44px; height: 44px; }
  .tool, .assign-btn, .edit, .ghost { min-height: 44px; }
  .crumb a, .chrome-name { display: inline-flex; align-items: center; min-height: 44px; }
}
</style>
