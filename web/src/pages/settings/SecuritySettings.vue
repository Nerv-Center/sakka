<script setup lang="ts">
import { ref, reactive, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSettings, updateSettings } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useSettingsSave } from '@/composables/useSettingsSave'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'

const { t } = useI18n()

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

const ZONES: { key: ZoneName; label: string; desc: string; icon: string }[] = [
  { key: 'local', label: t('settings.securitySettings.zones.local'), desc: '127.0.0.1 / ::1', icon: 'i-carbon-laptop' },
  { key: 'lan', label: t('settings.securitySettings.zones.lan'), desc: '10.x / 172.16-31.x / 192.168.x', icon: 'i-carbon-network-2' },
  { key: 'wan', label: t('settings.securitySettings.zones.wan'), desc: t('settings.securitySettings.zones.wanDesc'), icon: 'i-carbon-earth' },
]

// System tier is binary after the 5→2-tier migration: every account is either
// `admin` or `user`. (Editorial roles are per-space, not WAN/MFA-policy roles.)
const ROLES = ['admin', 'user'] as const

const MFA_OPTIONS: { value: MfaMode; label: string }[] = [
  { value: 'optional', label: t('settings.securitySettings.mfa.optional') },
  { value: 'required', label: t('settings.securitySettings.mfa.required') },
  { value: 'exempt', label: t('settings.securitySettings.mfa.exempt') },
]

// ── Helpers ──

/** Default policy per role. Admin = local only. Others = all zones allowed. */
function defaultPoliciesForRole(role: string): ZonePolicies {
  if (role === 'admin') {
    return {
      local: { allowed: true, mfa: 'exempt' },
      lan:   { allowed: false, mfa: 'optional' },
      wan:   { allowed: false, mfa: 'optional' },
    }
  }
  return {
    local: { allowed: true, mfa: 'optional' },
    lan:   { allowed: true, mfa: 'optional' },
    wan:   { allowed: true, mfa: 'optional' },
  }
}

function defaultZonePolicies(): ZonePolicies {
  return {
    local: { allowed: true, mfa: 'optional' },
    lan:   { allowed: true, mfa: 'optional' },
    wan:   { allowed: true, mfa: 'optional' },
  }
}

function cloneZonePolicies(src: ZonePolicies): ZonePolicies {
  return {
    local: { ...src.local },
    lan:   { ...src.lan },
    wan:   { ...src.wan },
  }
}

function zoneStatusText(policies: ZonePolicies): string {
  const allowed = ZONES.filter(z => policies[z.key].allowed).length
  const required = ZONES.filter(z => policies[z.key].allowed && policies[z.key].mfa === 'required').length
  const parts: string[] = []
  parts.push(`${allowed}/3 ${t('settings.securitySettings.zoneStatus.zones')}`)
  if (required > 0) parts.push(`${required} ${t('settings.securitySettings.zoneStatus.mfaRequired')}`)
  return parts.join(', ')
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

// Initialize role policies with role-specific defaults
for (const role of ROLES) {
  rolePolicies[role] = defaultPoliciesForRole(role)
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

  // Apply role policies from config, falling back to role-specific defaults
  for (const role of ROLES) {
    rolePolicies[role] = defaultPoliciesForRole(role)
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
    roles[role] = cloneZonePolicies(rolePolicies[role]!)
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
  await updateSettings({ mac_config: JSON.stringify(config) })
  takeSnapshot()
}

// ── User override actions ──

function addUserOverride() {
  const id = newUserId.value.trim()
  if (!id) return
  if (userOverrides.value.some(o => o.userId === id)) return
  userOverrides.value.push({ userId: id, policies: defaultZonePolicies() })
  newUserId.value = ''
  addingUser.value = false
}

function removeUserOverride(index: number) {
  userOverrides.value.splice(index, 1)
}

// ── Warnings ──

const wanMfaWarnings = computed(() => {
  const warnings: string[] = []
  for (const role of ROLES) {
    const wan = rolePolicies[role]?.wan
    if (wan?.allowed && wan.mfa !== 'required') {
      const label = role.charAt(0).toUpperCase() + role.slice(1)
      warnings.push(t('settings.securitySettings.wanWarning.roleWarning', { role: label }))
    }
  }
  return warnings
})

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
  <LoadingPlaceholder v-if="loading" :text="t('settings.securitySettings.loadingSettings')" />

  <template v-else>
    <div class="max-w-2xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Role Policies -->
      <SectionCard :title="t('settings.securitySettings.acp.title')">
        <p class="text-xs text-admin-muted -mt-3 mb-4">
          {{ t('settings.securitySettings.acp.hint') }}
        </p>

        <!-- WAN without MFA warning -->
        <div
          v-if="wanMfaWarnings.length > 0"
          class="mb-4 rounded-lg bg-amber-50 ring-1 ring-amber-200 px-3.5 py-3"
          data-testid="wan-mfa-warning"
        >
          <div class="flex items-start gap-2">
            <div class="i-carbon-warning-alt text-amber-500 text-base shrink-0 mt-0.5" />
            <div>
              <div class="text-xs font-semibold text-amber-800 mb-1">{{ t('settings.securitySettings.wanWarning.title') }}</div>
              <ul class="text-xs text-amber-700 space-y-0.5 list-none m-0 p-0">
                <li v-for="w in wanMfaWarnings" :key="w">{{ w }}</li>
              </ul>
              <p class="text-[11px] text-amber-600 mt-1.5">
                {{ t('settings.securitySettings.wanWarning.body') }}
              </p>
            </div>
          </div>
        </div>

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
              <span class="text-[10px] text-admin-muted font-normal">
                {{ zoneStatusText(rolePolicies[role]!) }}
              </span>
            </template>

            <div class="grid grid-cols-3 gap-3">
              <div
                v-for="zone in ZONES"
                :key="zone.key"
                class="rounded-lg p-3 transition-colors"
                :class="rolePolicies[role]![zone.key]!.allowed
                  ? 'bg-admin-surface border border-admin-border'
                  : 'bg-admin-surface border border-admin-border opacity-60'"
              >
                <div class="flex items-center justify-between mb-1">
                  <span class="flex items-center gap-1.5 text-xs font-semibold text-admin-fg">
                    <div :class="zone.icon" class="text-sm op-60" />
                    {{ zone.label }}
                  </span>
                  <ToggleSwitch
                    :model-value="rolePolicies[role]![zone.key]!.allowed"
                    @update:model-value="rolePolicies[role]![zone.key]!.allowed = $event"
                  />
                </div>
                <div class="text-[10px] text-admin-muted mb-3">{{ zone.desc }}</div>

                <div
                  v-if="rolePolicies[role]![zone.key]!.allowed"
                  class="space-y-1.5"
                >
                  <div class="text-[10px] text-admin-muted uppercase tracking-wider">{{ t('settings.securitySettings.mfa.label') }}</div>
                  <div class="flex rounded-md border border-admin-border overflow-hidden">
                    <button
                      v-for="opt in MFA_OPTIONS"
                      :key="opt.value"
                      type="button"
                      class="flex-1 text-[10px] py-1 cursor-pointer border-none transition-colors"
                      :class="rolePolicies[role]![zone.key]!.mfa === opt.value
                        ? 'bg-admin-accent text-admin-accent-fg font-medium'
                        : 'bg-admin-surface text-admin-muted hover:bg-admin-surface'"
                      @click="rolePolicies[role]![zone.key]!.mfa = opt.value"
                    >
                      {{ opt.label }}
                    </button>
                  </div>
                </div>

                <div v-else class="text-[10px] text-admin-muted italic">{{ t('settings.securitySettings.zones.blocked') }}</div>
              </div>
            </div>
          </DisclosureSection>
        </div>
      </SectionCard>

      <!-- User Overrides -->
      <SectionCard :title="t('settings.securitySettings.userOverrides.title')" class="mt-5">
        <p class="text-xs text-admin-muted -mt-3 mb-4">
          {{ t('settings.securitySettings.userOverrides.hint') }}
        </p>

        <div v-if="userOverrides.length > 0" class="mb-4 space-y-3">
          <div
            v-for="(override, idx) in userOverrides"
            :key="override.userId"
            class="border border-admin-border rounded-lg p-3"
          >
            <div class="flex items-center justify-between mb-3">
              <span class="text-sm font-medium text-admin-fg">{{ override.userId }}</span>
              <button
                class="text-[10px] text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer px-2 py-0.5 rounded hover:bg-red-50 transition-colors"
                @click="removeUserOverride(idx)"
              >
                {{ t('settings.securitySettings.userOverrides.remove') }}
              </button>
            </div>

            <div class="grid grid-cols-3 gap-3">
              <div
                v-for="zone in ZONES"
                :key="zone.key"
                class="rounded-md p-2.5 transition-colors"
                :class="override.policies[zone.key].allowed
                  ? 'bg-admin-surface/50 border border-admin-border'
                  : 'bg-admin-surface border border-admin-border opacity-60'"
              >
                <div class="flex items-center justify-between mb-1">
                  <span class="flex items-center gap-1.5 text-xs font-medium text-admin-muted">
                    <div :class="zone.icon" class="text-sm op-60" />
                    {{ zone.label }}
                  </span>
                  <ToggleSwitch
                    :model-value="override.policies[zone.key].allowed"
                    @update:model-value="override.policies[zone.key].allowed = $event"
                  />
                </div>

                <div
                  v-if="override.policies[zone.key].allowed"
                  class="mt-2"
                >
                  <div class="text-[10px] text-admin-muted uppercase tracking-wider mb-1">{{ t('settings.securitySettings.mfa.label') }}</div>
                  <div class="flex rounded-md border border-admin-border overflow-hidden">
                    <button
                      v-for="opt in MFA_OPTIONS"
                      :key="opt.value"
                      type="button"
                      class="flex-1 text-[10px] py-1 cursor-pointer border-none transition-colors"
                      :class="override.policies[zone.key].mfa === opt.value
                        ? 'bg-admin-accent text-admin-accent-fg font-medium'
                        : 'bg-admin-surface text-admin-muted hover:bg-admin-surface'"
                      @click="override.policies[zone.key].mfa = opt.value"
                    >
                      {{ opt.label }}
                    </button>
                  </div>
                </div>

                <div v-else class="text-[10px] text-admin-muted italic mt-1">{{ t('settings.securitySettings.zones.blocked') }}</div>
              </div>
            </div>
          </div>
        </div>

        <div v-else class="text-xs text-admin-muted mb-4">{{ t('settings.securitySettings.userOverrides.none') }}</div>

        <!-- Add override form -->
        <div v-if="addingUser" class="flex items-center gap-2">
          <input
            v-model="newUserId"
            type="text"
            :placeholder="t('settings.securitySettings.userOverrides.placeholder')"
            class="flex-1 text-sm px-3 py-1.5 border border-admin-border rounded-md focus:ring-1 focus:ring-admin-accent focus:border-admin-accent outline-none"
            @keydown="_handleAddUserKeydown"
          >
          <button class="btn-primary text-xs" @click="addUserOverride">{{ t('settings.securitySettings.userOverrides.add') }}</button>
          <button class="btn-secondary text-xs" @click="addingUser = false; newUserId = ''">{{ t('settings.securitySettings.userOverrides.cancel') }}</button>
        </div>
        <button v-else class="btn-secondary text-xs" @click="addingUser = true">
          <div class="i-carbon-add inline-block mr-1 text-sm align-text-bottom" />
          {{ t('settings.securitySettings.userOverrides.addOverride') }}
        </button>
      </SectionCard>
    </div>
  </template>
</template>
