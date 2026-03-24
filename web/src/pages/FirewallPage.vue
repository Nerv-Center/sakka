<script setup lang="ts">
import { ref, computed, onMounted, watch } from 'vue'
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
import { getFirewallStatus, getSettings, updateSettings, listAllowlist, addAllowlist, removeAllowlist, listBlocklist, addBlocklist, removeBlocklist, getConnectionLog, moveBlockToAllow } from '@/api/client'
import type { FirewallStatus, BlockEvent, AllowEntry, BlocklistEntry, ConnectionLogEntry } from '@/api/types'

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
      enabled: rs['ip_reputation.enabled'] === 'true',
      threshold: parseInt(rs['ip_reputation.threshold'] ?? '80', 10),
      abuseipdbKey: rs['ip_reputation.abuseipdb_key'] ?? '',
      crowdsecUrl: rs['ip_reputation.crowdsec_url'] ?? '',
      crowdsecKey: rs['ip_reputation.crowdsec_key'] ?? '',
      getipintelEmail: rs['security.getipintel_email'] ?? '',
      blockTor: rs['ip_reputation.block_tor'] === 'true',
      blockVpn: rs['ip_reputation.block_vpn'] === 'true',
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
  if (diff < 60) return 'just now'
  if (diff < 3600) return `${Math.floor(diff / 60)} min ago`
  if (diff < 86400) return `${Math.floor(diff / 3600)} hrs ago`
  return `${Math.floor(diff / 86400)} days ago`
}

function reasonLabel(reason: string): string {
  const map: Record<string, string> = { reputation: 'Reputation', tor: 'Tor Exit', vpn: 'VPN', geo: 'GeoIP' }
  return map[reason] ?? reason
}

function reasonVariant(reason: string): string {
  const map: Record<string, string> = { reputation: 'red', tor: 'purple', vpn: 'blue', geo: 'indigo' }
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
  <PageHeader title="Firewall" subtitle="Monitor blocked threats and manage IP access controls." />

  <div class="flex-1 overflow-y-auto">
    <div class="p-8" :class="configDirty ? 'pb-24' : ''">
      <LoadingPlaceholder v-if="loading" />
      <ErrorBanner v-else-if="error" :message="error" @dismiss="error = ''" />

      <template v-else-if="status">
        <!-- ── Configuration ── -->
        <SectionCard title="Configuration" subtitle="Enable and configure IP reputation checking, Tor blocking, and VPN blocking.">
          <div class="flex items-center justify-between py-2">
            <div>
              <div class="text-sm font-medium text-gray-700">Enable Firewall</div>
              <div class="text-xs text-gray-400">Check incoming IPs against abuse databases.</div>
            </div>
            <ToggleSwitch v-model="config.enabled" />
          </div>

          <template v-if="config.enabled">
            <div class="border-t border-gray-100 mt-3 pt-3 space-y-4">
              <RangeSlider
                :model-value="100 - config.threshold"
                :min="0" :max="100" :step="5"
                label="Sensitivity"
                :default-value="20"
                :snaps="[0, 25, 50, 75, 100]"
                @update:model-value="config.threshold = 100 - $event"
              />
              <div class="flex justify-between text-[10px] text-gray-300 -mt-2">
                <span>Lenient (0)</span>
                <span>Recommended (20)</span>
                <span>Aggressive (100)</span>
              </div>

              <div class="grid grid-cols-2 gap-4">
                <div class="flex items-center justify-between">
                  <div>
                    <div class="text-sm text-gray-700">Block Tor</div>
                    <div class="text-xs text-gray-400">Tor exit nodes</div>
                  </div>
                  <ToggleSwitch v-model="config.blockTor" />
                </div>
                <div class="flex items-center justify-between">
                  <div>
                    <div class="text-sm text-gray-700">Block VPN</div>
                    <div class="text-xs text-gray-400">Known VPN endpoints</div>
                  </div>
                  <ToggleSwitch v-model="config.blockVpn" />
                </div>
              </div>

              <!-- Provider availability -->
              <div class="border-t border-gray-100 pt-3">
                <div class="text-xs font-medium text-gray-500 uppercase tracking-wide mb-2">Intelligence Providers</div>
                <div class="space-y-1.5">
                  <div class="flex items-center gap-2 text-sm">
                    <div class="w-1.5 h-1.5 rounded-full" :class="config.abuseipdbKey ? 'bg-emerald-500' : 'bg-gray-300'" />
                    <span :class="config.abuseipdbKey ? 'text-gray-700' : 'text-gray-400'">AbuseIPDB</span>
                    <Badge v-if="config.abuseipdbKey" variant="emerald" size="xs">Connected</Badge>
                    <span v-else class="text-xs text-gray-400">Not configured</span>
                  </div>
                  <div class="flex items-center gap-2 text-sm">
                    <div class="w-1.5 h-1.5 rounded-full" :class="config.crowdsecKey ? 'bg-emerald-500' : 'bg-gray-300'" />
                    <span :class="config.crowdsecKey ? 'text-gray-700' : 'text-gray-400'">CrowdSec</span>
                    <Badge v-if="config.crowdsecKey" variant="emerald" size="xs">Connected</Badge>
                    <span v-else class="text-xs text-gray-400">Not configured</span>
                  </div>
                  <div class="flex items-center gap-2 text-sm">
                    <div class="w-1.5 h-1.5 rounded-full" :class="config.getipintelEmail ? 'bg-emerald-500' : 'bg-gray-300'" />
                    <span :class="config.getipintelEmail ? 'text-gray-700' : 'text-gray-400'">GetIPIntel</span>
                    <Badge v-if="config.getipintelEmail" variant="emerald" size="xs">Connected</Badge>
                    <span v-else class="text-xs text-gray-400">Not configured</span>
                  </div>
                </div>
                <div v-if="!config.abuseipdbKey && !config.crowdsecKey && !config.getipintelEmail" class="text-xs text-gray-400 mt-2">
                  Add provider API keys in
                  <RouterLink to="/settings" class="text-indigo-500 hover:underline">Settings</RouterLink>
                  to enable reputation-based blocking.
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
                { key: 'geo' as const, color: 'indigo', count: status.counters.geo },
                { key: 'all' as const, color: 'emerald', count: status.counters.allowed },
              ]"
              :key="stat.key"
              class="flex-1 bg-white border rounded-lg p-3 text-left transition-all cursor-pointer"
              :class="activeFilter === stat.key
                ? `ring-2 ring-${stat.color}-300 border-${stat.color}-300`
                : 'border-gray-200 hover:border-gray-300'"
              @click="setFilter(stat.key)"
            >
              <div class="text-xl font-bold" :class="`text-${stat.color}-600`">{{ stat.count.toLocaleString() }}</div>
              <div class="text-[10px] text-gray-500 mt-0.5 uppercase tracking-wide">
                {{ stat.key === 'all' ? 'Allowed' : reasonLabel(stat.key) }}
              </div>
            </button>

            <!-- Source toggle -->
            <div class="flex flex-col items-center gap-1 ml-1">
              <div class="source-toggle">
                <button
                  class="source-btn"
                  :class="dataSource === 'live' ? 'source-btn-active' : ''"
                  @click="dataSource = 'live'"
                >Live</button>
                <button
                  class="source-btn"
                  :class="dataSource === 'history' ? 'source-btn-active' : ''"
                  @click="dataSource = 'history'"
                >History</button>
              </div>
            </div>
          </div>

          <!-- Active layers -->
          <div class="flex items-center gap-2 mb-4 text-xs">
            <Badge :variant="status.reputation_enabled ? 'emerald' : 'gray'">
              Reputation: {{ status.reputation_enabled ? 'ON' : 'OFF' }}
            </Badge>
            <Badge :variant="status.tor_enabled ? 'purple' : 'gray'">
              Tor: {{ status.tor_enabled ? 'BLOCKED' : 'OFF' }}
            </Badge>
            <Badge :variant="status.vpn_enabled ? 'indigo' : 'gray'">
              VPN: {{ status.vpn_enabled ? 'BLOCKED' : 'OFF' }}
            </Badge>
            <Badge :variant="status.geoip_enabled ? 'blue' : 'gray'">
              GeoIP: {{ status.geoip_enabled ? 'ON' : 'OFF' }}
            </Badge>
            <span class="ml-auto text-gray-400">Threshold: {{ status.threshold }}</span>
          </div>

          <!-- ═══ Live blocks ═══ -->
          <div v-if="dataSource === 'live'" class="bg-white border border-gray-200 rounded-lg p-5">
            <EmptyState v-if="filteredLiveBlocks.length === 0" icon="i-carbon-security" compact>
              No blocks recorded since last restart.
            </EmptyState>

            <table v-else class="w-full text-sm">
              <thead>
                <tr class="text-left text-xs text-gray-400 uppercase tracking-wide border-b border-gray-100">
                  <th class="pb-2 font-medium">IP Address</th>
                  <th class="pb-2 font-medium">Reason</th>
                  <th class="pb-2 font-medium">Country</th>
                  <th class="pb-2 font-medium">Score</th>
                  <th class="pb-2 font-medium">Source</th>
                  <th class="pb-2 font-medium">Time</th>
                  <th class="pb-2 font-medium text-right">Hits</th>
                  <th class="pb-2 font-medium text-right">Actions</th>
                </tr>
              </thead>
              <tbody>
                <tr
                  v-for="event in filteredLiveBlocks"
                  :key="event.ip"
                  class="border-b border-gray-50 hover:bg-gray-50/50"
                >
                  <td class="py-2.5 font-mono text-xs text-gray-600">{{ event.ip }}</td>
                  <td class="py-2.5">
                    <Badge :variant="reasonVariant(event.reason)" size="xs">{{ reasonLabel(event.reason) }}</Badge>
                  </td>
                  <td class="py-2.5 text-xs text-gray-500">{{ event.country ?? '—' }}</td>
                  <td class="py-2.5 text-gray-600">{{ event.score ?? '—' }}</td>
                  <td class="py-2.5">
                    <Badge :variant="providerVariant(event.provider)" size="xs">{{ event.provider }}</Badge>
                  </td>
                  <td class="py-2.5 text-gray-400">{{ formatTime(event.timestamp) }}</td>
                  <td class="py-2.5 text-right text-gray-600">{{ event.hits }}</td>
                  <td class="py-2.5 text-right">
                    <button
                      class="text-xs text-emerald-600 hover:text-emerald-700 bg-emerald-50 hover:bg-emerald-100 px-2 py-0.5 rounded border border-emerald-200"
                      @click="handleMoveToAllow(event.ip)"
                    >Allow</button>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>

          <!-- ═══ History blocks ═══ -->
          <div v-if="dataSource === 'history'" class="bg-white border border-gray-200 rounded-lg p-5">
            <EmptyState v-if="filteredHistoryBlocks.length === 0" icon="i-carbon-catalog" compact>
              No persistent blocks recorded yet.
            </EmptyState>

            <template v-else>
              <table class="w-full text-sm">
                <thead>
                  <tr class="text-left text-xs text-gray-400 uppercase tracking-wide border-b border-gray-100">
                    <th class="pb-2 font-medium">IP Address</th>
                    <th class="pb-2 font-medium">Reason</th>
                    <th class="pb-2 font-medium">Country</th>
                    <th class="pb-2 font-medium">Score</th>
                    <th class="pb-2 font-medium">Source</th>
                    <th class="pb-2 font-medium">First Seen</th>
                    <th class="pb-2 font-medium">Last Seen</th>
                    <th class="pb-2 font-medium text-right">Hits</th>
                    <th class="pb-2 font-medium text-right">Actions</th>
                  </tr>
                </thead>
                <tbody>
                  <tr
                    v-for="entry in filteredHistoryBlocks"
                    :key="entry.id"
                    class="border-b border-gray-50 hover:bg-gray-50/50"
                  >
                    <td class="py-2.5 font-mono text-xs text-gray-600">{{ entry.ip }}</td>
                    <td class="py-2.5">
                      <Badge :variant="reasonVariant(entry.reason)" size="xs">{{ reasonLabel(entry.reason) }}</Badge>
                    </td>
                    <td class="py-2.5 text-xs text-gray-500">{{ entry.country ?? '—' }}</td>
                    <td class="py-2.5 text-gray-600">{{ entry.score ?? '—' }}</td>
                    <td class="py-2.5">
                      <Badge :variant="providerVariant(entry.provider)" size="xs">{{ entry.provider }}</Badge>
                    </td>
                    <td class="py-2.5 text-xs text-gray-400">{{ entry.first_seen }}</td>
                    <td class="py-2.5 text-xs text-gray-400">{{ entry.last_seen }}</td>
                    <td class="py-2.5 text-right text-gray-600">{{ entry.hits }}</td>
                    <td class="py-2.5 text-right">
                      <button
                        class="text-xs text-emerald-600 hover:text-emerald-700 bg-emerald-50 hover:bg-emerald-100 px-2 py-0.5 rounded border border-emerald-200"
                        @click="handleMoveToAllow(entry.ip)"
                      >Allow</button>
                    </td>
                  </tr>
                </tbody>
              </table>

              <!-- Pagination -->
              <div v-if="logTotalPages > 1" class="flex items-center justify-between mt-3 text-xs text-gray-400">
                <span>{{ logTotal }} entries total</span>
                <div class="flex items-center gap-2">
                  <button
                    class="px-2 py-1 border border-gray-200 rounded hover:bg-gray-50 disabled:opacity-40"
                    :disabled="logPage <= 1"
                    @click="logPrevPage"
                  >Prev</button>
                  <span>Page {{ logPage }} of {{ logTotalPages }}</span>
                  <button
                    class="px-2 py-1 border border-gray-200 rounded hover:bg-gray-50 disabled:opacity-40"
                    :disabled="logPage >= logTotalPages"
                    @click="logNextPage"
                  >Next</button>
                </div>
              </div>
            </template>
          </div>
        </template>

        <!-- ── Rules (collapsible) ── -->
        <DisclosureSection title="Allow & Block Lists" class="mt-6">
          <template #header-right>
            <span class="text-xs text-gray-400">
              {{ allowEntries.length }} allowed, {{ blockEntries.length }} blocked
            </span>
          </template>

          <div v-if="overrideError" class="text-xs text-red-500 mb-3">{{ overrideError }}</div>

          <div class="grid grid-cols-2 gap-6">
            <!-- Allowlist -->
            <div>
              <h4 class="text-xs font-medium text-gray-500 uppercase tracking-wide mb-2">Always Allow</h4>
              <div class="flex gap-2 mb-3">
                <input
                  v-model="newAllowIp"
                  type="text"
                  class="flex-1 px-2 py-1 text-sm border border-gray-200 rounded-md focus:ring-1 focus:ring-indigo-300 focus:border-indigo-300 outline-none font-mono"
                  placeholder="IP or CIDR"
                  @keydown.enter="handleAddAllow"
                >
                <button
                  class="px-2 py-1 text-xs bg-emerald-50 text-emerald-600 rounded-md hover:bg-emerald-100 border border-emerald-200"
                  @click="handleAddAllow"
                >Add</button>
              </div>
              <div class="space-y-1">
                <div
                  v-for="entry in allowEntries"
                  :key="entry.id"
                  class="flex items-center gap-2 px-2 py-1 bg-emerald-50 rounded text-sm group"
                >
                  <span class="font-mono text-xs text-emerald-700">{{ entry.ip }}</span>
                  <span v-if="entry.note" class="text-xs text-gray-400 truncate">{{ entry.note }}</span>
                  <button
                    class="ml-auto text-gray-300 hover:text-red-500 opacity-0 group-hover:opacity-100 text-xs"
                    @click="handleRemoveAllow(entry.ip)"
                  >x</button>
                </div>
              </div>
              <div v-if="allowEntries.length === 0" class="text-xs text-gray-400">No entries</div>
            </div>

            <!-- Blocklist -->
            <div>
              <h4 class="text-xs font-medium text-gray-500 uppercase tracking-wide mb-2">Always Block</h4>
              <div class="flex gap-2 mb-3">
                <input
                  v-model="newBlockIp"
                  type="text"
                  class="flex-1 px-2 py-1 text-sm border border-gray-200 rounded-md focus:ring-1 focus:ring-indigo-300 focus:border-indigo-300 outline-none font-mono"
                  placeholder="IP or CIDR"
                  @keydown.enter="handleAddBlock"
                >
                <button
                  class="px-2 py-1 text-xs bg-red-50 text-red-600 rounded-md hover:bg-red-100 border border-red-200"
                  @click="handleAddBlock"
                >Add</button>
              </div>
              <div class="space-y-1">
                <div
                  v-for="entry in blockEntries"
                  :key="entry.id"
                  class="flex items-center gap-2 px-2 py-1 bg-red-50 rounded text-sm group"
                >
                  <span class="font-mono text-xs text-red-700">{{ entry.ip }}</span>
                  <span v-if="entry.reason" class="text-xs text-gray-400 truncate">{{ entry.reason }}</span>
                  <button
                    class="ml-auto text-gray-300 hover:text-red-500 opacity-0 group-hover:opacity-100 text-xs"
                    @click="handleRemoveBlock(entry.ip)"
                  >x</button>
                </div>
              </div>
              <div v-if="blockEntries.length === 0" class="text-xs text-gray-400">No entries</div>
            </div>
          </div>
        </DisclosureSection>
      </template>
    </div>
  </div>

  <!-- Sticky save footer -->
  <Transition name="save-footer">
    <div
      v-if="configDirty || saving"
      class="fixed bottom-0 left-0 right-0 bg-white border-t border-gray-200 px-8 py-3 flex items-center gap-3 z-50"
      style="box-shadow: 0 -2px 8px rgba(0,0,0,0.04)"
    >
      <div
        class="w-1.5 h-1.5 rounded-full shrink-0"
        :class="saveStatus === 'saved' ? 'bg-emerald-500' : 'bg-orange-400'"
      />
      <span class="text-xs" :class="saveStatus === 'saved' ? 'text-emerald-600' : 'text-gray-500'">
        {{ saveStatus === 'saved' ? 'Saved' : 'Unsaved changes' }}
      </span>
      <span v-if="saveStatus === 'error'" class="text-xs text-red-500 ml-1">Save failed</span>
      <div class="ml-auto flex items-center gap-3">
        <button
          class="text-xs text-gray-400 hover:text-gray-600 bg-transparent border-none cursor-pointer"
          @click="discardConfig"
        >Discard</button>
        <button
          class="btn-primary"
          :disabled="saving || !configDirty"
          @click="saveConfig"
        >{{ saving ? 'Saving...' : 'Save' }}</button>
      </div>
    </div>
  </Transition>
</template>

<style scoped>
.save-footer-enter-active,
.save-footer-leave-active {
  transition: transform 0.2s ease, opacity 0.2s ease;
}
.save-footer-enter-from,
.save-footer-leave-to {
  transform: translateY(100%);
  opacity: 0;
}

/* ── Source toggle ── */
.source-toggle {
  display: flex;
  border: 1px solid #e5e7eb;
  border-radius: 6px;
  overflow: hidden;
}
.source-btn {
  padding: 0.35rem 0.6rem;
  font-size: 0.65rem;
  font-weight: 500;
  border: none;
  cursor: pointer;
  background: #fff;
  color: #9ca3af;
  transition: all 0.15s;
}
.source-btn:hover { background: #f9fafb; color: #6b7280; }
.source-btn-active {
  background: #eef2ff;
  color: #6366f1;
}
</style>
