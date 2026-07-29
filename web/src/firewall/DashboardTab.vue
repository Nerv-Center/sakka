<script setup lang="ts">
/**
 * Firewall / Dashboard — the cockpit telemetry instrument + per-layer
 * status. Read-only monitoring except for the master "Automated blocking"
 * switch, which lives here (per the design) and instantly PATCHes
 * `security.ip_reputation_enabled` — the same setting the Automated tab's
 * own master row reads/writes, so the two stay in sync without any shared
 * component (both just read/write the one key).
 *
 * All state-machine logic (hero state, per-layer blocking/off/not-configured,
 * the 24h graph, relative time, block-reason phrasing) lives in
 * firewallState.ts as pure, independently-tested functions — this component
 * only wires API data into them and renders the result.
 */
import { ref, computed, onMounted, onUnmounted } from 'vue'
import { useI18n } from 'vue-i18n'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import {
  getFirewallStatus, getSettings, getInstanceSettings,
  listAllowlist, listBlocklist, patchInstanceSettings,
} from '@/api/client'
import type { FirewallStatus, ProviderState } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'
import type { TranslateFn } from '@/logs/adapters'
import {
  heroState, unavailableLayerCount, reputationLayer, geoLayer, binaryLayer, providerCount,
  levelForThreshold, sumHourly, graphBars, relativeTimeLabel,
  blockReasonLabel, parseCsv,
} from './firewallState'
import type { LayerState, GraphBar } from './firewallState'

const { t } = useI18n()
// Narrows vue-i18n's `t` to the plain shape the pure firewallState.ts
// functions accept — same threading pattern as LogsPage.vue's `tr` for
// logs/adapters.ts.
const tr: TranslateFn = (key, named) => (named ? t(key, named) : t(key))

// ── Load ──────────────────────────────────────────────────────────────────

const error = ref('')
const status = ref<FirewallStatus | null>(null)
const masterOn = ref(false)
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
  masterOn.value = rs['security.ip_reputation_enabled'] === 'true'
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

const togglingMaster = ref(false)
const toggleError = ref('')

async function toggleMaster(next: boolean) {
  if (togglingMaster.value) return
  togglingMaster.value = true
  toggleError.value = ''

  // Optimistic mutation — the switch, hero, and layer cells (all derived
  // from masterOn via computed()) move immediately; hero/layer-state
  // reactivity does the rest. Same idiom as NavigatorPanel.vue's
  // applyReparent: mutate before the await, revert on failure.
  const previous = masterOn.value
  masterOn.value = next

  try {
    await patchInstanceSettings({ 'security.ip_reputation_enabled': next })
    await refreshStatus()
  } catch (e: unknown) {
    // Revert.
    masterOn.value = previous
    toggleError.value = toErrorMessage(e, 'Failed to update automated blocking')
  } finally {
    togglingMaster.value = false
  }
}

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
  return new Date(bar.hourStart * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
}

/** The native `title` attribute — an accessible/no-JS fallback. The hover
 *  tooltip below (`.bar-tooltip`, with the per-reason split) is the actual
 *  target per the design-audit; a bare title was never meant to be it. */
function barTitle(bar: GraphBar): string {
  return t('pages.firewallPage.barTitle', { time: barTimeLabel(bar), n: bar.total })
}

// ── Live line ────────────────────────────────────────────────────────────

const liveLineText = computed(() => {
  const b = status.value?.last_block
  if (!b) return t('pages.firewallPage.liveNone')
  return t('pages.firewallPage.liveLine', {
    ip: b.ip,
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

/// What each configured provider is actually doing right now, keyed by the
/// engine's stable provider name. Empty until status loads — which
/// `reputationLayer` reads as "no live information", not "nothing answering".
const providerStates = computed(() => {
  const m = new Map<string, ProviderState>()
  for (const p of status.value?.providers ?? []) m.set(p.name, p.state)
  return m
})

const reputationState = computed(() => reputationLayer(
  masterOn.value, providers.value, levelLabel.value,
  status.value ? status.value.cache_hit_rate : null, tr,
  status.value?.providers.map(p => p.state) ?? [],
))
const torState = computed(() => binaryLayer(masterOn.value, status.value?.tor_enabled ?? false, status.value?.tor_list_len, hourlySums.value.tor, tr))
const vpnState = computed(() => binaryLayer(masterOn.value, status.value?.vpn_enabled ?? false, status.value?.vpn_list_len, hourlySums.value.vpn, tr))
const geoState = computed(() => geoLayer(masterOn.value, !!geoipPath.value, geoipBlocked.value, geoipAllowed.value, hourlySums.value.geo, tr))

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

// ── Hero ──────────────────────────────────────────────────────────────────
//
// Declared after the layers because it reads them: a live checker with the
// switch on is not proof that everything switched on is enforcing, and the
// hero is where that gap has to surface. See `heroState`.

const layerStates = computed(() => layerCells.value.map(c => c.state))
const hero = computed(() => heroState(masterOn.value, status.value?.enabled ?? false, layerStates.value))
const unavailableLayers = computed(() => unavailableLayerCount(layerStates.value))

const heroTitle = computed(() => {
  if (hero.value === 'protected') return t('pages.firewallPage.hero.protected')
  if (hero.value === 'off') return t('pages.firewallPage.hero.off')
  if (hero.value === 'degraded') return t('pages.firewallPage.hero.degraded')
  return t('pages.firewallPage.hero.notProtecting')
})
// DEGRADED shares NOT PROTECTING's warning colour deliberately. The two are
// the same kind of news — something you switched on isn't doing its job —
// and the words already tell them apart, in caps, right next to the light.
// A third hue would make colour carry a distinction the label carries
// better, which is the drift the indicator rules exist to prevent.
const heroNameClass = computed(() => ({
  'ck-name--off': hero.value === 'off',
  'ck-name--not-protecting': hero.value === 'not-protecting' || hero.value === 'degraded',
}))
const heroSub = computed(() => {
  if (hero.value === 'protected') return t('pages.firewallPage.heroSubProtected')
  if (hero.value === 'off') return t('pages.firewallPage.heroSubOff', { n: manualTotal.value })
  if (hero.value === 'degraded') return t('pages.firewallPage.heroSubDegraded', { n: unavailableLayers.value })
  // Two ways to reach NOT PROTECTING, and they call for opposite actions.
  // Nothing set up is the admin's move; lists that switched on but haven't
  // loaded is the server's, and telling them to go configure something
  // would send them hunting for a setting these lists don't have.
  return unavailableLayers.value > 0
    ? t('pages.firewallPage.heroSubListsUnavailable', { n: manualTotal.value })
    : t('pages.firewallPage.heroSubNotProtecting', { n: manualTotal.value })
})

// ── Data sources footnote ───────────────────────────────────────────────

/**
 * Configured is not the same as answering, and this line is where the
 * difference belongs: the layer cell above says whether the reputation
 * layer is enforcing at all, while this names which provider is holding
 * back and why. "Call allowance spent" and "Paused" call for different
 * responses from an admin — a bigger plan versus a look at the logs — so
 * they must not both read as "Connected".
 *
 * An unknown live state (status not loaded yet, or no checker built) falls
 * back to "Connected", exactly as this read before there was any live
 * state to consult.
 */
function sourceStatus(configured: boolean, provider: string): string {
  if (!configured) return t('pages.firewallPage.notConfigured')
  switch (providerStates.value.get(provider)) {
    case 'quota-spent': return t('pages.firewallPage.quotaSpent')
    case 'paused': return t('pages.firewallPage.providerPaused')
    default: return t('pages.firewallPage.connected')
  }
}

const abuseStatus = computed(() =>
  sourceStatus(!!secretsSet.value['security.abuseipdb_key'], 'abuseipdb'))
const crowdsecStatus = computed(() =>
  sourceStatus(crowdsecUrl.value !== '' && (secretsSet.value['security.crowdsec_key'] ?? false), 'crowdsec'))
const getipintelStatus = computed(() =>
  sourceStatus(!!secretsSet.value['security.getipintel_email'], 'getipintel'))
</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('pages.firewallPage.loading')" />
  <ErrorBanner v-else-if="error" :message="error" @dismiss="error = ''" />

  <div v-else class="space-y-6">
    <ErrorBanner v-if="toggleError" data-testid="fw-action-error" :message="toggleError" @dismiss="toggleError = ''" />

    <!-- Cockpit -->
    <div class="cockpit-card">
      <div class="cockpit">
        <div class="ck-top">
          <div class="ck-state">
            <span class="ck-dot" :class="{ off: hero !== 'protected' }" />
            <div>
              <div class="ck-name" :class="heroNameClass" data-testid="fw-hero">{{ heroTitle }}</div>
              <div class="ck-sub" data-testid="fw-hero-sub">{{ heroSub }}</div>
            </div>
          </div>
          <ToggleSwitch
            data-testid="fw-hero-switch"
            color="emerald"
            :model-value="masterOn"
            :disabled="togglingMaster"
            :aria-label="t('pages.firewallPage.masterSwitchAriaLabel')"
            @update:model-value="toggleMaster"
          />
        </div>

        <div class="ck-body">
          <div class="ck-graph-col">
            <div class="graph">
              <span v-for="bar in bars" :key="bar.hourStart" class="bar-wrap">
                <i
                  data-testid="fw-graph-bar"
                  :style="{ height: barHeightPct(bar) + '%' }"
                  :title="barTitle(bar)"
                />
                <span class="bar-tooltip" role="tooltip">
                  <b>{{ barTimeLabel(bar) }}</b>
                  <span>{{ t('pages.firewallPage.barTooltipTotal', { n: bar.total }) }}</span>
                  <span class="bar-tooltip-split">
                    {{ t('pages.firewallPage.tickerTor') }} {{ bar.tor }} ·
                    {{ t('pages.firewallPage.tickerRep') }} {{ bar.reputation }} ·
                    {{ t('pages.firewallPage.tickerGeo') }} {{ bar.geo }} ·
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
              {{ t('pages.firewallPage.tickerTor') }} <b>{{ hourlySums.tor }}</b> ·
              {{ t('pages.firewallPage.tickerRep') }} <b>{{ hourlySums.reputation }}</b> ·
              {{ t('pages.firewallPage.tickerGeo') }} <b>{{ hourlySums.geo }}</b> ·
              {{ t('pages.firewallPage.tickerVpn') }} <b>{{ hourlySums.vpn }}</b>
            </div>
          </div>
        </div>

        <div class="ck-live">
          <span v-if="status?.last_block" class="pulse" />
          <span class="live-line" data-testid="fw-live-line">{{ liveLineText }}</span>
          <RouterLink to="/admin/logs" class="ck-live-link">
            {{ t('pages.firewallPage.openLogs') }}
            <span class="i-carbon-arrow-right" />
          </RouterLink>
        </div>

        <div class="ck-foot">{{ t('pages.firewallPage.footEnforced') }}</div>
      </div>
    </div>

    <!-- Layers -->
    <div>
      <div class="text-[11px] font-semibold text-admin-muted uppercase tracking-wide px-1 mb-1.5">
        {{ t('pages.firewallPage.layersTitle') }}
      </div>
      <div class="rounded-lg border border-admin-border bg-admin-surface overflow-hidden">
        <div class="grid grid-cols-5 divide-x divide-admin-border">
          <RouterLink
            to="/admin/firewall/rules"
            data-testid="fw-layer-manual"
            class="block px-3.5 py-2.5 no-underline text-admin-fg hover:bg-admin-bg transition-colors"
          >
            <div class="text-[10px] font-bold uppercase tracking-wide text-admin-muted">{{ t('pages.firewallPage.layerManual') }}</div>
            <div class="text-[13px] font-semibold text-admin-fg mt-0.5 tabular-nums">{{ t('pages.firewallPage.manualRulesCount', { n: manualTotal }) }}</div>
            <div class="text-[10px] text-admin-muted mt-0.5">{{ t('pages.firewallPage.manualAlwaysEnforced') }}</div>
          </RouterLink>
          <RouterLink
            v-for="cell in layerCells" :key="cell.id"
            to="/admin/firewall/automated"
            :data-testid="`fw-layer-${cell.id}`"
            class="block px-3.5 py-2.5 no-underline text-admin-fg hover:bg-admin-bg transition-colors"
          >
            <div class="text-[10px] font-bold uppercase tracking-wide text-admin-muted">{{ t(cell.nameKey) }}</div>
            <div
              class="text-[13px] mt-0.5 tabular-nums"
              :class="cell.state.kind === 'blocking' ? 'font-semibold text-admin-fg' : 'font-medium text-admin-muted'"
            >{{ layerValueText(cell.state) }}</div>
            <div class="text-[10px] text-admin-muted mt-0.5 tabular-nums">{{ layerSubText(cell.state) || ' ' }}</div>
          </RouterLink>
        </div>
      </div>
    </div>

    <!-- Data sources -->
    <p class="text-xs text-admin-muted leading-relaxed px-1" data-testid="fw-sources">
      {{ t('pages.firewallPage.dataSources', { abuseipdb: abuseStatus, crowdsec: crowdsecStatus, getipintel: getipintelStatus }) }}
      {{ t('pages.firewallPage.dataSourcesLinkPrefix') }}
      <RouterLink to="/admin/settings/integrations" class="text-admin-accent hover:underline">{{ t('pages.firewallPage.settingsIntegrationsLink') }}</RouterLink>
    </p>
  </div>
</template>

<style scoped>
/* ── Cockpit — a fixed-dark instrument surface in BOTH admin themes (light
   and dark admin chrome): reads as an always-on instrument panel, not
   themed page chrome — the mockup (mockups/firewall-redesign.html) keeps it
   dark in every state shown. Every colour below is a named --fw-* token
   (web/src/styles/admin-tokens.css), not an inline literal — the cockpit
   surface and its data hue are used by several elements here and earn real
   tokens rather than a theme-token-allow escape hatch. */
.cockpit-card {
  background: var(--fw-cockpit-bg);
  color: var(--fw-cockpit-fg);
  border-radius: 11px;
  overflow: hidden;
}
.cockpit {
  padding: 16px;
}
.ck-top {
  display: flex;
  align-items: center;
  gap: 12px;
}
.ck-state {
  display: flex;
  align-items: center;
  gap: 9px;
  flex: 1;
  min-width: 0;
}
.ck-dot {
  width: 9px;
  height: 9px;
  border-radius: 50%;
  flex-shrink: 0;
  background: var(--fw-status-on);
  box-shadow: 0 0 0 3px var(--fw-status-on-ring);
}
.ck-dot.off {
  background: var(--fw-cockpit-muted);
  box-shadow: 0 0 0 3px var(--fw-status-off-ring);
}
.ck-name {
  font-size: 0.8rem;
  font-weight: 700;
  letter-spacing: 0.1em;
  text-transform: uppercase;
}
.ck-name--off {
  color: var(--fw-cockpit-dim);
}
.ck-name--not-protecting {
  color: var(--fw-cockpit-warning);
}
.ck-sub {
  font-size: 0.68rem;
  color: var(--fw-cockpit-muted);
  margin-top: 1px;
}
.ck-body {
  display: grid;
  grid-template-columns: 1fr auto;
  gap: 18px;
  align-items: end;
  margin-top: 14px;
  padding-top: 13px;
  border-top: 0.5px solid var(--fw-cockpit-border);
}
.ck-graph-col {
  min-width: 0;
}
.graph {
  display: flex;
  align-items: flex-end;
  gap: 3px;
  height: 64px;
}
.bar-wrap {
  position: relative;
  display: flex;
  align-items: flex-end;
  height: 100%;
  flex-shrink: 0;
}
.graph i {
  display: block;
  width: 8px;
  flex-shrink: 0;
  background: var(--fw-data-red-soft);
  border-top: 2px solid var(--fw-data-red);
  border-radius: 2px 2px 0 0;
}
/* Per-bar hover tooltip — the target per the design-audit (hour + total +
   per-reason split); the bar's own `:title` attribute is only the fallback.
   Pure CSS hover reveal, no JS state — hover is a desktop-mouse enhancement,
   the title attribute still covers touch/no-hover contexts. */
.bar-tooltip {
  position: absolute;
  bottom: calc(100% + 6px);
  left: 50%;
  transform: translateX(-50%);
  display: flex;
  flex-direction: column;
  gap: 2px;
  background: var(--fw-cockpit-bg-inset);
  border: 0.5px solid var(--fw-cockpit-border);
  border-radius: 6px;
  padding: 6px 8px;
  font-size: 0.62rem;
  line-height: 1.4;
  white-space: nowrap;
  opacity: 0;
  pointer-events: none;
  transition: opacity 0.1s ease;
  z-index: 5;
}
.bar-wrap:hover .bar-tooltip {
  opacity: 1;
}
.bar-tooltip b {
  font-family: ui-monospace, 'SF Mono', Menlo, monospace;
  color: var(--fw-cockpit-fg-emphasis);
}
.bar-tooltip-split {
  font-family: ui-monospace, 'SF Mono', Menlo, monospace;
  color: var(--fw-cockpit-subtle);
}
.graph-cap {
  font-size: 0.6rem;
  color: var(--fw-cockpit-faint);
  margin-top: 5px;
  display: flex;
  justify-content: space-between;
  letter-spacing: 0.05em;
}
.ck-nums {
  text-align: right;
}
.big-num {
  font-family: ui-monospace, 'SF Mono', Menlo, monospace;
  font-size: 1.9rem;
  font-weight: 700;
  line-height: 1;
  color: var(--fw-cockpit-fg-emphasis);
  white-space: nowrap;
}
.big-num small {
  font-size: 0.62rem;
  font-weight: 600;
  color: var(--fw-cockpit-muted);
  letter-spacing: 0.06em;
  text-transform: uppercase;
  margin-left: 5px;
}
.num-split {
  font-family: ui-monospace, 'SF Mono', Menlo, monospace;
  font-size: 0.66rem;
  color: var(--fw-cockpit-subtle);
  margin-top: 6px;
  white-space: nowrap;
}
.num-split b {
  color: var(--fw-cockpit-subtle-strong);
  font-weight: 700;
}
.ck-live {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 12px;
  padding: 7px 10px;
  background: var(--fw-cockpit-bg-inset);
  border-radius: 8px;
  box-shadow: inset 0 0 0 0.5px var(--fw-cockpit-inset-ring);
}
.pulse {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex-shrink: 0;
  background: var(--fw-data-red);
  /* html[data-reduce-motion="true"] (base.css, driven by the Accessibility
     setting — 'auto' follows the OS prefers-reduced-motion) zeroes this
     animation's duration/iteration globally; no local media query needed. */
  animation: fw-pulse-fade 1.6s ease-in-out infinite;
}
@keyframes fw-pulse-fade {
  0%, 100% { opacity: 1; }
  50% { opacity: 0.35; }
}
.live-line {
  font-family: ui-monospace, 'SF Mono', Menlo, monospace;
  font-size: 0.7rem;
  color: var(--fw-cockpit-dim);
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  flex: 1;
}
.ck-live-link {
  margin-left: auto;
  color: var(--fw-cockpit-link);
  text-decoration: none;
  font-weight: 600;
  cursor: pointer;
  font-size: 0.66rem;
  letter-spacing: 0.05em;
  white-space: nowrap;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  flex-shrink: 0;
}
.ck-foot {
  font-size: 0.64rem;
  color: var(--fw-cockpit-faint);
  margin-top: 10px;
}
</style>
