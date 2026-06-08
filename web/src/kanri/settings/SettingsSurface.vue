<script setup lang="ts">
/**
 * The single scope-aware settings surface. One component, two scopes (the
 * proven PostsPanel pattern): `scope = null` → instance/house; `scope = space`
 * → that space. The active scope drives WHICH registry rows render:
 *
 *   - instance: plain controls; instance-only + inheritable rows, all sections.
 *   - space:    a subset — inheritable rows wear the Inherited/Overridden
 *               indicator; instance-only sections vanish; the space-only
 *               Identity rows appear. adminOnlyInSpace rows (git/CDN assignment)
 *               render only for an instance admin.
 *
 * Reads: instance defaults from getSettings(); space overrides from getSpace()
 * (nullable columns on SpaceInfo). The effective/inherited state is derived in
 * the frontend — no new read API. Writes: instance → updateSettings(); space →
 * updateSpace(). Theme's space override is a SpaceInfo column write here (the
 * theme_assignments routing is handled by the existing updateSpace path).
 */
import { ref, computed, onMounted } from 'vue'
import { getSettings, updateSettings, getSpace, updateSpace } from '@/api/client'
import type { SpaceInfo, SettingsResponse, UpdateSettings, UpdateSpace } from '@/api/types'
import { useAuth } from '@/composables/useAuth'
import {
  SETTINGS_REGISTRY, scopeApplies, effectiveValue,
  type SettingDescriptor,
} from './settings-registry'
import InheritIndicator from './InheritIndicator.vue'
import SettingControl from './SettingControl.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import FormField from '@/components/ui/FormField.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import { toErrorMessage } from '@/utils/error'

const props = withDefaults(defineProps<{ scope?: SpaceInfo | null }>(), { scope: null })

const { isAdmin } = useAuth()

const loading = ref(true)
const error = ref('')
const saving = ref(false)
const savedFlash = ref(false)

const settings = ref<SettingsResponse | null>(null)
const space = ref<SpaceInfo | null>(null)

// Working copy of instance default values, keyed by descriptor.key.
const instanceValues = ref<Record<string, string>>({})
// Working copy of space override values (null/'' = inherit), keyed by key.
const spaceOverrides = ref<Record<string, string | null>>({})

const themes = computed(() => settings.value?.themes ?? [])

// ── Which rows render at this scope ──────────────────────────────────────────
const applies = computed(() => scopeApplies(props.scope?.slug ?? null))
const visibleDescriptors = computed(() =>
  SETTINGS_REGISTRY.filter(applies.value).filter(d => {
    // adminOnlyInSpace rows appear in a SPACE only for an instance admin.
    if (props.scope && d.adminOnlyInSpace) return isAdmin.value
    return true
  }),
)

// Group → descriptors, preserving registry order within a group.
const groups = computed(() => {
  const map = new Map<string, SettingDescriptor[]>()
  for (const d of visibleDescriptors.value) {
    if (!map.has(d.group)) map.set(d.group, [])
    map.get(d.group)!.push(d)
  }
  return [...map.entries()].map(([title, descriptors]) => ({ title, descriptors }))
})

const scopeBadge = computed(() =>
  props.scope ? `SPACE · ${props.scope.name}` : 'INSTANCE',
)

// ── Value plumbing ───────────────────────────────────────────────────────────
// Instance default for a descriptor, read from the GET /settings response.
function readInstanceDefault(d: SettingDescriptor, s: SettingsResponse): string {
  const cfg = s.config as unknown as Record<string, unknown>
  const v = d.instanceField ? cfg[d.instanceField] : undefined
  return v == null ? '' : String(v)
}

// Space override (raw column value) for a descriptor, read from SpaceInfo.
function readSpaceField(d: SettingDescriptor, sp: SpaceInfo): string | null {
  const row = sp as unknown as Record<string, unknown>
  const v = d.spaceField ? row[d.spaceField] : undefined
  return v == null ? null : String(v)
}

async function load() {
  loading.value = true
  error.value = ''
  try {
    const s = await getSettings()
    settings.value = s
    // Seed instance working values for every inheritable + instance descriptor.
    const iv: Record<string, string> = {}
    for (const d of SETTINGS_REGISTRY) {
      if (d.instanceField) iv[d.key] = readInstanceDefault(d, s)
    }
    instanceValues.value = iv

    if (props.scope) {
      // Re-fetch the authoritative row (props.scope may be a stale list entry).
      const sp = await getSpace(props.scope.slug)
      space.value = sp
      const ov: Record<string, string | null> = {}
      for (const d of SETTINGS_REGISTRY) {
        if (d.spaceField) ov[d.key] = readSpaceField(d, sp)
      }
      spaceOverrides.value = ov
    }
  } catch (e) {
    error.value = toErrorMessage(e, 'Failed to load settings')
  } finally {
    loading.value = false
  }
}
onMounted(load)

// Effective value at the current scope (for the space identity controls, which
// bind directly to the override; for instance, the working instance value).
function instanceValue(d: SettingDescriptor): string {
  return instanceValues.value[d.key] ?? ''
}
function spaceOverride(d: SettingDescriptor): string | null {
  return spaceOverrides.value[d.key] ?? null
}
function setInstanceValue(d: SettingDescriptor, v: string) {
  instanceValues.value = { ...instanceValues.value, [d.key]: v }
}
function setSpaceOverride(d: SettingDescriptor, v: string) {
  // '' is a legitimate "inherit"/"clear" for inheritable rows; for space-only
  // identity rows it is just an empty value. Store as-is.
  spaceOverrides.value = { ...spaceOverrides.value, [d.key]: v }
}

// For space identity (space-only) controls we show the raw override value (or
// empty), since there is no instance default to inherit.
function spaceControlValue(d: SettingDescriptor): string {
  return spaceOverrides.value[d.key] ?? ''
}

const _effective = effectiveValue // referenced to keep the import meaningful if unused in template

// ── Save ─────────────────────────────────────────────────────────────────────
async function save() {
  saving.value = true
  error.value = ''
  try {
    if (props.scope) {
      // Build an UpdateSpace from the space + inheritable override columns.
      const payload: UpdateSpace = {}
      for (const d of visibleDescriptors.value) {
        if (!d.spaceField) continue
        const raw = spaceOverrides.value[d.key]
        // Empty string clears an inheritable override (send undefined → keep null
        // by the backend's `|| undefined` convention). For required identity
        // fields (name, space_type, visibility) send the value as-is.
        ;(payload as Record<string, unknown>)[d.spaceField] = raw === '' || raw == null ? undefined : raw
      }
      // name/visibility/space_type must always be sent (they are not nullable).
      payload.name = spaceOverrides.value['name'] ?? props.scope.name
      payload.visibility = spaceOverrides.value['visibility'] ?? props.scope.visibility
      payload.space_type = spaceOverrides.value['space_type'] ?? props.scope.space_type
      await updateSpace(props.scope.slug, payload)
    } else {
      const payload: UpdateSettings = {}
      for (const d of visibleDescriptors.value) {
        if (!d.instanceField) continue
        ;(payload as Record<string, unknown>)[d.instanceField] =
          instanceValues.value[d.key] === '' ? undefined : instanceValues.value[d.key]
      }
      await updateSettings(payload)
    }
    savedFlash.value = true
    setTimeout(() => { savedFlash.value = false }, 2000)
  } catch (e) {
    error.value = toErrorMessage(e, 'Save failed')
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="settings-surface">
    <div class="ss-head">
      <div>
        <h2 class="ss-title">Settings</h2>
        <span class="ss-badge" data-testid="settings-scope-badge">{{ scopeBadge }}</span>
      </div>
      <div class="ss-actions">
        <span v-if="savedFlash" class="ss-saved">Saved</span>
        <button class="btn-primary" :disabled="saving || loading" @click="save">
          {{ saving ? 'Saving…' : 'Save' }}
        </button>
      </div>
    </div>

    <LoadingPlaceholder v-if="loading" text="Loading settings…" />
    <template v-else>
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <SectionCard v-for="g in groups" :key="g.title" :title="g.title" class="ss-section">
        <template v-for="d in g.descriptors" :key="d.key">
          <!-- Space scope + inheritable → the cascade indicator. -->
          <InheritIndicator
            v-if="scope && d.scope === 'inheritable'"
            :descriptor="d"
            :instance-default="instanceValue(d)"
            :override="spaceOverride(d)"
            :themes="themes"
            @update:override="setSpaceOverride(d, $event)"
          />
          <!-- Space scope + identity/infra → a plain control bound to the column. -->
          <FormField v-else-if="scope" :label="d.label" :hint="d.hint">
            <SettingControl
              :descriptor="d"
              :model-value="spaceControlValue(d)"
              :themes="themes"
              @update:model-value="setSpaceOverride(d, $event)"
            />
          </FormField>
          <!-- Instance scope → plain control bound to the instance default. -->
          <FormField v-else :label="d.label" :hint="d.hint">
            <SettingControl
              :descriptor="d"
              :model-value="instanceValue(d)"
              :themes="themes"
              @update:model-value="setInstanceValue(d, $event)"
            />
          </FormField>
        </template>
      </SectionCard>
    </template>
  </div>
</template>

<style scoped>
.settings-surface { padding: 24px 28px; max-width: 720px; }
.ss-head { display: flex; align-items: flex-start; justify-content: space-between; margin-bottom: 18px; }
.ss-title { font-size: 22px; font-weight: 600; letter-spacing: -0.01em; margin: 0; color: var(--admin-fg); }
.ss-badge {
  display: inline-block; margin-top: 6px;
  font-size: 9px; letter-spacing: .14em; text-transform: uppercase;
  color: var(--admin-accent); border: 1px solid var(--admin-border);
  border-radius: 999px; padding: 2px 9px;
}
.ss-actions { display: flex; align-items: center; gap: 12px; }
.ss-saved { font-size: 13px; color: var(--admin-accent); }
.ss-section { margin-bottom: 18px; }
</style>
