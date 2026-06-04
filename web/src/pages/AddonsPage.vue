<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import {
  getAddonSlots, getAddonTypes, getAddonPlacements,
  putAddonPlacement, deleteAddonPlacement, listSpaces,
  type AddonSlot, type AddonType, type AddonPlacement, type AddonParam,
} from '@/api/client'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import IconButton from '@/components/ui/IconButton.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ManifestField, { type ManifestFieldSpec } from '@/components/theme/ManifestField.vue'
import ColorSeedInput from '@/components/ui/ColorSeedInput.vue'

const scope = ref('default')
const slots = ref<AddonSlot[]>([])
const types = ref<AddonType[]>([])
const placements = ref<AddonPlacement[]>([])
const spaces = ref<{ slug: string; name: string }[]>([])
const loading = ref(true)
const error = ref('')

const expanded = ref<string | null>(null)
const pickerSlot = ref<string | null>(null)
const busy = ref<string | null>(null)
// Local per-placement param edits, keyed by `${slot}/${addon}`.
const edits = ref<Record<string, Record<string, string>>>({})

const key = (slotId: string, addonId: string) => `${slotId}/${addonId}`

const scopeOptions = computed(() => [
  { label: 'Site-wide · all pages', value: 'default', icon: 'i-carbon-earth' },
  { label: 'Homepage', value: 'homepage', icon: 'i-carbon-home' },
  ...spaces.value.map(s => ({ label: s.name || s.slug, value: `space.${s.slug}`, icon: 'i-carbon-cube' })),
])

const placedBySlot = computed(() => {
  const m: Record<string, AddonPlacement[]> = {}
  for (const p of placements.value) (m[p.slot_id] ??= []).push(p)
  return m
})

const typeById = computed(() => Object.fromEntries(types.value.map(t => [t.id, t])))

function compatibleTypes(slotId: string) {
  const placed = new Set((placedBySlot.value[slotId] ?? []).map(p => p.addon_id))
  return types.value
    .filter(t => (t.manifest.slots.length === 0 || t.manifest.slots.includes(slotId)) && !placed.has(t.id))
    .map(t => ({ label: t.manifest.name || t.id, value: t.id, icon: 'i-carbon-3d-cursor' }))
}

function displayName(p: AddonPlacement) {
  return typeById.value[p.addon_id]?.manifest.name || p.addon_id
}

function paramSpecs(p: AddonPlacement): { name: string; spec: AddonParam }[] {
  return Object.entries(typeById.value[p.addon_id]?.manifest.params ?? {})
    .map(([name, spec]) => ({ name, spec }))
}

/** Adapt an addon param into the theme editor's field shape, so addon params
 *  render with the same rich controls (slider / colour / dropdown) as theme
 *  tokens via ManifestField. */
function fieldSpec(name: string, spec: AddonParam): ManifestFieldSpec {
  return {
    varName: name,
    label: spec.label || name,
    spec: {
      control: spec.control ?? 'text',
      label: spec.label,
      options: spec.options,
      min: spec.min,
      max: spec.max,
      step: spec.step,
    },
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
}

const isDirty = (p: AddonPlacement) => !!edits.value[key(p.slot_id, p.addon_id)]

async function loadPlacements() {
  placements.value = await getAddonPlacements(scope.value)
  edits.value = {}
}

async function loadAll() {
  loading.value = true
  error.value = ''
  try {
    const [s, t, sp] = await Promise.all([getAddonSlots(), getAddonTypes(), listSpaces()])
    slots.value = s
    types.value = t
    spaces.value = sp.map((x: { slug: string; name?: string }) => ({ slug: x.slug, name: x.name || x.slug }))
    await loadPlacements()
  } catch (e) {
    error.value = e instanceof Error ? e.message : 'Failed to load addons'
  } finally {
    loading.value = false
  }
}

async function onScopeChange(v: string) {
  scope.value = v
  expanded.value = null
  pickerSlot.value = null
  try { await loadPlacements() } catch (e) { error.value = String(e) }
}

async function addAddon(slotId: string, addonId: string) {
  if (!addonId) return
  const params: Record<string, string> = {}
  for (const [n, spec] of Object.entries(typeById.value[addonId]?.manifest.params ?? {})) params[n] = spec.default
  busy.value = key(slotId, addonId)
  try {
    await putAddonPlacement({ scope: scope.value, slot_id: slotId, addon_id: addonId, params })
    pickerSlot.value = null
    await loadPlacements()
  } catch (e) { error.value = String(e) } finally { busy.value = null }
}

async function removeAddon(p: AddonPlacement) {
  busy.value = key(p.slot_id, p.addon_id)
  try { await deleteAddonPlacement(scope.value, p.slot_id, p.addon_id); await loadPlacements() }
  catch (e) { error.value = String(e) } finally { busy.value = null }
}

async function saveParams(p: AddonPlacement) {
  const k = key(p.slot_id, p.addon_id)
  const params: Record<string, string> = {}
  for (const s of paramSpecs(p)) params[s.name] = editValue(p, s.name, s.spec.default)
  busy.value = k
  try { await putAddonPlacement({ scope: scope.value, slot_id: p.slot_id, addon_id: p.addon_id, params }); await loadPlacements() }
  catch (e) { error.value = String(e) } finally { busy.value = null }
}

function scanState(p: AddonPlacement): 'ok' | 'warn' | 'rej' {
  if (p.scan.rejected) return 'rej'
  return p.scan.findings.some(f => f.severity === 'warn') ? 'warn' : 'ok'
}
const warnCount = (p: AddonPlacement) => p.scan.findings.filter(f => f.severity === 'warn').length

onMounted(loadAll)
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
      the CMS, and is checked for performance. Effects that fail validation don't render.
    </p>

    <ErrorBanner v-if="error" :message="error" dismissible @dismiss="error = ''" />
    <LoadingPlaceholder v-if="loading" text="Loading addons…" spinner />

    <template v-else>
      <div v-for="slot in slots" :key="slot.id" class="slot">
        <div class="slot-head">
          <div class="slot-icon"><span class="i-carbon-screen"></span></div>
          <div class="slot-meta">
            <div class="name">{{ slot.label }} <code>{{ slot.container }}</code></div>
            <div class="desc">{{ slot.description }}</div>
          </div>
          <span class="count" :class="{ empty: !(placedBySlot[slot.id]?.length) }">
            {{ placedBySlot[slot.id]?.length ? `${placedBySlot[slot.id].length} placed` : 'empty' }}
          </span>
        </div>

        <div v-for="p in (placedBySlot[slot.id] ?? [])" :key="p.addon_id" class="addon">
          <div class="addon-row">
            <span class="addon-name">{{ displayName(p) }}</span>
            <code class="addon-type">{{ p.addon_id }}</code>
            <span class="spacer"></span>
            <span class="scan" :class="scanState(p)">
              <span v-if="scanState(p) === 'ok'" class="i-carbon-checkmark-filled"></span>
              <span v-else-if="scanState(p) === 'warn'" class="i-carbon-warning-alt-filled"></span>
              <span v-else class="i-carbon-close-filled"></span>
              {{ scanState(p) === 'ok' ? 'Clean' : scanState(p) === 'warn' ? `${warnCount(p)} warning${warnCount(p) > 1 ? 's' : ''}` : "Rejected · won't render" }}
            </span>
            <IconButton :icon="expanded === key(p.slot_id, p.addon_id) ? 'i-carbon-chevron-down' : 'i-carbon-chevron-right'"
              label="Configure" size="sm"
              @click="expanded = expanded === key(p.slot_id, p.addon_id) ? null : key(p.slot_id, p.addon_id)" />
            <IconButton icon="i-carbon-trash-can" label="Remove" variant="danger" size="sm"
              :disabled="busy === key(p.slot_id, p.addon_id)" @click="removeAddon(p)" />
          </div>

          <div v-if="expanded === key(p.slot_id, p.addon_id)" class="drawer">
            <div class="drawer-cols">
              <div class="params">
                <EmptyState v-if="!paramSpecs(p).length" compact>This addon takes no parameters.</EmptyState>
                <div v-for="ps in paramSpecs(p)" :key="ps.name" class="field">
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
                <button v-if="isDirty(p)" class="btn primary save" :disabled="busy === key(p.slot_id, p.addon_id)"
                  @click="saveParams(p)">Save parameters</button>
              </div>
              <div class="report" :class="{ blocked: p.scan.rejected }">
                <h4>
                  <span :class="p.scan.rejected ? 'i-carbon-shield' : 'i-carbon-shield-checkmark'"></span>
                  {{ p.scan.rejected ? 'Blocked — fix to render' : 'Scan report' }}
                </h4>
                <div v-if="!p.scan.findings.length" class="finding ok">
                  <span class="i-carbon-checkmark"></span><div>No issues — scoped, no external resources.</div>
                </div>
                <div v-for="(f, i) in p.scan.findings" :key="i" class="finding" :class="f.severity === 'reject' ? 'rej' : 'warn'">
                  <span :class="f.severity === 'reject' ? 'i-carbon-close-outline' : 'i-carbon-warning-alt'"></span>
                  <div>{{ f.message }} <code class="rule">{{ f.rule }}</code></div>
                </div>
              </div>
            </div>
          </div>
        </div>

        <div class="add-bar">
          <button v-if="pickerSlot !== slot.id" class="add-btn"
            :disabled="!compatibleTypes(slot.id).length"
            @click="pickerSlot = slot.id">
            <span class="i-carbon-add"></span>
            {{ compatibleTypes(slot.id).length ? 'Add addon' : 'No compatible addons installed' }}
          </button>
          <SearchSelect v-else
            :model-value="''" :options="compatibleTypes(slot.id)"
            label-key="label" value-key="value" icon-key="icon"
            searchable placeholder="Pick an addon for this slot…"
            @update:model-value="(v: string) => addAddon(slot.id, v)" />
        </div>
      </div>
    </template>
  </div>
  </div>
</template>

<style scoped>
.addons-scroll { flex: 1; min-height: 0; overflow-y: auto; }
.addons { padding: 1.4rem 1.8rem 4rem; max-width: 1100px; }
.crumb { font-size: .78rem; color: #9ca3af; margin-bottom: .9rem; display: flex; gap: .45rem; }
.crumb a { color: #6b7280; text-decoration: none; }
.crumb b { color: #1f2937; }
.head { display: flex; align-items: center; justify-content: space-between; gap: 1rem; margin-bottom: .4rem; }
.head h1 { font-size: 1.5rem; font-weight: 700; display: flex; align-items: center; gap: .55rem; }
.head h1 span { color: #4338ca; }
.scope-sel { min-width: 240px; }
.lede { font-size: .85rem; color: #6b7280; max-width: 70ch; line-height: 1.55; margin: .3rem 0 1.4rem; }
.lede b { color: #374151; }

.slot { background: #fff; border: 1px solid #e5e7eb; border-radius: 12px; margin-bottom: 1rem; overflow: hidden; }
.slot-head { display: flex; align-items: center; gap: .9rem; padding: 1rem 1.2rem; }
.slot-icon { width: 38px; height: 38px; border-radius: 9px; background: #f0f1f4; display: grid; place-items: center; color: #4b5563; flex-shrink: 0; }
.slot-meta { flex: 1; min-width: 0; }
.slot-meta .name { font-weight: 600; font-size: .95rem; display: flex; align-items: center; gap: .5rem; }
.slot-meta .name code { font-size: .72rem; color: #9ca3af; background: #f3f4f6; padding: .1rem .4rem; border-radius: 4px; }
.slot-meta .desc { font-size: .78rem; color: #9ca3af; margin-top: .15rem; }
.count { font-size: .74rem; color: #6b7280; background: #f3f4f6; padding: .2rem .55rem; border-radius: 999px; font-weight: 500; }
.count.empty { background: #f9fafb; color: #9ca3af; }

.addon { border-top: 1px solid #f0f1f3; }
.addon-row { display: flex; align-items: center; gap: .7rem; padding: .7rem 1.2rem; }
.addon-name { font-weight: 600; font-size: .88rem; }
.addon-type { font-size: .72rem; color: #9ca3af; }
.spacer { flex: 1; }
.scan { display: inline-flex; align-items: center; gap: .35rem; font-size: .74rem; font-weight: 600; padding: .22rem .55rem; border-radius: 999px; }
.scan.ok { background: #ecfdf5; color: #047857; }
.scan.warn { background: #fffbeb; color: #b45309; }
.scan.rej { background: #fef2f2; color: #b91c1c; }

.drawer { padding: .2rem 1.4rem 1.1rem; background: #fcfcfd; border-top: 1px dashed #eceef1; }
.drawer-cols { display: grid; grid-template-columns: 1fr 300px; gap: 1.5rem; padding-top: 1rem; }
@media (max-width: 880px) { .drawer-cols { grid-template-columns: 1fr; } }
.field { margin-bottom: .9rem; }
.field label { display: block; font-size: .78rem; font-weight: 600; color: #374151; margin-bottom: .35rem; }
.field input { width: 100%; padding: .45rem .6rem; border: 1px solid #e5e7eb; border-radius: 7px; font-size: .85rem; font-family: inherit; }
.save { margin-top: .3rem; }

.report { background: #fff; border: 1px solid #eceef1; border-radius: 9px; padding: .85rem 1rem; align-self: start; }
.report.blocked { border-color: #fecaca; }
.report h4 { font-size: .74rem; text-transform: uppercase; letter-spacing: .04em; color: #9ca3af; margin-bottom: .55rem; display: flex; align-items: center; gap: .4rem; }
.report.blocked h4 { color: #b91c1c; }
.finding { display: flex; gap: .5rem; font-size: .78rem; line-height: 1.45; padding: .28rem 0; color: #4b5563; }
.finding span { margin-top: .12rem; flex-shrink: 0; }
.finding.ok span { color: #10b981; }
.finding.warn span { color: #f59e0b; }
.finding.rej span { color: #ef4444; }
.finding .rule { color: #9ca3af; font-size: .72rem; }

.add-bar { border-top: 1px solid #f0f1f3; padding: .7rem 1.2rem; }
.add-btn { display: inline-flex; align-items: center; gap: .45rem; font-size: .82rem; font-weight: 500; color: #4338ca; background: #eef0fb; border: 1px dashed #c7cbf2; border-radius: 8px; padding: .5rem .85rem; cursor: pointer; }
.add-btn:disabled { color: #9ca3af; background: #f9fafb; border-color: #e5e7eb; cursor: not-allowed; }
.btn { font-size: .85rem; font-weight: 600; padding: .5rem 1rem; border-radius: 8px; border: 1px solid #e5e7eb; background: #fff; cursor: pointer; }
.btn.primary { background: #4338ca; color: #fff; border-color: #4338ca; }
</style>
