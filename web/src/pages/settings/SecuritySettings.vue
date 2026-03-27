<script setup lang="ts">
import { ref, reactive } from 'vue'
import { getSettings, updateSettings } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useSettingsSave } from '@/composables/useSettingsSave'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'

// ── Types ──

type MfaMode = 'optional' | 'required' | 'exempt'

interface ZonePolicy {
  allowed: boolean
  mfa: MfaMode
}

interface ZonePolicies {
  local: ZonePolicy
  lan: ZonePolicy
  wan: ZonePolicy
}

interface MacConfig {
  roles: Record<string, ZonePolicies>
  users: Record<string, ZonePolicies>
}

type ZoneName = 'local' | 'lan' | 'wan'

const ZONES: { key: ZoneName; label: string }[] = [
  { key: 'local', label: 'Local' },
  { key: 'lan', label: 'LAN' },
  { key: 'wan', label: 'WAN' },
]

const ROLES = ['admin', 'editor', 'author'] as const

const MFA_OPTIONS: { value: MfaMode; label: string }[] = [
  { value: 'optional', label: 'Optional' },
  { value: 'required', label: 'Required' },
  { value: 'exempt', label: 'Exempt' },
]

// ── Helpers ──

function defaultZonePolicy(): ZonePolicy {
  return { allowed: true, mfa: 'optional' }
}

function defaultZonePolicies(): ZonePolicies {
  return { local: defaultZonePolicy(), lan: defaultZonePolicy(), wan: defaultZonePolicy() }
}

function cloneZonePolicies(src: ZonePolicies): ZonePolicies {
  return {
    local: { ...src.local },
    lan: { ...src.lan },
    wan: { ...src.wan },
  }
}

// ── State ──

const error = ref('')
const rolePolicies = reactive<Record<string, ZonePolicies>>({})
const expandedRoles = reactive<Record<string, boolean>>({})

interface UserOverride {
  userId: string
  policies: ZonePolicies
}
const userOverrides = ref<UserOverride[]>([])
const addingUser = ref(false)
const newUserId = ref('')

// Initialize role policies with defaults
for (const role of ROLES) {
  rolePolicies[role] = defaultZonePolicies()
  expandedRoles[role] = false
}

// ── Form snapshot for dirty tracking ──

const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  JSON.stringify(rolePolicies),
  JSON.stringify(userOverrides.value),
])

// ── Load ──

function parseMacConfig(raw: string | undefined): MacConfig {
  if (!raw) return { roles: {}, users: {} }
  try {
    const parsed: unknown = JSON.parse(raw)
    if (typeof parsed === 'object' && parsed !== null) {
      const obj = parsed as Record<string, unknown>
      return {
        roles: (typeof obj.roles === 'object' && obj.roles !== null ? obj.roles : {}) as Record<string, ZonePolicies>,
        users: (typeof obj.users === 'object' && obj.users !== null ? obj.users : {}) as Record<string, ZonePolicies>,
      }
    }
  } catch { /* ignore parse errors, use defaults */ }
  return { roles: {}, users: {} }
}

function applyZonePolicies(target: ZonePolicies, source: Partial<ZonePolicies> | undefined): void {
  if (!source) return
  for (const zone of ZONES) {
    const src = source[zone.key]
    if (src && typeof src === 'object') {
      if (typeof src.allowed === 'boolean') target[zone.key].allowed = src.allowed
      if (src.mfa === 'optional' || src.mfa === 'required' || src.mfa === 'exempt') {
        target[zone.key].mfa = src.mfa
      }
    }
  }
}

async function loadSettings() {
  const settings = await getSettings()
  const raw = settings.runtime_settings['security.mac_config']
  const config = parseMacConfig(raw)

  // Apply role policies from config, falling back to defaults
  for (const role of ROLES) {
    rolePolicies[role] = defaultZonePolicies()
    applyZonePolicies(rolePolicies[role], config.roles[role])
  }

  // Apply user overrides
  const overrides: UserOverride[] = []
  for (const [userId, policies] of Object.entries(config.users)) {
    const zp = defaultZonePolicies()
    applyZonePolicies(zp, policies)
    overrides.push({ userId, policies: zp })
  }
  userOverrides.value = overrides

  // Reset UI state
  addingUser.value = false
  newUserId.value = ''

  takeSnapshot()
}

useSettingsSave(isDirty, saveSettings, loadSettings)
const { loading } = usePageLoad(loadSettings, error)

// ── Save ──

function buildMacConfig(): MacConfig {
  const roles: Record<string, ZonePolicies> = {}
  for (const role of ROLES) {
    roles[role] = cloneZonePolicies(rolePolicies[role])
  }
  const users: Record<string, ZonePolicies> = {}
  for (const override of userOverrides.value) {
    if (override.userId.trim()) {
      users[override.userId.trim()] = cloneZonePolicies(override.policies)
    }
  }
  return { roles, users }
}

async function saveSettings() {
  const config = buildMacConfig()
  await updateSettings({
    mac_config: JSON.stringify(config),
  })
  takeSnapshot()
}

// ── User override actions ──

function addUserOverride() {
  const id = newUserId.value.trim()
  if (!id) return
  // Don't add duplicates
  if (userOverrides.value.some(o => o.userId === id)) return
  userOverrides.value.push({ userId: id, policies: defaultZonePolicies() })
  newUserId.value = ''
  addingUser.value = false
}

function removeUserOverride(index: number) {
  userOverrides.value.splice(index, 1)
}

function _handleAddUserKeydown(event: KeyboardEvent) {
  if (event.key === 'Enter') {
    event.preventDefault()
    addUserOverride()
  } else if (event.key === 'Escape') {
    addingUser.value = false
    newUserId.value = ''
  }
}
</script>

<template>
  <LoadingPlaceholder v-if="loading" text="Loading security settings..." />

  <template v-else>
    <div class="max-w-2xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Role Policies -->
      <SectionCard title="Access Control Policies">
        <p class="text-xs text-gray-400 -mt-3 mb-4">
          Control who can log in from which network zones and whether MFA is required.
        </p>

        <div class="space-y-2">
          <DisclosureSection
            v-for="role in ROLES"
            :key="role"
            :title="role.charAt(0).toUpperCase() + role.slice(1)"
            :open="expandedRoles[role]"
            size="sm"
            flush
            @update:open="expandedRoles[role] = $event"
          >
            <template #header-right>
              <span class="text-[10px] text-gray-400 font-normal">
                {{ ZONES.filter(z => rolePolicies[role][z.key].allowed).length }}/3 zones allowed
              </span>
            </template>

            <div class="grid grid-cols-3 gap-3">
              <div v-for="zone in ZONES" :key="zone.key" class="border border-gray-100 rounded-md p-3">
                <div class="text-xs font-medium text-gray-600 mb-2.5">{{ zone.label }}</div>

                <label class="flex items-center gap-2 cursor-pointer mb-2">
                  <input
                    v-model="rolePolicies[role][zone.key].allowed"
                    type="checkbox"
                    class="w-3.5 h-3.5 rounded border-gray-300 text-indigo-500 focus:ring-indigo-400"
                  >
                  <span class="text-xs text-gray-700">Allowed</span>
                </label>

                <div class="text-[10px] text-gray-400 mb-1">MFA</div>
                <select
                  v-model="rolePolicies[role][zone.key].mfa"
                  class="w-full text-xs px-2 py-1 border border-gray-200 rounded bg-white focus:ring-1 focus:ring-indigo-300 focus:border-indigo-300 outline-none"
                >
                  <option v-for="opt in MFA_OPTIONS" :key="opt.value" :value="opt.value">
                    {{ opt.label }}
                  </option>
                </select>
              </div>
            </div>
          </DisclosureSection>
        </div>
      </SectionCard>

      <!-- User Overrides -->
      <SectionCard title="User Overrides" class="mt-5">
        <p class="text-xs text-gray-400 -mt-3 mb-4">
          Override role policies for specific users.
        </p>

        <div v-if="userOverrides.length > 0" class="mb-4 space-y-2">
          <div
            v-for="(override, idx) in userOverrides"
            :key="override.userId"
            class="border border-gray-100 rounded-md p-3"
          >
            <div class="flex items-center justify-between mb-3">
              <span class="text-sm font-medium text-gray-700">{{ override.userId }}</span>
              <button
                class="text-xs text-red-500 hover:text-red-700 bg-transparent border-none cursor-pointer px-2 py-0.5"
                @click="removeUserOverride(idx)"
              >
                Remove
              </button>
            </div>

            <div class="grid grid-cols-3 gap-3">
              <div v-for="zone in ZONES" :key="zone.key" class="border border-gray-50 rounded bg-gray-50/50 p-2.5">
                <div class="text-xs font-medium text-gray-600 mb-2">{{ zone.label }}</div>

                <label class="flex items-center gap-2 cursor-pointer mb-2">
                  <input
                    v-model="override.policies[zone.key].allowed"
                    type="checkbox"
                    class="w-3.5 h-3.5 rounded border-gray-300 text-indigo-500 focus:ring-indigo-400"
                  >
                  <span class="text-xs text-gray-700">Allowed</span>
                </label>

                <div class="text-[10px] text-gray-400 mb-1">MFA</div>
                <select
                  v-model="override.policies[zone.key].mfa"
                  class="w-full text-xs px-2 py-1 border border-gray-200 rounded bg-white focus:ring-1 focus:ring-indigo-300 focus:border-indigo-300 outline-none"
                >
                  <option v-for="opt in MFA_OPTIONS" :key="opt.value" :value="opt.value">
                    {{ opt.label }}
                  </option>
                </select>
              </div>
            </div>
          </div>
        </div>

        <div v-else class="text-xs text-gray-400 mb-4">No user overrides configured.</div>

        <!-- Add override form -->
        <div v-if="addingUser" class="flex items-center gap-2">
          <input
            v-model="newUserId"
            type="text"
            placeholder="Username or user ID"
            class="flex-1 text-sm px-3 py-1.5 border border-gray-200 rounded-md focus:ring-1 focus:ring-indigo-300 focus:border-indigo-300 outline-none"
            @keydown="_handleAddUserKeydown"
          >
          <button class="btn-primary text-xs" @click="addUserOverride">Add</button>
          <button class="btn-secondary text-xs" @click="addingUser = false; newUserId = ''">Cancel</button>
        </div>
        <button v-else class="btn-secondary text-xs" @click="addingUser = true">
          <div class="i-carbon-add inline-block mr-1 text-sm align-text-bottom" />
          Add override
        </button>
      </SectionCard>
    </div>
  </template>
</template>
