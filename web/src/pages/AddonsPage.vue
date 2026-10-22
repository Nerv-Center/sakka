<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import {
  getAddonSlots, getAddonTypes, getAddonPlacements,
  putAddonPlacement, deleteAddonPlacement, previewAddons, listSpaces,
  type AddonSlot, type AddonType, type AddonPlacement, type AddonParam,
} from '@/api/client'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import IconButton from '@/components/ui/IconButton.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ManifestField, { type ManifestFieldSpec } from '@/components/theme/ManifestField.vue'
import ColorSeedInput from '@/components/ui/ColorSeedInput.vue'
import FixturePreview from '@/components/ui/FixturePreview.vue'
import { useI18n } from 'vue-i18n'

const { t } = useI18n()

const scope = ref('default')
const slots = ref<AddonSlot[]>([])
const types = ref<AddonType[]>([])
const placements = ref<AddonPlacement[]>([])
const spaces = ref<{ slug: string; name: string }[]>([])
const loading = ref(true)
const error = ref('')

const expanded = ref<string | null>(null)
const busy = ref<string | null>(null)
// Local per-placement param edits, keyed by `${slot}/${addon}`.
const edits = ref<Record<string, Record<string, string>>>({})
const pickerRegion = ref('') // '' = all regions

// The live preview: combined scoped CSS injected into the FixturePreview iframe.
const previewCss = ref('')

const key = (slotId: string, addonId: string) => `${slotId}/${addonId}`

const scopeOptions = computed(() => [
  { label: t('pages.addonsPage.scopeSiteWide'), value: 'default', icon: 'i-carbon-earth' },
  { label: t('pages.addonsPage.scopeHomepage'), value: 'homepage', icon: 'i-carbon-home' },
  ...spaces.value.map(s => ({ label: s.name || s.slug, value: `space.${s.slug}`, icon: 'i-carbon-cube' })),
])

const typeById = computed(() => Object.fromEntries(types.value.map(addon => [addon.id, addon])))
const slotById = computed(() => Object.fromEntries(slots.value.map(s => [s.id, s])))

const regionOptions = computed(() => [
  { label: t('pages.addonsPage.allRegions'), value: '', icon: 'i-carbon-apps' },
  ...slots.value.map(s => ({ label: s.label, value: s.id, icon: 'i-carbon-screen' })),
])

const slotLabel = (slotId: string) => slotById.value[slotId]?.label ?? slotId
const displayName = (addonId: string) => typeById.value[addonId]?.manifest.name || addonId

const placedKeys = computed(() => new Set(placements.value.map(p => key(p.slot_id, p.addon_id))))

/** Which slot a tile would place onto: the picked region if the addon supports
 *  it, otherwise the addon's primary slot. */
function tileSlot(tile: AddonType): string {
  const slots = tile.manifest.slots ?? []
  return pickerRegion.value && slots.includes(pickerRegion.value)
    ? pickerRegion.value
    : (tile.preview_slot || slots[0] || '')
}

/** Addons offered in the picker: compatible with the chosen region (or all),
 *  and not already placed on the slot they'd land on. */
const pickerTiles = computed(() =>
  types.value.filter((tile) => {
    const slots = tile.manifest.slots ?? []
    if (!slots.length) return false
    if (pickerRegion.value && !slots.includes(pickerRegion.value)) return false
    return !placedKeys.value.has(key(tileSlot(tile), tile.id))
  }),
)

// Every addon's hash-scoped preview CSS, concatenated. Each is scoped to its
// own `.sakka-fx-<id>` class, so injecting them all at once never collides —
// even two addons on the same slot. Pushed into a <style> in the document head.
const allTilePreviewCss = computed(() =>
  types.value.map(addon => addon.preview_css || '').filter(Boolean).join('\n'),
)
let tileStyleNode: HTMLStyleElement | null = null
watch(allTilePreviewCss, (css) => { if (tileStyleNode) tileStyleNode.textContent = css })

// ── param controls (shared with the theme editor via ManifestField) ──────────
function paramSpecs(addonId: string): { name: string; spec: AddonParam }[] {
  return Object.entries(typeById.value[addonId]?.manifest.params ?? {}).map(([name, spec]) => ({ name, spec }))
}
function fieldSpec(name: string, spec: AddonParam): ManifestFieldSpec {
  return {
    varName: name,
    label: spec.label || name,
    spec: { control: spec.control ?? 'text', label: spec.label, options: spec.options, min: spec.min, max: spec.max, step: spec.step },
  }
}
function editValue(p: AddonPlacement, name: string, def: string): string {
  const k = key(p.slot_id, p.addon_id)
  if (edits.value[k]?.[name] === undefined) {
    const raw = (p.params as Record<string, unknown>)[name]
    return raw === undefined ? def : String(raw)
  }
  return edits.value[k][name]
}
function setEdit(p: AddonPlacement, name: string, val: string) {
  const k = key(p.slot_id, p.addon_id)
  ;(edits.value[k] ??= {})[name] = val
  schedulePreview()
}
const isDirty = (p: AddonPlacement) => !!edits.value[key(p.slot_id, p.addon_id)]

function scanState(p: AddonPlacement): 'ok' | 'warn' | 'rej' {
  if (p.scan.rejected) return 'rej'
  return p.scan.findings.some(f => f.severity === 'warn') ? 'warn' : 'ok'
}
const warnCount = (p: AddonPlacement) => p.scan.findings.filter(f => f.severity === 'warn').length

// ── live preview wiring ──────────────────────────────────────────────────────
function effectiveParams(p: AddonPlacement): Record<string, unknown> {
  const out: Record<string, unknown> = { ...(p.params as Record<string, unknown>) }
  for (const s of paramSpecs(p.addon_id)) out[s.name] = editValue(p, s.name, s.spec.default)
  return out
}
const draftPlacements = () =>
  placements.value.map(p => ({ slot_id: p.slot_id, addon_id: p.addon_id, params: effectiveParams(p) }))

let previewTimer: ReturnType<typeof setTimeout> | undefined
function schedulePreview() {
  clearTimeout(previewTimer)
  previewTimer = setTimeout(refreshPreview, 180)
}
async function refreshPreview() {
  try { previewCss.value = (await previewAddons(scope.value, draftPlacements())).css }
  catch { /* preview is best-effort; never blocks editing */ }
}

// ── data ─────────────────────────────────────────────────────────────────────
async function loadPlacements() {
  placements.value = await getAddonPlacements(scope.value)
  edits.value = {}
  await refreshPreview()
}
async function loadAll() {
  loading.value = true; error.value = ''
  try {
    const [s, addonTypes, sp] = await Promise.all([getAddonSlots(), getAddonTypes(), listSpaces()])
    slots.value = s
    types.value = addonTypes
    spaces.value = sp.map((x: { slug: string; name?: string }) => ({ slug: x.slug, name: x.name || x.slug }))
    if (tileStyleNode) tileStyleNode.textContent = allTilePreviewCss.value
    await loadPlacements()
  } catch (e) {
    error.value = e instanceof Error ? e.message : t('pages.addonsPage.loadFailed')
  } finally { loading.value = false }
}
async function onScopeChange(v: string | string[]) {
  scope.value = Array.isArray(v) ? (v[0] ?? '') : v
  expanded.value = null; pickerRegion.value = ''
  try { await loadPlacements() } catch (e) { error.value = String(e) }
}
async function addAddon(tile: AddonType) {
  const slot = tileSlot(tile)
  if (!slot) return
  const params: Record<string, string> = {}
  for (const [n, spec] of Object.entries(tile.manifest.params ?? {})) params[n] = spec.default
  busy.value = key(slot, tile.id)
  try { await putAddonPlacement({ scope: scope.value, slot_id: slot, addon_id: tile.id, params }); await loadPlacements() }
  catch (e) { error.value = String(e) } finally { busy.value = null }
}
async function removeAddon(p: AddonPlacement) {
  busy.value = key(p.slot_id, p.addon_id)
  try { await deleteAddonPlacement(scope.value, p.slot_id, p.addon_id); await loadPlacements() }
  catch (e) { error.value = String(e) } finally { busy.value = null }
}
async function saveParams(p: AddonPlacement) {
  const k = key(p.slot_id, p.addon_id)
  const params: Record<string, string> = {}
  for (const s of paramSpecs(p.addon_id)) params[s.name] = editValue(p, s.name, s.spec.default)
  busy.value = k
  try { await putAddonPlacement({ scope: scope.value, slot_id: p.slot_id, addon_id: p.addon_id, params }); await loadPlacements() }
  catch (e) { error.value = String(e) } finally { busy.value = null }
}

onMounted(() => {
  tileStyleNode = document.createElement('style')
  tileStyleNode.id = 'addon-tile-previews'
  document.head.appendChild(tileStyleNode)
  loadAll()
})
onUnmounted(() => { tileStyleNode?.remove(); clearTimeout(previewTimer) })
</script>

<template>
  <div class="addons-scroll">
    <div class="addons">
      <div class="crumb"><RouterLink to="/admin">{{ t('pages.addonsPage.crumbAdmin') }}</RouterLink> <span>/</span> <b>{{ t('pages.addonsPage.crumbAddons') }}</b></div>

      <div class="head">
        <h1><span class="i-carbon-assembly-cluster"></span> {{ t('pages.addonsPage.heading') }}</h1>
        <SearchSelect
          :model-value="scope" :options="scopeOptions"
          label-key="label" value-key="value" icon-key="icon"
          :searchable="false" :clearable="false" class="scope-sel"
          @update:model-value="onScopeChange"
        />
      </div>
      <p class="lede">
        {{ t('pages.addonsPage.lede') }}
      </p>

      <ErrorBanner v-if="error" :message="error" dismissible @dismiss="error = ''" />
      <LoadingPlaceholder v-if="loading" :text="t('pages.addonsPage.loading')" spinner />

      <div v-else class="layout">
        <!-- LEFT: controls -->
        <div class="controls">
          <div class="section-label">{{ t('pages.addonsPage.placedEffects') }}</div>
          <EmptyState v-if="!placements.length" compact>
            {{ t('pages.addonsPage.noEffects') }}
          </EmptyState>

          <div v-for="p in placements" :key="key(p.slot_id, p.addon_id)" class="effect">
            <div class="effect-head">
              <span class="ename">{{ displayName(p.addon_id) }}</span>
              <span class="eon">{{ t('pages.addonsPage.on') }} <b>{{ slotLabel(p.slot_id) }}</b></span>
              <div class="effect-actions">
                <span class="scan" :class="scanState(p)">
                  <span v-if="scanState(p) === 'ok'" class="i-carbon-checkmark-filled"></span>
                  <span v-else-if="scanState(p) === 'warn'" class="i-carbon-warning-alt-filled"></span>
                  <span v-else class="i-carbon-close-filled"></span>
                  {{ scanState(p) === 'ok' ? t('pages.addonsPage.scanClean') : scanState(p) === 'warn' ? t('pages.addonsPage.scanWarnings', { n: warnCount(p) }) : t('pages.addonsPage.scanRejected') }}
                </span>
                <IconButton :icon="expanded === key(p.slot_id, p.addon_id) ? 'i-carbon-chevron-down' : 'i-carbon-chevron-right'"
                  :label="t('pages.addonsPage.configure')" size="sm"
                  @click="expanded = expanded === key(p.slot_id, p.addon_id) ? null : key(p.slot_id, p.addon_id)" />
                <IconButton icon="i-carbon-trash-can" :label="t('pages.addonsPage.remove')" variant="danger" size="sm"
                  :disabled="busy === key(p.slot_id, p.addon_id)" @click="removeAddon(p)" />
              </div>
            </div>

            <div v-if="expanded === key(p.slot_id, p.addon_id)" class="drawer">
              <EmptyState v-if="!paramSpecs(p.addon_id).length" compact>{{ t('pages.addonsPage.noParams') }}</EmptyState>
              <div v-for="ps in paramSpecs(p.addon_id)" :key="ps.name" class="field">
                <template v-if="ps.spec.control === 'color'">
                  <label>{{ ps.spec.label || ps.name }}</label>
                  <ColorSeedInput :model-value="editValue(p, ps.name, ps.spec.default)"
                    @update:model-value="(v: string) => setEdit(p, ps.name, v)" />
                </template>
                <ManifestField v-else
                  :field="fieldSpec(ps.name, ps.spec)"
                  :value="editValue(p, ps.name, ps.spec.default)"
                  :read-only="false"
                  @update="(_n: string, v: string) => setEdit(p, ps.name, v)" />
              </div>
              <button v-if="isDirty(p)" class="btn primary" :disabled="busy === key(p.slot_id, p.addon_id)"
                @click="saveParams(p)">{{ t('pages.addonsPage.saveParameters') }}</button>
              <div class="report" :class="{ blocked: p.scan.rejected }">
                <span :class="p.scan.rejected ? 'i-carbon-shield' : 'i-carbon-shield-checkmark'"></span>
                {{ p.scan.rejected ? t('pages.addonsPage.reportBlocked')
                   : (p.scan.findings.length ? t('pages.addonsPage.reportNotes', { n: p.scan.findings.length })
                   : t('pages.addonsPage.reportClean')) }}
              </div>
            </div>
          </div>

          <div class="section-label add-label">{{ t('pages.addonsPage.addEffect') }}</div>
          <div class="picker">
            <div class="picker-bar">
              <SearchSelect
                :model-value="pickerRegion" :options="regionOptions"
                label-key="label" value-key="value" icon-key="icon"
                :searchable="false" class="region-sel"
                @update:model-value="(v: string | string[]) => (pickerRegion = Array.isArray(v) ? (v[0] ?? '') : v)"
              />
              <span class="picker-count">{{ t('pages.addonsPage.effectCount', { n: pickerTiles.length }) }}</span>
            </div>

            <EmptyState v-if="!pickerTiles.length" compact>
              {{ t('pages.addonsPage.nothingAvailable') }}
            </EmptyState>
            <div v-else class="gallery">
              <div v-for="tile in pickerTiles" :key="tile.id" class="tile-card">
                <!-- live mini-preview: the addon's hash-scoped CSS on a slot-shaped element -->
                <div class="tile" :class="[tile.preview_class, `fx-tile--${tile.preview_slot || 'card'}`]">
                  <div class="tile-inner">
                    <template v-if="tile.preview_slot === 'site-header'"><b>Test Blog</b><span class="tn">Wikis · Notes</span></template>
                    <template v-else-if="tile.preview_slot === 'card'"><b>yest</b><span class="tn">8 notes</span></template>
                    <template v-else-if="tile.preview_slot === 'page-background'"><span class="glyph">$ _</span></template>
                    <template v-else-if="tile.preview_slot === 'masthead'"><b>Masthead</b></template>
                    <template v-else-if="tile.preview_slot === 'site-footer'"><span class="tn">Powered by Sakka</span></template>
                    <template v-else><b>Aa</b><span class="tn">content</span></template>
                  </div>
                </div>
                <div class="tile-meta">
                  <div class="tile-name">{{ tile.manifest.name || tile.id }}
                    <span class="tile-region">{{ slotLabel(tile.preview_slot || '') }}</span>
                  </div>
                  <div class="tile-desc">{{ tile.manifest.meta?.description || '' }}</div>
                  <button class="add-btn" :disabled="busy === key(tileSlot(tile), tile.id)" @click="addAddon(tile)">
                    <span class="i-carbon-add"></span> {{ t('pages.addonsPage.add') }}
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- RIGHT: sticky live preview -->
        <div class="preview-col">
          <div class="preview-frame">
            <FixturePreview :custom-css="previewCss" />
          </div>
          <p class="preview-note">{{ t('pages.addonsPage.previewNote') }}</p>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.addons-scroll { flex: 1; min-height: 0; overflow-y: auto; }
.addons { padding: 1.4rem 1.8rem 4rem; max-width: 1280px; }
.crumb { font-size: .78rem; color: var(--admin-muted); margin-bottom: .9rem; display: flex; gap: .45rem; }
.crumb a { color: var(--admin-muted); text-decoration: none; }
.crumb b { color: var(--admin-fg); }
.head { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: .6rem 1rem; margin-bottom: .4rem; }
.head h1 { font-size: 1.5rem; font-weight: 700; display: flex; align-items: center; gap: .55rem; }
.head h1 span { color: var(--admin-accent); }
/* Sized by their trigger, so the clear button stays inside it; never wider
   than the row on a phone. */
.scope-sel, .region-sel { max-width: 100%; }
.lede { font-size: .85rem; color: var(--admin-muted); max-width: 70ch; line-height: 1.55; margin: .3rem 0 1.4rem; }
.lede b { color: var(--admin-fg); }

/* Split: controls scroll, preview sticky. */
.layout { display: grid; grid-template-columns: minmax(0, 1.25fr) minmax(0, 1fr); gap: 1.6rem; align-items: start; }
@media (max-width: 1000px) { .layout { grid-template-columns: 1fr; } .preview-col { position: static !important; } }

.section-label { font-size: .72rem; text-transform: uppercase; letter-spacing: .05em; color: var(--admin-muted); font-weight: 600; margin: .2rem 0 .7rem; }
.add-label { margin-top: 1.5rem; }

/* Placed effect cards */
.effect { background: var(--admin-surface); border: 1px solid var(--admin-border); border-radius: 12px; margin-bottom: .9rem; overflow: hidden; }
.effect-head { display: flex; flex-wrap: wrap; align-items: center; gap: .6rem; padding: .8rem 1rem; }
.ename { font-weight: 600; font-size: .92rem; }
.eon { font-size: .73rem; color: var(--admin-muted); } .eon b { color: var(--admin-muted); font-weight: 600; }
.effect-actions { display: flex; align-items: center; gap: .6rem; margin-left: auto; }
.scan { display: inline-flex; align-items: center; gap: .35rem; font-size: .74rem; font-weight: 600; padding: .22rem .55rem; border-radius: 999px; }
.scan.ok { background: #ecfdf5; color: #047857; }
.scan.warn { background: #fffbeb; color: #b45309; }
.scan.rej { background: #fef2f2; color: #b91c1c; }
.drawer { padding: .9rem 1.1rem 1.1rem; background: var(--admin-surface); border-top: 1px dashed var(--admin-border); display: grid; gap: .8rem; }
.field { display: flex; flex-direction: column; gap: .3rem; }
.field > label { font-size: .78rem; font-weight: 600; color: var(--admin-fg); }
.btn { font-size: .85rem; font-weight: 600; padding: .5rem 1rem; border-radius: 8px; border: 1px solid var(--admin-border); background: var(--admin-surface); cursor: pointer; justify-self: start; }
.btn.primary { background: var(--admin-accent); color: #fff; border-color: var(--admin-accent); }
.report { display: flex; align-items: center; gap: .45rem; font-size: .76rem; color: var(--admin-muted); background: var(--admin-surface); border: 1px solid var(--admin-border); border-radius: 8px; padding: .5rem .7rem; }
.report.blocked { border-color: #fecaca; color: #b91c1c; }

/* Picker gallery */
.picker-bar { display: flex; flex-wrap: wrap; align-items: center; gap: .8rem; margin-bottom: .8rem; }
.picker-count { font-size: .76rem; color: var(--admin-muted); }
.gallery { display: grid; grid-template-columns: repeat(auto-fill, minmax(180px, 1fr)); gap: .9rem; }
.tile-card { background: var(--admin-surface); border: 1px solid var(--admin-border); border-radius: 12px; overflow: hidden; display: flex; flex-direction: column; transition: box-shadow .15s, border-color .15s; }
.tile-card:hover { box-shadow: 0 6px 20px rgba(0,0,0,.07); border-color: #c7cbf2; }

/* base look of each preview tile; the addon's effect is injected via .sakka-fx-<id> */
.tile { height: 104px; position: relative; overflow: hidden; display: flex; align-items: center; justify-content: center; background: #f1f2f4; } /* theme-token-allow: effect preview mockup tile */
.tile-inner { display: flex; flex-direction: column; align-items: center; gap: 2px; position: relative; z-index: 1; }
.tile-inner b { font-size: 12px; } .tile-inner .tn { font-size: 10px; color: var(--admin-muted); }
.fx-tile--page-background { background: #0d100e; } /* theme-token-allow: effect preview mockup tile */
.fx-tile--page-background .glyph { color: #7fdc8a; font: 600 13px ui-monospace, monospace; } /* theme-token-allow: effect preview mockup tile */
.fx-tile--page-background .tn { color: #6b7280; } /* theme-token-allow: effect preview mockup tile */
.fx-tile--site-header { background: #fff; align-items: flex-start; padding-top: 14px; } /* theme-token-allow: effect preview mockup tile */
.fx-tile--site-footer { background: #f8fafc; } /* theme-token-allow: effect preview mockup tile */
.fx-tile--card { background: #eef0f4; } /* theme-token-allow: effect preview mockup tile */
.fx-tile--card .tile-inner { background: #fff; border-radius: 8px; padding: 10px 14px; box-shadow: 0 1px 2px rgba(0,0,0,.06); } /* theme-token-allow: effect preview mockup tile */
.fx-tile--content-frame { background: #fbfbfc; } /* theme-token-allow: effect preview mockup tile */
.fx-tile--masthead { background: var(--admin-accent-soft); }
.tile-meta { padding: .65rem .8rem .8rem; display: flex; flex-direction: column; gap: .25rem; flex: 1; }
.tile-name { font-weight: 600; font-size: .86rem; display: flex; align-items: baseline; gap: .4rem; flex-wrap: wrap; }
.tile-region { font-size: .68rem; color: var(--admin-muted); background: var(--admin-bg); padding: .03rem .35rem; border-radius: 4px; font-weight: 500; }
.tile-desc { font-size: .74rem; color: var(--admin-muted); flex: 1; line-height: 1.4; }
.add-btn { align-self: flex-start; display: inline-flex; align-items: center; gap: .3rem; margin-top: .3rem; font-size: .8rem; font-weight: 600; color: var(--admin-accent); background: #eef0fb; border: 1px solid #c7cbf2; border-radius: 7px; padding: .35rem .7rem; cursor: pointer; }
.add-btn:hover { background: #e3e6f9; }
.add-btn:disabled { opacity: .5; cursor: default; }

/* Sticky preview */
.preview-col { position: sticky; top: 1rem; }
.preview-frame { border: 1px solid var(--admin-border); border-radius: 12px; overflow: hidden; height: 440px; background: var(--admin-bg); }
.preview-frame :deep(iframe) { width: 100%; height: 100%; border: 0; }
.preview-note { font-size: .75rem; color: var(--admin-muted); text-align: center; margin-top: .6rem; }
</style>
