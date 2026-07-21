<script setup lang="ts">
import { ref, onMounted, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { toErrorMessage } from '@/utils/error'
import PageHeader from '@/components/ui/PageHeader.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import Badge from '@/components/ui/Badge.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'
import SaveFooter from '@/components/ui/SaveFooter.vue'
import { getFirewallStatus, getSettings, updateSettings, listAllowlist, addAllowlist, removeAllowlist, listBlocklist, addBlocklist, removeBlocklist } from '@/api/client'
import type { FirewallStatus, AllowEntry, BlocklistEntry } from '@/api/types'

const { t } = useI18n()

// ── Dashboard state ──

const status = ref<FirewallStatus | null>(null)
const loading = ref(true)
const error = ref('')

// ── Config state ──

const config = ref({
  enabled: false,
  threshold: 80,
  abuseipdbKey: '',
  crowdsecUrl: '',
  crowdsecKey: '',
  getipintelEmail: '',
  blockTor: false,
  blockVpn: false,
})
const configDirty = ref(false)
const saving = ref(false)
const saveStatus = ref<'idle' | 'saved' | 'error'>('idle')
let configSnapshot = ''
let saveTimer: ReturnType<typeof setTimeout> | null = null

function takeSnapshot() {
  configSnapshot = JSON.stringify(config.value)
  configDirty.value = false
}

watch(config, () => {
  configDirty.value = JSON.stringify(config.value) !== configSnapshot
  if (configDirty.value && saveStatus.value === 'saved') {
    saveStatus.value = 'idle'
    if (saveTimer) { clearTimeout(saveTimer); saveTimer = null }
  }
}, { deep: true })

// ── Load ──

async function load() {
  loading.value = true
  error.value = ''
  try {
    const [fw, settings] = await Promise.all([
      getFirewallStatus(),
      getSettings(),
      loadOverrides(),
    ])
    status.value = fw

    const rs = settings.runtime_settings ?? {}
    config.value = {
      enabled: rs['security.ip_reputation_enabled'] === 'true',
      threshold: parseInt(rs['security.ip_reputation_threshold'] ?? '80', 10),
      abuseipdbKey: rs['security.abuseipdb_key'] ?? '',
      crowdsecUrl: rs['security.crowdsec_url'] ?? '',
      crowdsecKey: rs['security.crowdsec_key'] ?? '',
      getipintelEmail: rs['security.getipintel_email'] ?? '',
      blockTor: rs['security.block_tor'] === 'true',
      blockVpn: rs['security.block_vpn'] === 'true',
    }
    takeSnapshot()
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to load firewall status')
  } finally {
    loading.value = false
  }
}

onMounted(load)

// ── Save config ──

async function saveConfig() {
  saving.value = true
  saveStatus.value = 'idle'
  if (saveTimer) { clearTimeout(saveTimer); saveTimer = null }
  try {
    const c = config.value
    await updateSettings({
      ip_reputation_enabled: c.enabled,
      ip_reputation_threshold: c.threshold,
      block_tor: c.blockTor,
      block_vpn: c.blockVpn,
    })
    takeSnapshot()
    saveStatus.value = 'saved'
    status.value = await getFirewallStatus()
    saveTimer = setTimeout(() => { saveStatus.value = 'idle' }, 2000)
  } catch {
    saveStatus.value = 'error'
  } finally {
    saving.value = false
  }
}

function discardConfig() {
  config.value = JSON.parse(configSnapshot)
  configDirty.value = false
  saveStatus.value = 'idle'
  if (saveTimer) { clearTimeout(saveTimer); saveTimer = null }
}

// ── Manual overrides (allow/blocklist) ──

const listsOpen = ref(false)
const allowEntries = ref<AllowEntry[]>([])
const blockEntries = ref<BlocklistEntry[]>([])
const newAllowIp = ref('')
const newAllowNote = ref('')
const newBlockIp = ref('')
const newBlockNote = ref('')
const overrideError = ref('')

async function loadOverrides() {
  try {
    const [allow, block] = await Promise.all([listAllowlist(), listBlocklist()])
    allowEntries.value = allow
    blockEntries.value = block
  } catch {
    // Non-critical
  }
}

async function handleAddAllow() {
  if (!newAllowIp.value.trim()) return
  overrideError.value = ''
  try {
    const entry = await addAllowlist(newAllowIp.value.trim(), newAllowNote.value.trim())
    allowEntries.value.unshift(entry)
    newAllowIp.value = ''
    newAllowNote.value = ''
  } catch (e: unknown) {
    overrideError.value = toErrorMessage(e, 'Failed to add')
  }
}

async function handleRemoveAllow(ip: string) {
  await removeAllowlist(ip)
  allowEntries.value = allowEntries.value.filter(e => e.ip !== ip)
}

async function handleAddBlock() {
  if (!newBlockIp.value.trim()) return
  overrideError.value = ''
  try {
    const entry = await addBlocklist(newBlockIp.value.trim(), newBlockNote.value.trim())
    blockEntries.value.unshift(entry)
    newBlockIp.value = ''
    newBlockNote.value = ''
  } catch (e: unknown) {
    overrideError.value = toErrorMessage(e, 'Failed to add')
  }
}

async function handleRemoveBlock(ip: string) {
  await removeBlocklist(ip)
  blockEntries.value = blockEntries.value.filter(e => e.ip !== ip)
}
</script>

<template>
  <PageHeader :title="t('pages.firewallPage.title')" :subtitle="t('pages.firewallPage.subtitle')" />

  <div class="flex-1 overflow-y-auto">
    <div class="p-8" :class="configDirty ? 'pb-24' : ''">
      <LoadingPlaceholder v-if="loading" />
      <ErrorBanner v-else-if="error" :message="error" @dismiss="error = ''" />

      <template v-else-if="status">
        <!-- ── Configuration ── -->
        <SectionCard :title="t('pages.firewallPage.configTitle')" :subtitle="t('pages.firewallPage.configSubtitle')">
          <div class="flex items-center justify-between py-2">
            <div>
              <div class="text-sm font-medium text-admin-fg">{{ t('pages.firewallPage.enableFirewall') }}</div>
              <div class="text-xs text-admin-muted">{{ t('pages.firewallPage.enableFirewallHint') }}</div>
            </div>
            <ToggleSwitch v-model="config.enabled" />
          </div>

          <template v-if="config.enabled">
            <div class="border-t border-admin-border mt-3 pt-3 space-y-4">
              <RangeSlider
                :model-value="100 - config.threshold"
                :min="0" :max="100" :step="5"
                :label="t('pages.firewallPage.sensitivity')"
                :default-value="20"
                :snaps="[0, 25, 50, 75, 100]"
                @update:model-value="config.threshold = 100 - $event"
              />
              <div class="flex justify-between text-[10px] text-admin-muted -mt-2">
                <span>{{ t('pages.firewallPage.sensitivityLenient') }}</span>
                <span>{{ t('pages.firewallPage.sensitivityRecommended') }}</span>
                <span>{{ t('pages.firewallPage.sensitivityAggressive') }}</span>
              </div>

              <div class="grid grid-cols-2 gap-4">
                <div class="flex items-center justify-between">
                  <div>
                    <div class="text-sm text-admin-fg">{{ t('pages.firewallPage.blockTor') }}</div>
                    <div class="text-xs text-admin-muted">{{ t('pages.firewallPage.blockTorHint') }}</div>
                  </div>
                  <ToggleSwitch v-model="config.blockTor" />
                </div>
                <div class="flex items-center justify-between">
                  <div>
                    <div class="text-sm text-admin-fg">{{ t('pages.firewallPage.blockVpn') }}</div>
                    <div class="text-xs text-admin-muted">{{ t('pages.firewallPage.blockVpnHint') }}</div>
                  </div>
                  <ToggleSwitch v-model="config.blockVpn" />
                </div>
              </div>

              <!-- Provider availability -->
              <div class="border-t border-admin-border pt-3">
                <div class="text-xs font-medium text-admin-muted uppercase tracking-wide mb-2">{{ t('pages.firewallPage.intelligenceProviders') }}</div>
                <div class="space-y-1.5">
                  <div class="flex items-center gap-2 text-sm">
                    <div class="w-1.5 h-1.5 rounded-full" :class="config.abuseipdbKey ? 'bg-emerald-500' : 'bg-admin-muted'" />
                    <span :class="config.abuseipdbKey ? 'text-admin-fg' : 'text-admin-muted'">AbuseIPDB</span>
                    <Badge v-if="config.abuseipdbKey" variant="emerald" size="xs">{{ t('pages.firewallPage.connected') }}</Badge>
                    <span v-else class="text-xs text-admin-muted">{{ t('pages.firewallPage.notConfigured') }}</span>
                  </div>
                  <div class="flex items-center gap-2 text-sm">
                    <div class="w-1.5 h-1.5 rounded-full" :class="config.crowdsecKey ? 'bg-emerald-500' : 'bg-admin-muted'" />
                    <span :class="config.crowdsecKey ? 'text-admin-fg' : 'text-admin-muted'">CrowdSec</span>
                    <Badge v-if="config.crowdsecKey" variant="emerald" size="xs">{{ t('pages.firewallPage.connected') }}</Badge>
                    <span v-else class="text-xs text-admin-muted">{{ t('pages.firewallPage.notConfigured') }}</span>
                  </div>
                  <div class="flex items-center gap-2 text-sm">
                    <div class="w-1.5 h-1.5 rounded-full" :class="config.getipintelEmail ? 'bg-emerald-500' : 'bg-admin-muted'" />
                    <span :class="config.getipintelEmail ? 'text-admin-fg' : 'text-admin-muted'">GetIPIntel</span>
                    <Badge v-if="config.getipintelEmail" variant="emerald" size="xs">{{ t('pages.firewallPage.connected') }}</Badge>
                    <span v-else class="text-xs text-admin-muted">{{ t('pages.firewallPage.notConfigured') }}</span>
                  </div>
                </div>
                <div v-if="!config.abuseipdbKey && !config.crowdsecKey && !config.getipintelEmail" class="text-xs text-admin-muted mt-2">
                  {{ t('pages.firewallPage.addProviderKeysPrefix') }}
                  <RouterLink to="/settings" class="text-admin-accent hover:underline">{{ t('pages.firewallPage.settingsLink') }}</RouterLink>
                  {{ t('pages.firewallPage.addProviderKeysSuffix') }}
                </div>
              </div>
            </div>
          </template>
        </SectionCard>

        <!-- ── Rules (collapsible) ── -->
        <DisclosureSection :title="t('pages.firewallPage.allowBlockListsTitle')" class="mt-6" v-model:open="listsOpen">
          <template #header-right>
            <span class="text-xs text-admin-muted">
              {{ t('pages.firewallPage.allowedBlockedCount', { allowed: allowEntries.length, blocked: blockEntries.length }) }}
            </span>
          </template>

          <div v-if="overrideError" class="text-xs text-red-500 mb-3">{{ overrideError }}</div>

          <div class="grid grid-cols-2 gap-6">
            <!-- Allowlist -->
            <div>
              <h4 class="text-xs font-medium text-admin-muted uppercase tracking-wide mb-2">{{ t('pages.firewallPage.alwaysAllow') }}</h4>
              <div class="flex gap-2 mb-3">
                <input
                  v-model="newAllowIp"
                  type="text"
                  class="input-base flex-1 font-mono"
                  :placeholder="t('pages.firewallPage.ipCidrPlaceholder')"
                  @keydown.enter="handleAddAllow"
                >
                <button
                  class="px-3 py-1.5 text-xs font-medium text-white bg-emerald-500 rounded-md hover:bg-emerald-600 transition-colors border-none cursor-pointer"
                  @click="handleAddAllow"
                >{{ t('pages.firewallPage.add') }}</button>
              </div>
              <div class="space-y-1">
                <div
                  v-for="entry in allowEntries"
                  :key="entry.id"
                  class="flex items-center gap-2 px-2 py-1 bg-emerald-50 rounded text-sm group"
                >
                  <span class="font-mono text-xs text-emerald-700">{{ entry.ip }}</span>
                  <span v-if="entry.note" class="text-xs text-admin-muted truncate">{{ entry.note }}</span>
                  <button
                    class="ml-auto text-admin-muted hover:text-red-500 opacity-0 group-hover:opacity-100"
                    @click="handleRemoveAllow(entry.ip)"
                  ><div class="i-carbon-close text-xs" /></button>
                </div>
              </div>
              <div v-if="allowEntries.length === 0" class="text-xs text-admin-muted">{{ t('pages.firewallPage.noEntries') }}</div>
            </div>

            <!-- Blocklist -->
            <div>
              <h4 class="text-xs font-medium text-admin-muted uppercase tracking-wide mb-2">{{ t('pages.firewallPage.alwaysBlock') }}</h4>
              <div class="flex gap-2 mb-3">
                <input
                  v-model="newBlockIp"
                  type="text"
                  class="input-base flex-1 font-mono"
                  :placeholder="t('pages.firewallPage.ipCidrPlaceholder')"
                  @keydown.enter="handleAddBlock"
                >
                <button
                  class="px-3 py-1.5 text-xs font-medium text-white bg-red-500 rounded-md hover:bg-red-600 transition-colors border-none cursor-pointer"
                  @click="handleAddBlock"
                >{{ t('pages.firewallPage.add') }}</button>
              </div>
              <div class="space-y-1">
                <div
                  v-for="entry in blockEntries"
                  :key="entry.id"
                  class="flex items-center gap-2 px-2 py-1 bg-red-50 rounded text-sm group"
                >
                  <span class="font-mono text-xs text-red-700">{{ entry.ip }}</span>
                  <span v-if="entry.reason" class="text-xs text-admin-muted truncate">{{ entry.reason }}</span>
                  <button
                    class="ml-auto text-admin-muted hover:text-red-500 opacity-0 group-hover:opacity-100"
                    @click="handleRemoveBlock(entry.ip)"
                  ><div class="i-carbon-close text-xs" /></button>
                </div>
              </div>
              <div v-if="blockEntries.length === 0" class="text-xs text-admin-muted">{{ t('pages.firewallPage.noEntries') }}</div>
            </div>
          </div>
        </DisclosureSection>
      </template>
    </div>
  </div>

  <SaveFooter :dirty="configDirty" :saving="saving" :save-status="saveStatus" @save="saveConfig" @discard="discardConfig" />
</template>
