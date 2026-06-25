<script setup lang="ts">
import { ref, computed, onMounted, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { toErrorMessage } from '@/utils/error'
import PageHeader from '@/components/ui/PageHeader.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import Badge from '@/components/ui/Badge.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'
import SaveFooter from '@/components/ui/SaveFooter.vue'
import { getFirewallStatus, getSettings, updateSettings, listAllowlist, addAllowlist, removeAllowlist, listBlocklist, addBlocklist, removeBlocklist, getConnectionLog, moveBlockToAllow } from '@/api/client'
import type { FirewallStatus, BlockEvent, AllowEntry, BlocklistEntry, ConnectionLogEntry } from '@/api/types'

const { t } = useI18n()

// ── Dashboard state ──

const status = ref<FirewallStatus | null>(null)
const loading = ref(true)
const error = ref('')
const activeFilter = ref<'all' | 'reputation' | 'tor' | 'vpn' | 'geo'>('all')

// ── Data source toggle: live (in-memory) vs history (DB) ──

type DataSource = 'live' | 'history'
const dataSource = ref<DataSource>('live')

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
      loadConnectionLog(),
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

// ── Blocks helpers ──

const filteredLiveBlocks = computed<BlockEvent[]>(() => {
  if (!status.value) return []
  const blocks = status.value.recent_blocks
  if (activeFilter.value === 'all') return blocks
  return blocks.filter(b => b.reason === activeFilter.value)
})

const filteredHistoryBlocks = computed<ConnectionLogEntry[]>(() => {
  if (activeFilter.value === 'all') return connectionLog.value
  return connectionLog.value.filter(e => e.reason === activeFilter.value)
})

function formatTime(ts: number): string {
  const diff = Math.floor(Date.now() / 1000) - ts
  if (diff < 60) return t('pages.firewallPage.timeJustNow')
  if (diff < 3600) return t('pages.firewallPage.timeMinAgo', { n: Math.floor(diff / 60) })
  if (diff < 86400) return t('pages.firewallPage.timeHrsAgo', { n: Math.floor(diff / 3600) })
  return t('pages.firewallPage.timeDaysAgo', { n: Math.floor(diff / 86400) })
}

function reasonLabel(reason: string): string {
  const map: Record<string, string> = {
    reputation: t('pages.firewallPage.reasonReputation'),
    tor: t('pages.firewallPage.reasonTor'),
    vpn: t('pages.firewallPage.reasonVpn'),
    geo: t('pages.firewallPage.reasonGeo'),
  }
  return map[reason] ?? reason
}

function reasonVariant(reason: string): string {
  const map: Record<string, string> = { reputation: 'red', tor: 'purple', vpn: 'blue', geo: 'amber' }
  return map[reason] ?? 'gray'
}

function providerVariant(provider: string): string {
  const map: Record<string, string> = { abuseipdb: 'red', crowdsec: 'blue', 'tor-list': 'purple', getipintel: 'indigo' }
  return map[provider] ?? 'gray'
}

function setFilter(filter: typeof activeFilter.value) {
  activeFilter.value = activeFilter.value === filter ? 'all' : filter
}

// ── Connection log (history) ──

const connectionLog = ref<ConnectionLogEntry[]>([])
const logTotal = ref(0)
const logPage = ref(1)
const logLimit = 50

async function loadConnectionLog() {
  try {
    const resp = await getConnectionLog(logPage.value, logLimit)
    connectionLog.value = resp.entries
    logTotal.value = resp.total
  } catch {
    // Non-critical
  }
}

const logTotalPages = computed(() => Math.max(1, Math.ceil(logTotal.value / logLimit)))

function logPrevPage() {
  if (logPage.value > 1) {
    logPage.value--
    loadConnectionLog()
  }
}

function logNextPage() {
  if (logPage.value < logTotalPages.value) {
    logPage.value++
    loadConnectionLog()
  }
}

// ── Block-to-allow action ──

async function handleMoveToAllow(ip: string) {
  overrideError.value = ''
  try {
    const entry = await moveBlockToAllow(ip)
    allowEntries.value.unshift(entry)
    blockEntries.value = blockEntries.value.filter(e => e.ip !== ip)
    status.value = await getFirewallStatus()
    loadConnectionLog()
  } catch (e: unknown) {
    overrideError.value = toErrorMessage(e, 'Failed to move to allowlist')
  }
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

        <!-- ── Blocks (when enabled) ── -->
        <template v-if="config.enabled">
          <!-- Stats strip + source toggle -->
          <div class="flex items-center gap-3 mt-6 mb-4">
            <!-- Stats cards -->
            <button
              v-for="stat in [
                { key: 'reputation' as const, color: 'red', count: status.counters.reputation },
                { key: 'tor' as const, color: 'purple', count: status.counters.tor },
                { key: 'vpn' as const, color: 'blue', count: status.counters.vpn },
                { key: 'geo' as const, color: 'amber', count: status.counters.geo },
                { key: 'all' as const, color: 'emerald', count: status.counters.allowed },
              ]"
              :key="stat.key"
              class="flex-1 rounded-lg p-3 text-left transition-all cursor-pointer border-none ring-1 focus:outline-none focus-visible:ring-2 focus-visible:ring-admin-accent"
              :class="activeFilter === stat.key
                ? `bg-${stat.color}-50 ring-${stat.color}-200`
                : 'bg-admin-surface ring-admin-border hover:bg-admin-surface hover:ring-admin-muted'"
              @click="setFilter(stat.key)"
            >
              <div class="text-xl font-bold" :class="`text-${stat.color}-600`">{{ stat.count.toLocaleString() }}</div>
              <div class="text-[10px] text-admin-muted mt-0.5 uppercase tracking-wide">
                {{ stat.key === 'all' ? t('pages.firewallPage.allowed') : reasonLabel(stat.key) }}
              </div>
            </button>

            <!-- Source toggle -->
            <div class="flex flex-col items-center gap-1 ml-1">
              <div class="source-toggle">
                <button
                  class="source-btn"
                  :class="dataSource === 'live' ? 'source-btn-active' : ''"
                  @click="dataSource = 'live'"
                >{{ t('pages.firewallPage.sourceLive') }}</button>
                <button
                  class="source-btn"
                  :class="dataSource === 'history' ? 'source-btn-active' : ''"
                  @click="dataSource = 'history'"
                >{{ t('pages.firewallPage.sourceHistory') }}</button>
              </div>
            </div>
          </div>

          <!-- Active layers -->
          <div class="flex items-center gap-2 mb-4 text-xs">
            <Badge :variant="status.reputation_enabled ? 'emerald' : 'gray'">
              {{ t('pages.firewallPage.badgeReputation', { state: status.reputation_enabled ? t('pages.firewallPage.stateOn') : t('pages.firewallPage.stateOff') }) }}
            </Badge>
            <Badge :variant="status.tor_enabled ? 'purple' : 'gray'">
              {{ t('pages.firewallPage.badgeTor', { state: status.tor_enabled ? t('pages.firewallPage.stateBlocked') : t('pages.firewallPage.stateOff') }) }}
            </Badge>
            <Badge :variant="status.vpn_enabled ? 'indigo' : 'gray'">
              {{ t('pages.firewallPage.badgeVpn', { state: status.vpn_enabled ? t('pages.firewallPage.stateBlocked') : t('pages.firewallPage.stateOff') }) }}
            </Badge>
            <Badge :variant="status.geoip_enabled ? 'blue' : 'gray'">
              {{ t('pages.firewallPage.badgeGeoip', { state: status.geoip_enabled ? t('pages.firewallPage.stateOn') : t('pages.firewallPage.stateOff') }) }}
            </Badge>
            <span class="ml-auto text-admin-muted">{{ t('pages.firewallPage.threshold', { n: status.threshold }) }}</span>
          </div>

          <!-- ═══ Live blocks ═══ -->
          <div v-if="dataSource === 'live'" class="bg-admin-surface border border-admin-border rounded-lg p-5">
            <EmptyState v-if="filteredLiveBlocks.length === 0" icon="i-carbon-security" compact>
              {{ t('pages.firewallPage.noLiveBlocks') }}
            </EmptyState>

            <table v-else class="w-full text-sm">
              <thead>
                <tr class="text-left text-xs text-admin-muted uppercase tracking-wide border-b border-admin-border">
                  <th class="pb-2 font-medium">{{ t('pages.firewallPage.colIpAddress') }}</th>
                  <th class="pb-2 font-medium">{{ t('pages.firewallPage.colReason') }}</th>
                  <th class="pb-2 font-medium">{{ t('pages.firewallPage.colCountry') }}</th>
                  <th class="pb-2 font-medium">{{ t('pages.firewallPage.colScore') }}</th>
                  <th class="pb-2 font-medium">{{ t('pages.firewallPage.colSource') }}</th>
                  <th class="pb-2 font-medium">{{ t('pages.firewallPage.colTime') }}</th>
                  <th class="pb-2 font-medium text-right">{{ t('pages.firewallPage.colHits') }}</th>
                  <th class="pb-2 font-medium text-right">{{ t('pages.firewallPage.colActions') }}</th>
                </tr>
              </thead>
              <tbody>
                <tr
                  v-for="event in filteredLiveBlocks"
                  :key="event.ip"
                  class="border-b border-admin-border hover:bg-admin-surface/50"
                >
                  <td class="py-2.5 font-mono text-xs text-admin-muted">{{ event.ip }}</td>
                  <td class="py-2.5">
                    <Badge :variant="reasonVariant(event.reason)" size="xs">{{ reasonLabel(event.reason) }}</Badge>
                  </td>
                  <td class="py-2.5 text-xs text-admin-muted">{{ event.country ?? '—' }}</td>
                  <td class="py-2.5 text-admin-muted">{{ event.score ?? '—' }}</td>
                  <td class="py-2.5">
                    <Badge :variant="providerVariant(event.provider)" size="xs">{{ event.provider }}</Badge>
                  </td>
                  <td class="py-2.5 text-admin-muted">{{ formatTime(event.timestamp) }}</td>
                  <td class="py-2.5 text-right text-admin-muted">{{ event.hits }}</td>
                  <td class="py-2.5 text-right">
                    <button
                      class="text-xs text-emerald-600 hover:text-emerald-700 bg-emerald-50 hover:bg-emerald-100 px-2 py-0.5 rounded border border-emerald-200"
                      @click="handleMoveToAllow(event.ip)"
                    >{{ t('pages.firewallPage.allow') }}</button>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>

          <!-- ═══ History blocks ═══ -->
          <div v-if="dataSource === 'history'" class="bg-admin-surface border border-admin-border rounded-lg p-5">
            <EmptyState v-if="filteredHistoryBlocks.length === 0" icon="i-carbon-catalog" compact>
              {{ t('pages.firewallPage.noHistoryBlocks') }}
            </EmptyState>

            <template v-else>
              <table class="w-full text-sm">
                <thead>
                  <tr class="text-left text-xs text-admin-muted uppercase tracking-wide border-b border-admin-border">
                    <th class="pb-2 font-medium">{{ t('pages.firewallPage.colIpAddress') }}</th>
                    <th class="pb-2 font-medium">{{ t('pages.firewallPage.colReason') }}</th>
                    <th class="pb-2 font-medium">{{ t('pages.firewallPage.colCountry') }}</th>
                    <th class="pb-2 font-medium">{{ t('pages.firewallPage.colScore') }}</th>
                    <th class="pb-2 font-medium">{{ t('pages.firewallPage.colSource') }}</th>
                    <th class="pb-2 font-medium">{{ t('pages.firewallPage.colFirstSeen') }}</th>
                    <th class="pb-2 font-medium">{{ t('pages.firewallPage.colLastSeen') }}</th>
                    <th class="pb-2 font-medium text-right">{{ t('pages.firewallPage.colHits') }}</th>
                    <th class="pb-2 font-medium text-right">{{ t('pages.firewallPage.colActions') }}</th>
                  </tr>
                </thead>
                <tbody>
                  <tr
                    v-for="entry in filteredHistoryBlocks"
                    :key="entry.id"
                    class="border-b border-admin-border hover:bg-admin-surface/50"
                  >
                    <td class="py-2.5 font-mono text-xs text-admin-muted">{{ entry.ip }}</td>
                    <td class="py-2.5">
                      <Badge :variant="reasonVariant(entry.reason)" size="xs">{{ reasonLabel(entry.reason) }}</Badge>
                    </td>
                    <td class="py-2.5 text-xs text-admin-muted">{{ entry.country ?? '—' }}</td>
                    <td class="py-2.5 text-admin-muted">{{ entry.score ?? '—' }}</td>
                    <td class="py-2.5">
                      <Badge :variant="providerVariant(entry.provider)" size="xs">{{ entry.provider }}</Badge>
                    </td>
                    <td class="py-2.5 text-xs text-admin-muted">{{ entry.first_seen }}</td>
                    <td class="py-2.5 text-xs text-admin-muted">{{ entry.last_seen }}</td>
                    <td class="py-2.5 text-right text-admin-muted">{{ entry.hits }}</td>
                    <td class="py-2.5 text-right">
                      <button
                        class="text-xs text-emerald-600 hover:text-emerald-700 bg-emerald-50 hover:bg-emerald-100 px-2 py-0.5 rounded border border-emerald-200"
                        @click="handleMoveToAllow(entry.ip)"
                      >{{ t('pages.firewallPage.allow') }}</button>
                    </td>
                  </tr>
                </tbody>
              </table>

              <!-- Pagination -->
              <div v-if="logTotalPages > 1" class="flex items-center justify-between mt-3 text-xs text-admin-muted">
                <span>{{ t('pages.firewallPage.entriesTotal', { n: logTotal }) }}</span>
                <div class="flex items-center gap-2">
                  <button
                    class="px-2 py-1 border border-admin-border rounded hover:bg-admin-surface disabled:opacity-40"
                    :disabled="logPage <= 1"
                    @click="logPrevPage"
                  >{{ t('pages.firewallPage.prev') }}</button>
                  <span>{{ t('pages.firewallPage.pageOf', { page: logPage, total: logTotalPages }) }}</span>
                  <button
                    class="px-2 py-1 border border-admin-border rounded hover:bg-admin-surface disabled:opacity-40"
                    :disabled="logPage >= logTotalPages"
                    @click="logNextPage"
                  >{{ t('pages.firewallPage.next') }}</button>
                </div>
              </div>
            </template>
          </div>
        </template>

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

<style scoped>

/* ── Source toggle ── */
.source-toggle {
  display: flex;
  border: 1px solid var(--admin-border);
  border-radius: 6px;
  overflow: hidden;
}
.source-btn {
  padding: 0.35rem 0.6rem;
  font-size: 0.65rem;
  font-weight: 500;
  border: none;
  cursor: pointer;
  background: var(--admin-surface);
  color: var(--admin-muted);
  transition: all 0.15s;
}
.source-btn:hover { background: var(--admin-bg); color: var(--admin-muted); }
.source-btn-active {
  background: var(--admin-accent-soft);
  color: var(--admin-accent);
}
</style>
