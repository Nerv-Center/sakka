<script setup lang="ts">
/**
 * Firewall / Dashboard — the status panel (switch, 24h graph, last block) + per-layer
 * status. Read-only monitoring except for the master "Automated blocking"
 * switch, which lives here and instantly PATCHes
 * `security.ip_reputation_enabled` — the same setting the Automated tab's
 * own master row reads/writes, so the two stay in sync without any shared
 * component (both just read/write the one key).
 *
 * All state-machine logic (panel state, per-layer blocking/off/not-configured,
 * the 24h graph, relative time, block-reason phrasing) lives in
 * firewallState.ts as pure, independently-tested functions — this component
 * only wires API data into them and renders the result.
 */
import { ref, computed, onMounted, onUnmounted } from 'vue'
import { useI18n } from 'vue-i18n'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import Badge from '@/components/ui/Badge.vue'
import DataSourcesLine from './DataSourcesLine.vue'
import {
  getFirewallStatus, getSettings, getInstanceSettings,
  listAllowlist, listBlocklist,
} from '@/api/client'
import type { FirewallStatus } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { useSettingCommit } from '@/composables/useSettingCommit'
import { INSTANCE_SCOPE } from '@/settings/scope'
import type { TranslateFn } from '@/logs/adapters'
import {
  heroState, unavailableLayerCount, reputationLayer, geoLayer, binaryLayer, providerCount,
  levelForThreshold, sumHourly, graphBars, relativeTimeLabel,
  blockReasonLabel, parseCsv,
} from './firewallState'
import type { LayerState, GraphBar } from './firewallState'

const { t, locale } = useI18n()
// Narrows vue-i18n's `t` to the plain shape the pure firewallState.ts
// functions accept — same threading pattern as LogsPage.vue's `tr` for
// logs/adapters.ts.
const tr: TranslateFn = (key, named) => (named ? t(key, named) : t(key))

const master = useSettingCommit<boolean>({
  scope: INSTANCE_SCOPE,
  key: 'security.ip_reputation_enabled',
  initial: false,
  mode: 'atomic',
  fallbackError: 'Could not update automated blocking. Try again.',
  onSuccess: () => { void refreshStatus() },
})

// ── Load ──────────────────────────────────────────────────────────────────

const error = ref('')
const status = ref<FirewallStatus | null>(null)
const threshold = ref(80)
const crowdsecUrl = ref('')
const geoipPath = ref('')
const geoipBlocked = ref<string[]>([])
const geoipAllowed = ref<string[]>([])
const secretsSet = ref<Record<string, boolean>>({})
const allowTotal = ref(0)
const blockTotal = ref(0)
const now = ref(Date.now())

async function loadAll() {
  const [fw, settings, instance, allow, block] = await Promise.all([
    getFirewallStatus(),
    getSettings(),
    getInstanceSettings(),
    listAllowlist(1, 0),
    listBlocklist(1, 0),
  ])
  status.value = fw
  const rs = settings.runtime_settings ?? {}
  const loadedMaster = rs['security.ip_reputation_enabled'] === 'true'
  master.value.value = loadedMaster
  master.stored.value = loadedMaster
  threshold.value = parseInt(rs['security.ip_reputation_threshold'] ?? '80', 10)
  crowdsecUrl.value = rs['security.crowdsec_url'] ?? ''
  geoipPath.value = rs['geoip.mmdb_path'] ?? ''
  geoipBlocked.value = parseCsv(rs['geoip.blocked_countries'] ?? '')
  geoipAllowed.value = parseCsv(rs['geoip.allowed_countries'] ?? '')
  secretsSet.value = instance.secrets_set ?? {}
  allowTotal.value = allow.total
  blockTotal.value = block.total
}

const { loading } = usePageLoad(loadAll, error)

async function refreshStatus() {
  try {
    status.value = await getFirewallStatus()
  } catch {
    // A transient poll failure keeps showing the last good snapshot rather
    // than blanking an already-loaded dashboard.
  }
}

let pollTimer: ReturnType<typeof setInterval> | null = null
let clockTimer: ReturnType<typeof setInterval> | null = null

onMounted(() => {
  pollTimer = setInterval(refreshStatus, 10_000)
  // Drives the cockpit's live "Ns ago" line between polls — the block
  // itself doesn't change, only how long ago it reads.
  clockTimer = setInterval(() => { now.value = Date.now() }, 1000)
})
onUnmounted(() => {
  if (pollTimer !== null) clearInterval(pollTimer)
  if (clockTimer !== null) clearInterval(clockTimer)
})

// ── Master switch (instant apply, no SaveFooter) ────────────────────────

const manualTotal = computed(() => allowTotal.value + blockTotal.value)

// ── 24h graph + ticker ───────────────────────────────────────────────────

const hourlySums = computed(() => sumHourly(status.value?.hourly_blocks ?? []))
const bars = computed(() => graphBars(status.value?.hourly_blocks ?? [], Math.floor(now.value / 1000)))
const maxBarTotal = computed(() => Math.max(0, ...bars.value.map(b => b.total)))

/** 0% for an empty/all-zero graph and for any individual zero-count hour —
 *  never a fudged minimum bar, so a missing hour is visibly absent. */
function barHeightPct(bar: GraphBar): number {
  return maxBarTotal.value > 0 ? (bar.total / maxBarTotal.value) * 100 : 0
}

function barTimeLabel(bar: GraphBar): string {
  return new Date(bar.hourStart * 1000).toLocaleTimeString(locale.value, { hour: '2-digit', minute: '2-digit' })
}

/** The native `title` attribute — an accessible/no-JS fallback. The hover
 *  tooltip below (`.bar-tooltip`, with the per-reason split) is the intended
 *  display; a bare title was never meant to be it. */
function barTitle(bar: GraphBar): string {
  return t('pages.firewallPage.barTitle', { time: barTimeLabel(bar), n: bar.total })
}

// ── Live line ────────────────────────────────────────────────────────────

const lastBlock = computed(() => status.value?.last_block ?? null)
/** Everything after the IP address; the address itself is rendered
 *  separately so it can be monospace. */
const liveRestText = computed(() => {
  const b = lastBlock.value
  if (!b) return ''
  return t('pages.firewallPage.liveRest', {
    reason: blockReasonLabel(b, tr),
    time: relativeTimeLabel(b.timestamp * 1000, now.value, tr),
  })
})

// ── Layers ───────────────────────────────────────────────────────────────

const providers = computed(() => providerCount({
  abuseipdbKey: secretsSet.value['security.abuseipdb_key'] ? 'x' : '',
  crowdsecUrl: crowdsecUrl.value,
  crowdsecKey: secretsSet.value['security.crowdsec_key'] ? 'x' : '',
  getipintelEmail: secretsSet.value['security.getipintel_email'] ? 'x' : '',
}))

const levelLabel = computed(() => t(`pages.firewallPage.level.${levelForThreshold(threshold.value)}`))

const reputationState = computed(() => reputationLayer(
  master.value.value, providers.value, levelLabel.value,
  status.value ? status.value.cache_hit_rate : null, tr,
  status.value?.providers.map(p => p.state) ?? [],
))
const torState = computed(() => binaryLayer(master.value.value, status.value?.tor_enabled ?? false, status.value?.tor_list_len, hourlySums.value.tor, tr))
const vpnState = computed(() => binaryLayer(master.value.value, status.value?.vpn_enabled ?? false, status.value?.vpn_list_len, hourlySums.value.vpn, tr))
const geoState = computed(() => geoLayer(master.value.value, !!geoipPath.value, geoipBlocked.value, geoipAllowed.value, hourlySums.value.geo, tr))

interface LayerCell { id: string; nameKey: string; state: LayerState }
const layerCells = computed<LayerCell[]>(() => [
  { id: 'reputation', nameKey: 'pages.firewallPage.layerReputation', state: reputationState.value },
  { id: 'tor', nameKey: 'pages.firewallPage.layerTor', state: torState.value },
  { id: 'vpn', nameKey: 'pages.firewallPage.layerVpn', state: vpnState.value },
  { id: 'geo', nameKey: 'pages.firewallPage.layerGeo', state: geoState.value },
])

function layerValueText(state: LayerState): string {
  if (state.kind === 'not-configured') return t('pages.firewallPage.layerNotConfigured')
  if (state.kind === 'unavailable') return t('pages.firewallPage.layerNotBlocking')
  if (state.kind === 'off') return t('pages.firewallPage.layerOff')
  return state.label
    ? t('pages.firewallPage.layerBlockingWithLabel', { label: state.label })
    : t('pages.firewallPage.layerBlocking')
}
function layerSubText(state: LayerState): string {
  return state.sub ?? ''
}

// ── Status ────────────────────────────────────────────────────────────────
//
// Declared after the layers because it reads them: a live checker with the
// switch on is not proof that everything switched on is enforcing, and the
// status is where that gap has to surface. See `heroState`.

const layerStates = computed(() => layerCells.value.map(c => c.state))
const hero = computed(() => heroState(master.value.value, status.value?.enabled ?? false, layerStates.value))
const unavailableLayers = computed(() => unavailableLayerCount(layerStates.value))

/** The badge after the title appears only when the state is not the normal
 *  on-and-working one. */
const statusBadge = computed<{ variant: 'gray' | 'warning'; label: string } | null>(() => {
  if (hero.value === 'protected') return null
  if (hero.value === 'off') return { variant: 'gray', label: t('pages.firewallPage.statusOff') }
  if (hero.value === 'degraded') return { variant: 'warning', label: t('pages.firewallPage.statusPartlyWorking') }
  // Lists switched on that have not loaded are set up, but block nothing yet.
  if (unavailableLayers.value > 0) return { variant: 'warning', label: t('pages.firewallPage.statusNotWorking') }
  return { variant: 'warning', label: t('pages.firewallPage.statusNotSetUp') }
})
const statusSub = computed(() => {
  if (hero.value === 'protected') return t('pages.firewallPage.statusSubWorking')
  if (hero.value === 'off') return t('pages.firewallPage.statusSubOff', { n: manualTotal.value })
  if (hero.value === 'degraded') return t('pages.firewallPage.statusSubPartlyWorking', { n: unavailableLayers.value })
  // Two ways to reach "not working", and they call for opposite actions.
  // Nothing set up is the admin's move; lists that switched on but haven't
  // loaded is the server's, and telling them to go configure something
  // would send them hunting for a setting these lists don't have.
  return unavailableLayers.value > 0
    ? t('pages.firewallPage.statusSubListsUnavailable', { n: manualTotal.value })
    : t('pages.firewallPage.statusSubNotSetUp', { n: manualTotal.value })
})
</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('pages.firewallPage.loading')" />
  <ErrorBanner v-else-if="error" :message="error" @dismiss="error = ''" />

  <div v-else class="space-y-6">
    <ErrorBanner v-if="master.error.value" data-testid="fw-action-error" :message="master.error.value" @dismiss="master.error.value = ''" />

    <!-- Status panel -->
    <div class="status-card">
      <div class="ck-top">
        <div class="ck-state">
          <span class="ck-dot" :class="{ off: hero !== 'protected' }" />
          <div class="min-w-0">
            <div class="ck-title">
              <h3 class="ck-name" data-testid="fw-hero">{{ t('pages.firewallPage.masterTitle') }}</h3>
              <Badge v-if="statusBadge" :variant="statusBadge.variant" size="xs" data-testid="fw-hero-badge">{{ statusBadge.label }}</Badge>
            </div>
            <div class="ck-sub" data-testid="fw-hero-sub">{{ statusSub }}</div>
          </div>
        </div>
        <ToggleSwitch
          data-testid="fw-hero-switch"
          :model-value="master.value.value"
          :disabled="master.busy.value"
          :aria-label="t('pages.firewallPage.masterSwitchAriaLabel')"
          @update:model-value="master.commit($event)"
        />
      </div>

      <div class="ck-body">
        <div class="ck-graph-col">
          <div class="graph">
            <span v-for="bar in bars" :key="bar.hourStart" class="bar-wrap">
              <i
                data-testid="fw-graph-bar"
                :class="{ 'bar--empty': bar.total === 0 }"
                :style="{ height: barHeightPct(bar) + '%' }"
                :title="barTitle(bar)"
              />
              <span class="bar-tooltip" role="tooltip">
                <b>{{ barTimeLabel(bar) }}</b>
                <span>{{ t('pages.firewallPage.barTooltipTotal', { n: bar.total }) }}</span>
                <span class="bar-tooltip-split">
                  {{ t('pages.firewallPage.tickerTor') }} {{ bar.tor }},
                  {{ t('pages.firewallPage.tickerRep') }} {{ bar.reputation }},
                  {{ t('pages.firewallPage.tickerGeo') }} {{ bar.geo }},
                  {{ t('pages.firewallPage.tickerVpn') }} {{ bar.vpn }}
                </span>
              </span>
            </span>
          </div>
          <div class="graph-cap">
            <span>{{ t('pages.firewallPage.graphAxisStart') }}</span>
            <span>{{ t('pages.firewallPage.graphAxisMid') }}</span>
            <span>{{ t('pages.firewallPage.graphAxisNow') }}</span>
          </div>
        </div>
        <div class="ck-nums">
          <div class="big-num" data-testid="fw-total-24h">{{ hourlySums.total }}<small>{{ t('pages.firewallPage.blocked24h') }}</small></div>
          <div class="num-split">
            {{ t('pages.firewallPage.tickerTor') }} <b>{{ hourlySums.tor }}</b>,
            {{ t('pages.firewallPage.tickerRep') }} <b>{{ hourlySums.reputation }}</b>,
            {{ t('pages.firewallPage.tickerGeo') }} <b>{{ hourlySums.geo }}</b>,
            {{ t('pages.firewallPage.tickerVpn') }} <b>{{ hourlySums.vpn }}</b>
          </div>
        </div>
      </div>

      <div class="ck-live">
        <span v-if="lastBlock" class="live-dot" />
        <span class="live-line" :class="{ 'live-line--none': !lastBlock }" data-testid="fw-live-line">
          <template v-if="lastBlock"><span class="live-ip">{{ lastBlock.ip }}</span>{{ liveRestText }}</template>
          <template v-else>{{ t('pages.firewallPage.liveNone') }}</template>
        </span>
        <RouterLink to="/admin/logs" class="ck-live-link">
          {{ t('pages.firewallPage.openLogs') }}
          <span class="i-carbon-arrow-right" />
        </RouterLink>
      </div>
    </div>

    <!-- Layers -->
    <div>
      <div class="text-[11px] font-semibold text-admin-muted uppercase tracking-wide px-1 mb-1.5">
        {{ t('pages.firewallPage.layersTitle') }}
      </div>
      <div class="rounded-lg border border-admin-border bg-admin-surface overflow-hidden">
        <!-- Five cells side by side when they fit; on a phone they wrap into
             rows, and the 1px gap over the border colour draws the dividers
             in either arrangement. -->
        <div class="flex flex-wrap gap-px bg-admin-border">
          <RouterLink
            to="/admin/firewall/rules"
            data-testid="fw-layer-manual"
            class="layer-cell flex-[1_1_7.5rem] block px-3.5 py-2.5 no-underline text-admin-fg bg-admin-surface hover:bg-admin-bg transition-colors"
          >
            <div class="text-[10px] font-bold uppercase tracking-wide text-admin-muted">{{ t('pages.firewallPage.layerManual') }}</div>
            <div class="text-[13px] font-semibold text-admin-fg mt-0.5 tabular-nums">{{ t('pages.firewallPage.manualRulesCount', { n: manualTotal }) }}</div>
            <div class="text-[10px] text-admin-muted mt-0.5">{{ t('pages.firewallPage.manualAlwaysEnforced') }}</div>
          </RouterLink>
          <RouterLink
            v-for="cell in layerCells" :key="cell.id"
            to="/admin/firewall/automated"
            :data-testid="`fw-layer-${cell.id}`"
            class="layer-cell flex-[1_1_7.5rem] block px-3.5 py-2.5 no-underline text-admin-fg bg-admin-surface hover:bg-admin-bg transition-colors"
          >
            <div class="text-[10px] font-bold uppercase tracking-wide text-admin-muted">{{ t(cell.nameKey) }}</div>
            <div
              class="text-[13px] mt-0.5 tabular-nums"
              :class="cell.state.kind === 'blocking' ? 'font-semibold text-admin-fg' : 'font-medium text-admin-muted'"
            >{{ layerValueText(cell.state) }}</div>
            <div class="text-[10px] text-admin-muted mt-0.5 tabular-nums">{{ layerSubText(cell.state) || ' ' }}</div>
          </RouterLink>
        </div>
      </div>
    </div>

    <DataSourcesLine :secrets-set="secretsSet" :crowdsec-url="crowdsecUrl" :providers="status?.providers" />
  </div>
</template>

<style scoped>
/* The layer card clips what overflows it, so the focus ring is drawn inside each cell. */
.layer-cell:focus-visible { outline: 2px solid var(--admin-focus-ring, var(--admin-accent)); outline-offset: -2px; }

/* ── Status panel — the admin surface, border and text colours like every
   other card. Numbers are sans with tabular figures; only the IP address in
   the last-block row is monospace. */
.status-card {
  background: var(--admin-surface);
  color: var(--admin-fg);
  border: 1px solid var(--admin-border);
  border-radius: 8px;
}
.ck-top {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 16px;
}
.ck-state {
  display: flex;
  align-items: center;
  gap: 10px;
  flex: 1;
  min-width: 0;
}
.ck-dot {
  width: 9px;
  height: 9px;
  border-radius: 50%;
  flex-shrink: 0;
  background: var(--admin-success);
}
.ck-dot.off {
  background: var(--admin-muted);
}
.ck-title {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}
.ck-name {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  color: var(--admin-fg);
}
.ck-sub {
  font-size: 13px;
  color: var(--admin-muted);
  margin-top: 2px;
}
.ck-body {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  gap: 14px 18px;
  padding: 16px;
  border-top: 1px solid var(--admin-border);
}
/* The graph keeps at least 15rem beside the 24h totals; on a narrower
   panel the totals move under it instead of squeezing the hour axis. */
.ck-graph-col {
  flex: 1 1 15rem;
  min-width: 0;
}
.graph {
  display: flex;
  align-items: flex-end;
  gap: 3px;
  height: 64px;
}
/* Each hour takes an equal share of the graph width, so the bars span the
   whole -24h to now axis under them at any panel width. */
.bar-wrap {
  position: relative;
  display: flex;
  align-items: flex-end;
  height: 100%;
  flex: 1 1 0;
  min-width: 0;
}
.graph i {
  display: block;
  width: 100%;
  background: var(--admin-danger);
  border-radius: 2px 2px 0 0;
}
/* An hour with no blocks draws only a 2px baseline in the border colour:
   red is for hours that blocked someone. */
.graph i.bar--empty {
  background: transparent;
  border-top: 2px solid var(--admin-border);
  border-radius: 0;
}
/* The danger token is too dark against the dark admin surface, so the bars
   take a lighter mix of it there. */
[data-admin-theme="dark"] .graph i {
  background: color-mix(in srgb, var(--admin-danger) 70%, white);
}
[data-admin-theme="dark"] .graph i.bar--empty {
  background: transparent;
}
/* Per-bar hover tooltip (hour + total + per-reason split); the bar's own
   `:title` attribute is only the fallback. Pure CSS hover reveal, no JS
   state — hover is a desktop-mouse enhancement, the title attribute still
   covers touch/no-hover contexts. */
.bar-tooltip {
  position: absolute;
  bottom: calc(100% + 6px);
  left: 50%;
  transform: translateX(-50%);
  display: flex;
  flex-direction: column;
  gap: 2px;
  background: var(--admin-surface);
  color: var(--admin-fg);
  border: 1px solid var(--admin-border);
  border-radius: 6px;
  padding: 6px 8px;
  font-size: 12px;
  line-height: 1.4;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
  opacity: 0;
  pointer-events: none;
  transition: opacity 0.1s ease;
  z-index: 5;
}
.bar-wrap:hover .bar-tooltip {
  opacity: 1;
}
.bar-tooltip b {
  font-weight: 600;
}
.bar-tooltip-split {
  color: var(--admin-muted);
}
.graph-cap {
  font-size: 11px;
  color: var(--admin-muted);
  margin-top: 5px;
  display: flex;
  justify-content: space-between;
}
.ck-nums {
  margin-left: auto;
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.big-num {
  font-size: 30px;
  font-weight: 600;
  line-height: 1;
  color: var(--admin-fg);
}
.big-num small {
  font-size: 12px;
  font-weight: 500;
  color: var(--admin-muted);
  margin-left: 6px;
}
.num-split {
  font-size: 12px;
  color: var(--admin-muted);
  margin-top: 6px;
}
.num-split b {
  color: var(--admin-fg);
  font-weight: 600;
}
.ck-live {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 12px 16px;
  border-top: 1px solid var(--admin-border);
}
.live-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex-shrink: 0;
  background: var(--admin-danger);
}
.live-line {
  font-size: 13px;
  color: var(--admin-fg);
  font-variant-numeric: tabular-nums;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  flex: 1;
}
.live-line--none {
  color: var(--admin-muted);
}
.live-ip {
  font-family: ui-monospace, 'SF Mono', Menlo, monospace;
}
.ck-live-link {
  margin-left: auto;
  color: var(--admin-accent);
  text-decoration: none;
  font-weight: 600;
  cursor: pointer;
  font-size: 13px;
  white-space: nowrap;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  flex-shrink: 0;
}
</style>
