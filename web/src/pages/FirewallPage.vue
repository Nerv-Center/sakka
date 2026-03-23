<script setup lang="ts">
import { ref, computed, onMounted, watch } from 'vue'
import PageHeader from '@/components/ui/PageHeader.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import Badge from '@/components/ui/Badge.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import { getFirewallStatus, getSettings, updateSettings, listAllowlist, addAllowlist, removeAllowlist, listBlocklist, addBlocklist, removeBlocklist } from '@/api/client'
import type { FirewallStatus, BlockEvent, AllowEntry, BlocklistEntry } from '@/api/types'

// ── Dashboard state ──

const status = ref<FirewallStatus | null>(null)
const loading = ref(true)
const error = ref('')
const activeFilter = ref<'all' | 'reputation' | 'tor' | 'vpn'>('all')

// ── Config state ──

const config = ref({
  enabled: false,
  threshold: 80,
  abuseipdbKey: '',
  crowdsecUrl: '',
  crowdsecKey: '',
  blockTor: false,
  blockVpn: false,
})
const configDirty = ref(false)
const saving = ref(false)
const saveStatus = ref<'idle' | 'saved' | 'error'>('idle')
let configSnapshot = ''

function takeSnapshot() {
  configSnapshot = JSON.stringify(config.value)
  configDirty.value = false
}

watch(config, () => {
  configDirty.value = JSON.stringify(config.value) !== configSnapshot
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
      enabled: rs['ip_reputation.enabled'] === 'true',
      threshold: parseInt(rs['ip_reputation.threshold'] ?? '80', 10),
      abuseipdbKey: rs['ip_reputation.abuseipdb_key'] ?? '',
      crowdsecUrl: rs['ip_reputation.crowdsec_url'] ?? '',
      crowdsecKey: rs['ip_reputation.crowdsec_key'] ?? '',
      blockTor: rs['ip_reputation.block_tor'] === 'true',
      blockVpn: rs['ip_reputation.block_vpn'] === 'true',
    }
    takeSnapshot()
  } catch (e: any) {
    error.value = e.message || 'Failed to load firewall status'
  } finally {
    loading.value = false
  }
}

onMounted(load)

// ── Save config ──

async function saveConfig() {
  saving.value = true
  saveStatus.value = 'idle'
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
  } catch {
    saveStatus.value = 'error'
  } finally {
    saving.value = false
  }
}

function discardConfig() {
  config.value = JSON.parse(configSnapshot)
  configDirty.value = false
}

// ── Dashboard helpers ──

const filteredBlocks = computed<BlockEvent[]>(() => {
  if (!status.value) return []
  const blocks = status.value.recent_blocks
  if (activeFilter.value === 'all') return blocks
  return blocks.filter(b => b.reason === activeFilter.value)
})

function formatTime(ts: number): string {
  const diff = Math.floor(Date.now() / 1000) - ts
  if (diff < 60) return 'just now'
  if (diff < 3600) return `${Math.floor(diff / 60)} min ago`
  if (diff < 86400) return `${Math.floor(diff / 3600)} hrs ago`
  return `${Math.floor(diff / 86400)} days ago`
}

function reasonLabel(reason: string): string {
  const map: Record<string, string> = { reputation: 'Reputation', tor: 'Tor Exit', vpn: 'VPN' }
  return map[reason] ?? reason
}

function reasonVariant(reason: string): string {
  const map: Record<string, string> = { reputation: 'red', tor: 'purple', vpn: 'blue' }
  return map[reason] ?? 'gray'
}

function providerVariant(provider: string): string {
  const map: Record<string, string> = { abuseipdb: 'red', crowdsec: 'blue', 'tor-list': 'purple' }
  return map[provider] ?? 'gray'
}

function setFilter(filter: typeof activeFilter.value) {
  activeFilter.value = activeFilter.value === filter ? 'all' : filter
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
  } catch (e: any) {
    overrideError.value = e.message || 'Failed to add'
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
  } catch (e: any) {
    overrideError.value = e.message || 'Failed to add'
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
                v-model="config.threshold"
                :min="0" :max="100" :step="5"
                label="Block Threshold"
                :default-value="80"
                :snaps="[0, 25, 50, 75, 100]"
              />
              <div class="flex justify-between text-[10px] text-gray-300 -mt-2">
                <span>Aggressive (0)</span>
                <span>Recommended (80)</span>
                <span>Lenient (100)</span>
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

              <!-- Provider availability (keys configured in Settings > Integrations) -->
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
                </div>
                <div v-if="!config.abuseipdbKey && !config.crowdsecKey" class="text-xs text-gray-400 mt-2">
                  Add provider API keys in
                  <RouterLink to="/settings" class="text-indigo-500 hover:underline">Settings</RouterLink>
                  to enable reputation-based blocking.
                </div>
              </div>
            </div>
          </template>
        </SectionCard>

        <!-- ── Dashboard (only when enabled) ── -->
        <template v-if="status.enabled">
          <!-- Stats cards (clickable = filters) -->
          <div class="grid grid-cols-4 gap-4 mt-6 mb-6">
            <button
              class="bg-white border rounded-lg p-4 text-left transition-all cursor-pointer"
              :class="activeFilter === 'reputation' ? 'ring-2 ring-red-300 border-red-300' : 'border-gray-200 hover:border-gray-300'"
              @click="setFilter('reputation')"
            >
              <div class="text-2xl font-bold text-red-600">{{ status.counters.reputation }}</div>
              <div class="text-xs text-gray-500 mt-1 uppercase tracking-wide">Blocked (Reputation)</div>
            </button>

            <button
              class="bg-white border rounded-lg p-4 text-left transition-all cursor-pointer"
              :class="activeFilter === 'tor' ? 'ring-2 ring-purple-300 border-purple-300' : 'border-gray-200 hover:border-gray-300'"
              @click="setFilter('tor')"
            >
              <div class="text-2xl font-bold text-purple-600">{{ status.counters.tor }}</div>
              <div class="text-xs text-gray-500 mt-1 uppercase tracking-wide">Blocked (Tor)</div>
            </button>

            <button
              class="bg-white border rounded-lg p-4 text-left transition-all cursor-pointer"
              :class="activeFilter === 'all' ? 'ring-2 ring-emerald-300 border-emerald-300' : 'border-gray-200 hover:border-gray-300'"
              @click="setFilter('all')"
            >
              <div class="text-2xl font-bold text-emerald-600">{{ status.counters.allowed.toLocaleString() }}</div>
              <div class="text-xs text-gray-500 mt-1 uppercase tracking-wide">Allowed</div>
            </button>

            <div class="bg-white border border-gray-200 rounded-lg p-4 text-left">
              <div class="text-2xl font-bold text-gray-700">{{ status.cache_hit_rate.toFixed(1) }}%</div>
              <div class="text-xs text-gray-500 mt-1 uppercase tracking-wide">Cache Hit Rate</div>
            </div>
          </div>

          <!-- Active layers -->
          <div class="flex items-center gap-2 mb-6 text-xs">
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

          <!-- Recent blocks -->
          <div class="mb-8">
            <h3 class="text-sm font-semibold text-gray-700 mb-3">
              Recent Blocks
              <span v-if="activeFilter !== 'all'" class="text-gray-400 font-normal ml-1">({{ activeFilter }})</span>
            </h3>

            <EmptyState v-if="filteredBlocks.length === 0" icon="i-carbon-security" compact>
              No blocks recorded yet.
            </EmptyState>

            <table v-else class="w-full text-sm">
              <thead>
                <tr class="text-left text-xs text-gray-400 uppercase tracking-wide border-b border-gray-100">
                  <th class="pb-2 font-medium">IP Address</th>
                  <th class="pb-2 font-medium">Reason</th>
                  <th class="pb-2 font-medium">Score</th>
                  <th class="pb-2 font-medium">Source</th>
                  <th class="pb-2 font-medium">Time</th>
                  <th class="pb-2 font-medium text-right">Hits</th>
                </tr>
              </thead>
              <tbody>
                <tr
                  v-for="event in filteredBlocks"
                  :key="event.ip"
                  class="border-b border-gray-50 hover:bg-gray-50/50"
                >
                  <td class="py-2.5 font-mono text-xs text-gray-600">{{ event.ip }}</td>
                  <td class="py-2.5">
                    <Badge :variant="reasonVariant(event.reason)" size="xs">{{ reasonLabel(event.reason) }}</Badge>
                  </td>
                  <td class="py-2.5 text-gray-600">{{ event.score ?? '—' }}</td>
                  <td class="py-2.5">
                    <Badge :variant="providerVariant(event.provider)" size="xs">{{ event.provider }}</Badge>
                  </td>
                  <td class="py-2.5 text-gray-400">{{ formatTime(event.timestamp) }}</td>
                  <td class="py-2.5 text-right text-gray-600">{{ event.hits }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </template>

        <!-- ── Manual Overrides ── -->
        <SectionCard title="Manual Overrides" subtitle="Always allow or always block specific IPs or CIDR ranges." class="mt-6">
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
        </SectionCard>
      </template>
    </div>
  </div>

  <!-- Sticky save footer -->
  <Transition name="save-footer">
    <div
      v-if="configDirty || saving || saveStatus === 'saved'"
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
</style>
