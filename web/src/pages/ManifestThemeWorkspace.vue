<script setup lang="ts">
// Token + structure editor for a manifest-driven theme (e.g. terminal). Owns the
// data, persistence, and live preview injection; delegates the control surface to
// the presentational <ManifestControls>. The real theme renders in <FixturePreview>;
// token edits inject the mapped CSS custom properties into the live iframe, and
// structure switches set `data-<key>` on the iframe body so the theme's own
// `[data-key="off"]` neutralizers respond instantly.
//
// Alongside the manifest tokens, this workspace also edits the page-scoped
// background-effect, decoration-layer, and card-style settings. Those live in
// theme_configs (scope=style), independent of the theme file, so they are
// editable for any theme — including the read-only built-in vanilla-base.
import { ref, reactive, computed, onMounted, watch } from 'vue'
import { useRouter } from 'vue-router'
import ManifestControls from '@/components/theme/ManifestControls.vue'
import BgEffectControls from '@/components/theme/BgEffectControls.vue'
import DecorationPanel from '@/components/theme/DecorationPanel.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import FixturePreview from '@/components/ui/FixturePreview.vue'
import { useThemePageScope } from '@/composables/useThemePageScope'
import { CARD_REGISTRY } from 'sakka-cards'
import {
  getThemeManifest,
  getThemeTokens,
  putThemeTokens,
  getThemeStructure,
  putThemeStructure,
  type ThemeManifest,
  type ThemePreset,
  type ThemeScope,
} from '@/api/client'

const props = defineProps<{ theme: string }>()

const router = useRouter()

// Per-scope (per-space) token editing is a later phase; tokens are theme-wide
// for now. The page-scope selector below is separate — it targets the bg/deco
// settings, not the manifest tokens.
const scope: ThemeScope = 'default'

const manifest = ref<ThemeManifest | null>(null)

/** Effective current token values (theme + inheritance + this scope). */
const tokenValues = reactive<Record<string, string>>({})
/** This scope's own token override set — part of the dirty payload we PUT. */
const tokenOverrides = reactive<Record<string, string>>({})
/** token-path -> CSS custom-property name, for live preview injection. */
const tokenCssVars = reactive<Record<string, string>>({})

/** Effective current structure values (manifest defaults + this scope). */
const structureValues = reactive<Record<string, string>>({})
/** This scope's own structure override set. */
const structureOverrides = reactive<Record<string, string>>({})

const loading = ref(true)
const saving = ref(false)
const error = ref('')
const tokensDirty = ref(false)

const fixtureRef = ref<InstanceType<typeof FixturePreview> | null>(null)

// Page-scoped bg-effect / decoration / card-style settings (theme_configs scope=style).
const ps = useThemePageScope(fixtureRef, props.theme)

// Workspace is dirty when tokens/structure OR any page-scope setting changed.
const dirty = computed(() => tokensDirty.value || ps.isBgDirty.value || ps.isDecoDirty.value)

function clear(o: Record<string, string>) {
  for (const k of Object.keys(o)) delete o[k]
}

async function load() {
  loading.value = true
  error.value = ''
  try {
    const [m, t, s] = await Promise.all([
      getThemeManifest(props.theme),
      getThemeTokens(props.theme, scope),
      getThemeStructure(props.theme, scope),
    ])
    manifest.value = m

    clear(tokenValues); Object.assign(tokenValues, t.values)
    clear(tokenOverrides); Object.assign(tokenOverrides, t.overrides)
    clear(tokenCssVars); Object.assign(tokenCssVars, t.cssVars)

    clear(structureValues); Object.assign(structureValues, s.values)
    clear(structureOverrides); Object.assign(structureOverrides, s.overrides)

    tokensDirty.value = false
    applyAll()
  } catch (e: unknown) {
    error.value = e instanceof Error ? e.message : 'Failed to load theme'
  } finally {
    loading.value = false
  }

  // Page-scope settings load from a separate store; a failure here must not
  // break the token editor, so it is guarded independently.
  try {
    await ps.loadFromSettings()
  } catch { /* non-critical: bg/deco settings unavailable */ }
}

// ── Live preview injection ────────────────────────────────────────
// The iframe rebuilds on tab switch, so the full re-apply is wired to
// FixturePreview's @loaded. Per-edit injectors give instant feedback.
function previewDoc(): Document | null {
  return fixtureRef.value?.previewRef?.contentDocument ?? null
}

function injectToken(path: string, val: string) {
  try {
    const doc = previewDoc()
    const v = tokenCssVars[path]
    if (doc && v) doc.documentElement.style.setProperty(v, val)
  } catch { /* iframe not ready */ }
}

function applyStructure(key: string, val: string) {
  try {
    previewDoc()?.body?.setAttribute('data-' + key, val)
  } catch { /* iframe not ready */ }
}

function applyAll() {
  try {
    for (const [path, val] of Object.entries(tokenValues)) injectToken(path, val)
    for (const [key, val] of Object.entries(structureValues)) applyStructure(key, val)
  } catch { /* iframe not ready */ }
}

// ── Edits ─────────────────────────────────────────────────────────
function onEditToken(path: string, val: string) {
  tokenValues[path] = val
  tokenOverrides[path] = val
  tokensDirty.value = true
  injectToken(path, val)
}

function onEditStructure(key: string, val: string) {
  structureValues[key] = val
  structureOverrides[key] = val
  tokensDirty.value = true
  applyStructure(key, val)
}

function onApplyPreset(p: ThemePreset) {
  for (const [path, val] of Object.entries(p.tokens)) {
    tokenValues[path] = val
    tokenOverrides[path] = val
    injectToken(path, val)
  }
  tokensDirty.value = true
}

// ── Persistence ───────────────────────────────────────────────────
async function save() {
  saving.value = true
  error.value = ''
  try {
    await putThemeTokens(props.theme, { ...tokenOverrides }, scope)
    await putThemeStructure(props.theme, { ...structureOverrides }, scope)
    tokensDirty.value = false
    // Page-scope settings persist to their own store after the token PUTs.
    await ps.saveIfDirty()
  } catch (e: unknown) {
    error.value = e instanceof Error ? e.message : 'Failed to save'
  } finally {
    saving.value = false
  }
}

async function resetAll() {
  saving.value = true
  error.value = ''
  try {
    await putThemeTokens(props.theme, {}, scope)
    await putThemeStructure(props.theme, {}, scope)
    await load()
  } catch (e: unknown) {
    error.value = e instanceof Error ? e.message : 'Failed to reset'
  } finally {
    saving.value = false
  }
}

const themeName = computed(() => manifest.value?.name || props.theme)

const currentScopeIcon = computed(() =>
  ps.PAGE_SCOPE_OPTIONS.find(o => o.value === ps.pageScope.value)?.icon || 'i-carbon-earth',
)

const currentScopeLabel = computed(() =>
  ps.PAGE_SCOPE_OPTIONS.find(o => o.value === ps.pageScope.value)?.label || 'All pages',
)

onMounted(load)
watch(() => props.theme, load)
</script>

<template>
  <div class="mtw">
    <!-- Toolbar -->
    <header class="mtw-toolbar">
      <button class="back" @click="router.push('/admin/themes')">&larr; Themes</button>
      <span class="title">
        {{ themeName }}
        <span class="tag">customize</span>
      </span>
      <span class="spacer" />

      <!-- Page scope: targets the bg-effect / decoration / card settings -->
      <SearchSelect
        v-model="ps.pageScope.value"
        :options="ps.PAGE_SCOPE_OPTIONS"
        label-key="label"
        value-key="value"
        icon-key="icon"
        :icon="currentScopeIcon"
        placeholder="All pages"
        :clearable="false"
        class="scope-select"
      />

      <span v-if="error" class="err">{{ error }}</span>
      <span v-else-if="dirty" class="status">Unsaved changes</span>
      <button class="ghost" :disabled="saving" @click="resetAll">Reset</button>
      <button class="primary" :disabled="!dirty || saving" @click="save">
        {{ saving ? 'Saving…' : 'Save' }}
      </button>
    </header>

    <div class="mtw-main">
      <!-- Controls -->
      <aside class="mtw-sidebar">
        <div v-if="loading" class="muted pad">Loading manifest…</div>
        <template v-else-if="manifest">
          <ManifestControls
            :manifest="manifest"
            :token-values="tokenValues"
            :token-overrides="tokenOverrides"
            :structure-values="structureValues"
            :structure-overrides="structureOverrides"
            @edit-token="onEditToken"
            @edit-structure="onEditStructure"
            @apply-preset="onApplyPreset"
          />

          <!-- Background effect (page-scoped) -->
          <section class="block">
            <div class="block-label">
              Background effect
              <span class="scope-pill">{{ currentScopeLabel }}</span>
            </div>
            <BgEffectControls
              :bg-effect="ps.bgEffect.value"
              @update:bg-effect="ps.bgEffect.value = $event"
            />
            <p v-if="ps.pageScope.value !== 'site' && ps.bgEffect.value.effect === 'none'" class="scope-hint">
              Inheriting the site-wide effect. Pick one to override it for this scope.
            </p>
          </section>

          <!-- Card style (auth scopes only) -->
          <section v-if="ps.isAuthScope.value" class="block">
            <div class="block-label">Card style</div>
            <div class="card-grid">
              <button
                v-for="card in CARD_REGISTRY"
                :key="card.id"
                class="card-option"
                :class="{ 'card-active': ps.cardStyle.value === card.id }"
                :title="card.description"
                @click="ps.cardStyle.value = card.id"
              >
                <span class="card-name">{{ card.name }}</span>
                <span class="card-base">{{ card.base }}</span>
              </button>
            </div>
          </section>

          <!-- Decoration layers (page-scoped) -->
          <section class="block">
            <div class="block-label">Decoration</div>
            <DecorationPanel
              :layers="ps.decoLayers.value"
              @update:layers="ps.decoLayers.value = $event"
            />
          </section>
        </template>
      </aside>

      <!-- Real-theme live preview -->
      <main class="mtw-preview">
        <FixturePreview
          ref="fixtureRef"
          :theme="theme"
          :bg-effect="ps.activeBgEffectForPreview.value"
          :deco-layers="ps.decoLayers.value"
          :card-style="ps.cardStyle.value"
          :allowed-tabs="ps.scopeAllowedTabs.value"
          class="mtw-fixture"
          @loaded="applyAll"
          @update:tab="ps.syncScopeFromTab"
        />
      </main>
    </div>
  </div>
</template>

<style scoped>
.mtw { display: flex; flex-direction: column; height: 100%; min-height: 0; background: var(--admin-bg, #f4f5f7); }

.mtw-toolbar {
  display: flex; align-items: center; gap: 0.6rem; height: 48px; padding: 0 0.9rem;
  background: #fff; border-bottom: 1px solid #e5e7eb; flex-shrink: 0;
}
.back { border: none; background: none; color: #6b7280; font-size: 0.8rem; cursor: pointer; }
.title { font-weight: 600; font-size: 0.9rem; display: flex; align-items: center; gap: 0.4rem; }
.tag { font-size: 0.58rem; font-weight: 600; color: #4338ca; background: #eef2ff; padding: 0.1rem 0.4rem; border-radius: 10px; }
.spacer { flex: 1; }
.scope-select { min-width: 180px; }
.status { font-size: 0.72rem; color: #f59e0b; }
.err { font-size: 0.72rem; color: #dc2626; }
.primary { padding: 0.35rem 1rem; font-size: 0.78rem; font-weight: 600; border: none; border-radius: 6px; background: #6366f1; color: #fff; cursor: pointer; }
.primary:disabled { opacity: 0.5; cursor: default; }
.ghost { padding: 0.35rem 0.75rem; font-size: 0.78rem; border: 1px solid #e5e7eb; border-radius: 6px; background: #fff; color: #6b7280; cursor: pointer; }

.mtw-main { flex: 1; display: flex; min-height: 0; }
.mtw-sidebar { width: 320px; min-width: 320px; background: #fff; border-right: 1px solid #e5e7eb; overflow-y: auto; }
.pad { padding: 1rem; }
.muted { color: #9ca3af; font-size: 0.72rem; }

.mtw-preview { flex: 1; display: flex; min-height: 0; min-width: 0; }
.mtw-fixture { flex: 1; }

/* Settings sections — match ManifestControls' block sectioning. */
.block { padding: 0.75rem 0.85rem; border-bottom: 1px solid #f3f4f6; }
.block-label {
  font-size: 0.6rem; text-transform: uppercase; letter-spacing: 0.06em;
  color: #9ca3af; font-weight: 700; margin-bottom: 0.6rem;
  display: flex; align-items: center; gap: 0.4rem;
}
.scope-pill { font-size: 0.5rem; color: #a5b4fc; background: #eef2ff; padding: 0.05rem 0.35rem; border-radius: 8px; text-transform: none; letter-spacing: normal; font-weight: 600; }
.scope-hint { font-size: 0.6rem; color: #9ca3af; line-height: 1.4; margin-top: 0.4rem; }

/* Card style grid */
.card-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 0.35rem; }
.card-option {
  display: flex; flex-direction: column; align-items: flex-start; gap: 0.1rem;
  padding: 0.4rem 0.5rem; border: 1px solid #e5e7eb; border-radius: 6px;
  background: #fff; cursor: pointer; transition: all 0.15s; text-align: left;
}
.card-option:hover { border-color: #a5b4fc; background: #fafbff; }
.card-active { border-color: #6366f1; background: #eef2ff; }
.card-name { font-size: 0.7rem; font-weight: 600; color: #374151; }
.card-active .card-name { color: #4338ca; }
.card-base { font-size: 0.55rem; color: #9ca3af; text-transform: uppercase; letter-spacing: 0.04em; }
</style>
