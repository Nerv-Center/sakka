<script setup lang="ts">
import { ref, reactive, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSettings, patchInstanceSettings } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useSettingCommit } from '@/composables/useSettingCommit'
import { INSTANCE_SCOPE } from '@/settings/scope'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import {
  buildMacConfig, lowersProtection, normalizeUserId, parseMacConfig,
  type MacConfig, type MfaMode, type UserOverride, type ZonePolicies, type ZonePolicy,
} from './security-policy'

const { t } = useI18n()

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

const userOverrides = ref<UserOverride[]>([])
const addingUser = ref(false)
const newUserId = ref('')
const newUserError = ref('')
const blob = useSettingCommit<string>({
  scope: INSTANCE_SCOPE,
  key: 'security.mac_config',
  initial: '',
  mode: 'atomic',
  commitFn: async json => { await patchInstanceSettings({ 'security.mac_config': json }) },
  fallbackError: t('settings.row.couldNotSave'),
})

interface PolicyChange {
  before: MacConfig
  after: MacConfig
  role: string
  zone: string
}

type ConfirmationKind = 'lowering' | 'override'
interface PendingChange { change: PolicyChange; kind: ConfirmationKind }

const pendingChange = ref<PendingChange | null>(null)
const failedChange = ref<PolicyChange | null>(null)
const pageBusy = computed(() => blob.busy.value || pendingChange.value !== null)

// Initialize role policies with role-specific defaults
for (const role of ROLES) {
  rolePolicies[role] = defaultPoliciesForRole(role)
  expandedRoles[role] = false
}

// ── Load ──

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

function applyMacConfig(config: MacConfig): void {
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
}

async function loadSettings() {
  const settings = await getSettings()
  applyMacConfig(parseMacConfig(settings.runtime_settings['security.mac_config']))

  addingUser.value = false
  newUserId.value = ''
  const loaded = JSON.stringify(buildMacConfig(rolePolicies, userOverrides.value))
  blob.value.value = loaded
  blob.stored.value = loaded
}

const { loading } = usePageLoad(loadSettings, error)

function snapshot(): MacConfig {
  return buildMacConfig(rolePolicies, userOverrides.value)
}

async function commitChange(change: PolicyChange): Promise<void> {
  applyMacConfig(change.after)
  failedChange.value = change
  await blob.commit(JSON.stringify(change.after))
  if (blob.state.value === 'error') {
    applyMacConfig(change.before)
  } else {
    failedChange.value = null
  }
}

function submitChange(
  change: PolicyChange,
  beforePolicy?: ZonePolicy,
  afterPolicy?: ZonePolicy,
  forceConfirm = false,
): void {
  if (pageBusy.value) return
  if (forceConfirm || (beforePolicy && afterPolicy && lowersProtection(beforePolicy, afterPolicy))) {
    pendingChange.value = { change, kind: forceConfirm ? 'override' : 'lowering' }
    return
  }
  void commitChange(change)
}

function changeRoleZone(role: string, zone: ZoneName, patch: Partial<ZonePolicy>): void {
  if (pageBusy.value) return
  const before = snapshot()
  const after = snapshot()
  const beforePolicy = before.roles[role]![zone]
  const afterPolicy = { ...beforePolicy, ...patch }
  after.roles[role]![zone] = afterPolicy
  submitChange({ before, after, role, zone }, beforePolicy, afterPolicy)
}

function changeUserZone(userId: string, zone: ZoneName, patch: Partial<ZonePolicy>): void {
  if (pageBusy.value) return
  const before = snapshot()
  const after = snapshot()
  const beforePolicy = before.users[userId]![zone]
  const afterPolicy = { ...beforePolicy, ...patch }
  after.users[userId]![zone] = afterPolicy
  submitChange({ before, after, role: userId, zone }, beforePolicy, afterPolicy)
}

function cancelPendingChange(): void {
  pendingChange.value = null
}

function confirmPendingChange(): void {
  const pending = pendingChange.value
  if (!pending) return
  pendingChange.value = null
  void commitChange(pending.change)
}

async function retryFailedChange(): Promise<void> {
  const change = failedChange.value
  if (!change || blob.busy.value) return
  applyMacConfig(change.after)
  await blob.retry()
  if (blob.state.value === 'error') {
    applyMacConfig(change.before)
  } else {
    failedChange.value = null
  }
}

function dismissPolicyError(): void {
  failedChange.value = null
  blob.clear()
}

// ── User override actions ──

function addUserOverride() {
  if (pageBusy.value) return
  const id = normalizeUserId(newUserId.value)
  if (!id) {
    newUserError.value = t('settings.securitySettings.invalidUserId')
    return
  }
  if (userOverrides.value.some(o => o.userId === id)) return
  const before = snapshot()
  const after = snapshot()
  after.users[id] = defaultZonePolicies()
  newUserId.value = ''
  newUserError.value = ''
  addingUser.value = false
  submitChange({ before, after, role: id, zone: 'all zones' }, undefined, undefined, true)
}

function removeUserOverride(index: number) {
  if (pageBusy.value) return
  const before = snapshot()
  const after = snapshot()
  const userId = userOverrides.value[index]?.userId
  if (!userId) return
  delete after.users[userId]
  submitChange({ before, after, role: userId, zone: 'all zones' }, undefined, undefined, true)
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
    newUserError.value = ''
  }
}
</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('settings.securitySettings.loadingSettings')" />

  <template v-else>
    <div class="max-w-2xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Role Policies -->
      <SectionCard data-setting-id="mac-config" :title="t('settings.securitySettings.acp.title')" :description="t('settings.securitySettings.acp.hint')">
        <div v-if="blob.error.value" data-testid="security-policy-error">
          <ErrorBanner :message="blob.error.value" @dismiss="dismissPolicyError" />
          <button
            type="button"
            class="btn-secondary text-xs -mt-2 mb-4"
            data-testid="security-policy-retry"
            :disabled="blob.busy.value"
            @click="retryFailedChange"
          >
            {{ t('settings.row.retry') }}
          </button>
        </div>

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
                :data-role="role"
                :data-zone="zone.key"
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
                    :aria-label="zone.label"
                    :disabled="pageBusy"
                    @update:model-value="changeRoleZone(role, zone.key, { allowed: $event })"
                  />
                </div>
                <div class="text-[10px] text-admin-muted mb-3">{{ zone.desc }}</div>

                <div
                  v-if="rolePolicies[role]![zone.key]!.allowed"
                  class="space-y-1.5"
                >
                  <div class="text-[10px] text-admin-muted uppercase tracking-wider">{{ t('settings.securitySettings.mfa.label') }}</div>
                  <SegmentedControl
                    :model-value="rolePolicies[role]![zone.key]!.mfa"
                    :options="MFA_OPTIONS"
                    :aria-label="t('settings.securitySettings.mfaAriaLabel')"
                    :disabled="pageBusy"
                    @update:model-value="changeRoleZone(role, zone.key, { mfa: $event as MfaMode })"
                  />
                </div>

                <div v-else class="text-[10px] text-admin-muted italic">{{ t('settings.securitySettings.zones.blocked') }}</div>
              </div>
            </div>
          </DisclosureSection>
        </div>
      </SectionCard>

      <!-- User Overrides -->
      <SectionCard :title="t('settings.securitySettings.userOverrides.title')" :description="t('settings.securitySettings.userOverrides.hint')" class="mt-5">
        <div v-if="userOverrides.length > 0" class="mb-4 space-y-3">
          <div
            v-for="(override, idx) in userOverrides"
            :key="override.userId"
            :data-user-id="override.userId"
            class="border border-admin-border rounded-lg p-3"
          >
            <div class="flex items-center justify-between mb-3">
              <span class="text-sm font-medium text-admin-fg">{{ override.userId }}</span>
              <button
                class="text-[10px] text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer px-2 py-0.5 rounded hover:bg-red-50 transition-colors"
                data-testid="security-remove-override"
                :disabled="pageBusy"
                @click="removeUserOverride(idx)"
              >
                {{ t('settings.securitySettings.userOverrides.remove') }}
              </button>
            </div>

            <div class="grid grid-cols-3 gap-3">
              <div
                v-for="zone in ZONES"
                :key="zone.key"
                :data-zone="zone.key"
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
                    :aria-label="zone.label"
                    :disabled="pageBusy"
                    @update:model-value="changeUserZone(override.userId, zone.key, { allowed: $event })"
                  />
                </div>

                <div
                  v-if="override.policies[zone.key].allowed"
                  class="mt-2"
                >
                  <div class="text-[10px] text-admin-muted uppercase tracking-wider mb-1">{{ t('settings.securitySettings.mfa.label') }}</div>
                  <SegmentedControl
                    :model-value="override.policies[zone.key].mfa"
                    :options="MFA_OPTIONS"
                    :aria-label="t('settings.securitySettings.mfaAriaLabel')"
                    :disabled="pageBusy"
                    @update:model-value="changeUserZone(override.userId, zone.key, { mfa: $event as MfaMode })"
                  />
                </div>

                <div v-else class="text-[10px] text-admin-muted italic mt-1">{{ t('settings.securitySettings.zones.blocked') }}</div>
              </div>
            </div>
          </div>
        </div>

        <div v-else class="text-xs text-admin-muted mb-4">{{ t('settings.securitySettings.userOverrides.none') }}</div>

        <!-- Add override form -->
        <div v-if="addingUser">
          <div class="flex items-center gap-2">
            <input
              v-model="newUserId"
              type="text"
              inputmode="numeric"
              data-testid="security-new-user-id"
              :placeholder="t('settings.securitySettings.userOverrides.placeholder')"
              class="input-base flex-1"
              :disabled="pageBusy"
              :aria-invalid="newUserError ? 'true' : undefined"
              :aria-describedby="newUserError ? 'security-user-id-error' : undefined"
              @input="newUserError = ''"
              @keydown="_handleAddUserKeydown"
            >
            <button class="btn-primary text-xs" data-testid="security-confirm-add-override" :disabled="pageBusy" @click="addUserOverride">{{ t('settings.securitySettings.userOverrides.add') }}</button>
            <button class="btn-secondary text-xs" :disabled="pageBusy" @click="addingUser = false; newUserId = ''; newUserError = ''">{{ t('settings.securitySettings.userOverrides.cancel') }}</button>
          </div>
          <p v-if="newUserError" id="security-user-id-error" role="alert" data-testid="security-user-id-error" class="text-xs text-admin-danger mt-1.5">{{ newUserError }}</p>
        </div>
        <button v-else class="btn-secondary text-xs" data-testid="security-add-override" :disabled="pageBusy" @click="addingUser = true; newUserError = ''">
          <div class="i-carbon-add inline-block mr-1 text-sm align-text-bottom" />
          {{ t('settings.securitySettings.userOverrides.addOverride') }}
        </button>
      </SectionCard>
    </div>

    <ConfirmModal
      v-if="pendingChange"
      :title="pendingChange.kind === 'override' ? t('settings.securitySettings.overrideConfirm.title') : t('settings.securitySettings.confirm.title')"
      :message="pendingChange.kind === 'override'
        ? t('settings.securitySettings.overrideConfirm.message', { userId: pendingChange.change.role })
        : t('settings.securitySettings.confirm.message', { role: pendingChange.change.role, zone: pendingChange.change.zone.toUpperCase() })"
      :confirm-label="pendingChange.kind === 'override' ? t('settings.securitySettings.overrideConfirm.confirm') : t('settings.securitySettings.confirm.confirm')"
      variant="danger"
      @confirm="confirmPendingChange"
      @cancel="cancelPendingChange"
    />
  </template>
</template>
