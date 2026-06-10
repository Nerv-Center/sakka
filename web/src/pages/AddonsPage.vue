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
  { label: 'Site-wide · all pages', value: 'default', icon: 'i-carbon-earth' },
  { label: 'Homepage', value: 'homepage', icon: 'i-carbon-home' },
  ...spaces.value.map(s => ({ label: s.name || s.slug, value: `space.${s.slug}`, icon: 'i-carbon-cube' })),
])

const typeById = computed(() => Object.fromEntries(types.value.map(t => [t.id, t])))
const slotById = computed(() => Object.fromEntries(slots.value.map(s => [s.id, s])))

const regionOptions = computed(() => [
  { label: 'All regions', value: '', icon: 'i-carbon-apps' },
  ...slots.value.map(s => ({ label: s.label, value: s.id, icon: 'i-carbon-screen' })),
])

const slotLabel = (slotId: string) => slotById.value[slotId]?.label ?? slotId
const displayName = (addonId: string) => typeById.value[addonId]?.manifest.name || addonId

const placedKeys = computed(() => new Set(placements.value.map(p => key(p.slot_id, p.addon_id))))

/** Which slot a tile would place onto: the picked region if the addon supports
 *  it, otherwise the addon's primary slot. */
function tileSlot(t: AddonType): string {
  return pickerRegion.value && t.manifest.slots.includes(pickerRegion.value)
    ? pickerRegion.value
    : (t.preview_slot || t.manifest.slots[0] || '')
}

/** Addons offered in the picker: compatible with the chosen region (or all),
 *  and not already placed on the slot they'd land on. */
const pickerTiles = computed(() =>
  types.value.filter((t) => {
    if (!t.manifest.slots.length) return false
    if (pickerRegion.value && !t.manifest.slots.includes(pickerRegion.value)) return false
    return !placedKeys.value.has(key(tileSlot(t), t.id))
  }),
)

// Every addon's hash-scoped preview CSS, concatenated. Each is scoped to its
// own `.sakka-fx-<id>` class, so injecting them all at once never collides —
// even two addons on the same slot. Pushed into a <style> in the document head.
const allTilePreviewCss = computed(() =>
  types.value.map(t => t.preview_css || '').filter(Boolean).join('\n'),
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
    const [s, t, sp] = await Promise.all([getAddonSlots(), getAddonTypes(), listSpaces()])
    slots.value = s
    types.value = t
    spaces.value = sp.map((x: { slug: string; name?: string }) => ({ slug: x.slug, name: x.name || x.slug }))
    if (tileStyleNode) tileStyleNode.textContent = allTilePreviewCss.value
    await loadPlacements()
  } catch (e) {
    error.value = e instanceof Error ? e.message : 'Failed to load addons'
  } finally { loading.value = false }
}
async function onScopeChange(v: string | string[]) {
  scope.value = Array.isArray(v) ? (v[0] ?? '') : v
  expanded.value = null; pickerRegion.value = ''
  try { await loadPlacements() } catch (e) { error.value = String(e) }
}
async function addAddon(t: AddonType) {
  const slot = tileSlot(t)
  if (!slot) return
  const params: Record<string, string> = {}
  for (const [n, spec] of Object.entries(t.manifest.params ?? {})) params[n] = spec.default
  busy.value = key(slot, t.id)
  try { await putAddonPlacement({ scope: scope.value, slot_id: slot, addon_id: t.id, params }); await loadPlacements() }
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
      <div class="crumb"><RouterLink to="/admin">Admin</RouterLink> <span>/</span> <b>Addons</b></div>

      <div class="head">
        <h1><span class="i-carbon-assembly-cluster"></span> Addons</h1>
        <SearchSelect
          :model-value="scope" :options="scopeOptions"
          label-key="label" value-key="value" icon-key="icon"
          :searchable="false" class="scope-sel"
          @update:model-value="onScopeChange"
        />
      </div>
      <p class="lede">
        Drop discrete visual effects onto a theme's regions. Every addon is
        <b>validated and scoped on save</b> — it can only style its slot, never reach
        the CMS, and is checked for performance. The preview updates live as you adjust.
      </p>

      <ErrorBanner v-if="error" :message="error" dismissible @dismiss="error = ''" />
      <LoadingPlaceholder v-if="loading" text="Loading addons…" spinner />

      <div v-else class="layout">
        <!-- LEFT: controls -->
        <div class="controls">
          <div class="section-label">Placed effects</div>
          <EmptyState v-if="!placements.length" compact>
            No effects on this scope yet — add one below.
          </EmptyState>

          <div v-for="p in placements" :key="key(p.slot_id, p.addon_id)" class="effect">
            <div class="effect-head">
              <span class="ename">{{ displayName(p.addon_id) }}</span>
              <span class="eon">on <b>{{ slotLabel(p.slot_id) }}</b></span>
              <span class="spacer"></span>
              <span class="scan" :class="scanState(p)">
                <span v-if="scanState(p) === 'ok'" class="i-carbon-checkmark-filled"></span>
                <span v-else-if="scanState(p) === 'warn'" class="i-carbon-warning-alt-filled"></span>
                <span v-else class="i-carbon-close-filled"></span>
                {{ scanState(p) === 'ok' ? 'Clean' : scanState(p) === 'warn' ? `${warnCount(p)} warning${warnCount(p) > 1 ? 's' : ''}` : 'Rejected' }}
              </span>
              <IconButton :icon="expanded === key(p.slot_id, p.addon_id) ? 'i-carbon-chevron-down' : 'i-carbon-chevron-right'"
                label="Configure" size="sm"
                @click="expanded = expanded === key(p.slot_id, p.addon_id) ? null : key(p.slot_id, p.addon_id)" />
              <IconButton icon="i-carbon-trash-can" label="Remove" variant="danger" size="sm"
                :disabled="busy === key(p.slot_id, p.addon_id)" @click="removeAddon(p)" />
            </div>

            <div v-if="expanded === key(p.slot_id, p.addon_id)" class="drawer">
              <EmptyState v-if="!paramSpecs(p.addon_id).length" compact>This addon takes no parameters.</EmptyState>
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
                @click="saveParams(p)">Save parameters</button>
              <div class="report" :class="{ blocked: p.scan.rejected }">
                <span :class="p.scan.rejected ? 'i-carbon-shield' : 'i-carbon-shield-checkmark'"></span>
                {{ p.scan.rejected ? 'Blocked — fix to render'
                   : (p.scan.findings.length ? `${p.scan.findings.length} performance note${p.scan.findings.length > 1 ? 's' : ''}`
                   : 'No issues — scoped, no external resources.') }}
              </div>
            </div>
          </div>

          <div class="section-label add-label">Add an effect</div>
          <div class="picker">
            <div class="picker-bar">
              <SearchSelect
                :model-value="pickerRegion" :options="regionOptions"
                label-key="label" value-key="value" icon-key="icon"
                :searchable="false" class="region-sel"
                @update:model-value="(v: string | string[]) => (pickerRegion = Array.isArray(v) ? (v[0] ?? '') : v)"
              />
              <span class="picker-count">{{ pickerTiles.length }} effect{{ pickerTiles.length === 1 ? '' : 's' }}</span>
            </div>

            <EmptyState v-if="!pickerTiles.length" compact>
              Nothing available for this region — every compatible effect is already placed.
            </EmptyState>
            <div v-else class="gallery">
              <div v-for="t in pickerTiles" :key="t.id" class="tile-card">
                <!-- live mini-preview: the addon's hash-scoped CSS on a slot-shaped element -->
                <div class="tile" :class="[t.preview_class, `fx-tile--${t.preview_slot || 'card'}`]">
                  <div class="tile-inner">
                    <template v-if="t.preview_slot === 'site-header'"><b>Test Blog</b><span class="tn">Wikis · Notes</span></template>
                    <template v-else-if="t.preview_slot === 'card'"><b>yest</b><span class="tn">8 notes</span></template>
                    <template v-else-if="t.preview_slot === 'page-background'"><span class="glyph">$ _</span></template>
                    <template v-else-if="t.preview_slot === 'masthead'"><b>Masthead</b></template>
                    <template v-else-if="t.preview_slot === 'site-footer'"><span class="tn">Powered by Sakka</span></template>
                    <template v-else><b>Aa</b><span class="tn">content</span></template>
                  </div>
                </div>
                <div class="tile-meta">
                  <div class="tile-name">{{ t.manifest.name || t.id }}
                    <span class="tile-region">{{ slotLabel(t.preview_slot || '') }}</span>
                  </div>
                  <div class="tile-desc">{{ t.manifest.meta?.description || '' }}</div>
                  <button class="add-btn" :disabled="busy === key(tileSlot(t), t.id)" @click="addAddon(t)">
                    <span class="i-carbon-add"></span> Add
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
          <p class="preview-note">Live preview · effects re-resolve from the scanner as you edit.</p>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.addons-scroll { flex: 1; min-height: 0; overflow-y: auto; }
.addons { padding: 1.4rem 1.8rem 4rem; max-width: 1280px; }
.crumb { font-size: .78rem; color: #9ca3af; margin-bottom: .9rem; display: flex; gap: .45rem; }
.crumb a { color: #6b7280; text-decoration: none; }
.crumb b { color: #1f2937; }
.head { display: flex; align-items: center; justify-content: space-between; gap: 1rem; margin-bottom: .4rem; }
.head h1 { font-size: 1.5rem; font-weight: 700; display: flex; align-items: center; gap: .55rem; }
.head h1 span { color: #4338ca; }
.scope-sel { min-width: 240px; }
.lede { font-size: .85rem; color: #6b7280; max-width: 70ch; line-height: 1.55; margin: .3rem 0 1.4rem; }
.lede b { color: #374151; }

/* Split: controls scroll, preview sticky. */
.layout { display: grid; grid-template-columns: minmax(0, 1.25fr) minmax(0, 1fr); gap: 1.6rem; align-items: start; }
@media (max-width: 1000px) { .layout { grid-template-columns: 1fr; } .preview-col { position: static !important; } }

.section-label { font-size: .72rem; text-transform: uppercase; letter-spacing: .05em; color: #9ca3af; font-weight: 600; margin: .2rem 0 .7rem; }
.add-label { margin-top: 1.5rem; }

/* Placed effect cards */
.effect { background: #fff; border: 1px solid #e5e7eb; border-radius: 12px; margin-bottom: .9rem; overflow: hidden; }
.effect-head { display: flex; align-items: center; gap: .6rem; padding: .8rem 1rem; }
.ename { font-weight: 600; font-size: .92rem; }
.eon { font-size: .73rem; color: #9ca3af; } .eon b { color: #6b7280; font-weight: 600; }
.spacer { flex: 1; }
.scan { display: inline-flex; align-items: center; gap: .35rem; font-size: .74rem; font-weight: 600; padding: .22rem .55rem; border-radius: 999px; }
.scan.ok { background: #ecfdf5; color: #047857; }
.scan.warn { background: #fffbeb; color: #b45309; }
.scan.rej { background: #fef2f2; color: #b91c1c; }
.drawer { padding: .9rem 1.1rem 1.1rem; background: #fcfcfd; border-top: 1px dashed #eceef1; display: grid; gap: .8rem; }
.field { display: flex; flex-direction: column; gap: .3rem; }
.field > label { font-size: .78rem; font-weight: 600; color: #374151; }
.btn { font-size: .85rem; font-weight: 600; padding: .5rem 1rem; border-radius: 8px; border: 1px solid #e5e7eb; background: #fff; cursor: pointer; justify-self: start; }
.btn.primary { background: #4338ca; color: #fff; border-color: #4338ca; }
.report { display: flex; align-items: center; gap: .45rem; font-size: .76rem; color: #6b7280; background: #fff; border: 1px solid #eceef1; border-radius: 8px; padding: .5rem .7rem; }
.report.blocked { border-color: #fecaca; color: #b91c1c; }

/* Picker gallery */
.picker-bar { display: flex; align-items: center; gap: .8rem; margin-bottom: .8rem; }
.region-sel { min-width: 200px; }
.picker-count { font-size: .76rem; color: #9ca3af; }
.gallery { display: grid; grid-template-columns: repeat(auto-fill, minmax(180px, 1fr)); gap: .9rem; }
.tile-card { background: #fff; border: 1px solid #e5e7eb; border-radius: 12px; overflow: hidden; display: flex; flex-direction: column; transition: box-shadow .15s, border-color .15s; }
.tile-card:hover { box-shadow: 0 6px 20px rgba(0,0,0,.07); border-color: #c7cbf2; }

/* base look of each preview tile; the addon's effect is injected via .sakka-fx-<id> */
.tile { height: 104px; position: relative; overflow: hidden; display: flex; align-items: center; justify-content: center; background: #f1f2f4; }
.tile-inner { display: flex; flex-direction: column; align-items: center; gap: 2px; position: relative; z-index: 1; }
.tile-inner b { font-size: 12px; } .tile-inner .tn { font-size: 10px; color: #9ca3af; }
.fx-tile--page-background { background: #0d100e; }
.fx-tile--page-background .glyph { color: #7fdc8a; font: 600 13px ui-monospace, monospace; }
.fx-tile--page-background .tn { color: #6b7280; }
.fx-tile--site-header { background: #fff; align-items: flex-start; padding-top: 14px; }
.fx-tile--site-footer { background: #f8fafc; }
.fx-tile--card { background: #eef0f4; }
.fx-tile--card .tile-inner { background: #fff; border-radius: 8px; padding: 10px 14px; box-shadow: 0 1px 2px rgba(0,0,0,.06); }
.fx-tile--content-frame { background: #fbfbfc; }
.fx-tile--masthead { background: #eef2ff; }
.tile-meta { padding: .65rem .8rem .8rem; display: flex; flex-direction: column; gap: .25rem; flex: 1; }
.tile-name { font-weight: 600; font-size: .86rem; display: flex; align-items: baseline; gap: .4rem; flex-wrap: wrap; }
.tile-region { font-size: .68rem; color: #9ca3af; background: #f3f4f6; padding: .03rem .35rem; border-radius: 4px; font-weight: 500; }
.tile-desc { font-size: .74rem; color: #6b7280; flex: 1; line-height: 1.4; }
.add-btn { align-self: flex-start; display: inline-flex; align-items: center; gap: .3rem; margin-top: .3rem; font-size: .8rem; font-weight: 600; color: #4338ca; background: #eef0fb; border: 1px solid #c7cbf2; border-radius: 7px; padding: .35rem .7rem; cursor: pointer; }
.add-btn:hover { background: #e3e6f9; }
.add-btn:disabled { opacity: .5; cursor: default; }

/* Sticky preview */
.preview-col { position: sticky; top: 1rem; }
.preview-frame { border: 1px solid #e5e7eb; border-radius: 12px; overflow: hidden; height: 440px; background: #fff; }
.preview-frame :deep(iframe) { width: 100%; height: 100%; border: 0; }
.preview-note { font-size: .75rem; color: #9ca3af; text-align: center; margin-top: .6rem; }
</style>
