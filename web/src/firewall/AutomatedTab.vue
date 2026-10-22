<script setup lang="ts">
/**
 * Firewall / Automated — the data-driven layer's configuration: the master
 * switch (the SAME setting as the Dashboard hero's kill switch — see
 * DashboardTab.vue's own doc comment on why the two stay in sync without a
 * shared component), the reputation blocking level, and the Tor/VPN/
 * Countries block-categories group. Every control commits through
 * useSettingCommit, which owns optimistic updates, per-control busy guards,
 * rollback, and errors. No SaveFooter — everything commits on interaction.
 *
 * This tab deliberately does NOT share a load composable with
 * DashboardTab.vue. It reads a strict subset of the same runtime settings
 * (skipping FirewallStatus and the allow/blocklist totals, which only the
 * Dashboard's cockpit and layer grid need) via its own `loadAll` — a direct,
 * smaller analog of DashboardTab's own load function, not a shared
 * abstraction. See the task report for the reasoning.
 */
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import CountriesSheet from './CountriesSheet.vue'
import { getSettings, getInstanceSettings, patchInstanceSettings } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useSettingCommit } from '@/composables/useSettingCommit'
import { INSTANCE_SCOPE } from '@/settings/scope'
import { LEVEL_PRESETS, levelForThreshold, providerCount, parseCsv } from './firewallState'

const { t } = useI18n()

const master = useSettingCommit<boolean>({
  scope: INSTANCE_SCOPE,
  key: 'security.ip_reputation_enabled',
  initial: false,
  mode: 'atomic',
  fallbackError: t('pages.firewallPage.actionErrorMaster'),
})
const threshold = useSettingCommit<number>({
  scope: INSTANCE_SCOPE,
  key: 'security.ip_reputation_threshold',
  initial: 80,
  mode: 'atomic',
  fallbackError: t('pages.firewallPage.actionErrorLevel'),
})
const blockTor = useSettingCommit<boolean>({
  scope: INSTANCE_SCOPE,
  key: 'security.block_tor',
  initial: false,
  mode: 'atomic',
  fallbackError: t('pages.firewallPage.actionErrorTor'),
})
const blockVpn = useSettingCommit<boolean>({
  scope: INSTANCE_SCOPE,
  key: 'security.block_vpn',
  initial: false,
  mode: 'atomic',
  fallbackError: t('pages.firewallPage.actionErrorVpn'),
})
const blockedCountries = useSettingCommit<string[]>({
  scope: INSTANCE_SCOPE,
  key: 'geoip.blocked_countries',
  initial: [],
  mode: 'atomic',
  fallbackError: t('pages.firewallPage.actionErrorBlockedCountries'),
  commitFn: async next => { await patchInstanceSettings({ 'geoip.blocked_countries': next.join(',') }) },
})
const allowedCountries = useSettingCommit<string[]>({
  scope: INSTANCE_SCOPE,
  key: 'geoip.allowed_countries',
  initial: [],
  mode: 'atomic',
  fallbackError: t('pages.firewallPage.actionErrorAllowedCountries'),
  commitFn: async next => { await patchInstanceSettings({ 'geoip.allowed_countries': next.join(',') }) },
})

// ── Load ──────────────────────────────────────────────────────────────────

const error = ref('')
const crowdsecUrl = ref('')
const geoipPath = ref('')
const secretsSet = ref<Record<string, boolean>>({})

async function loadAll() {
  const [settings, instance] = await Promise.all([getSettings(), getInstanceSettings()])
  const rs = settings.runtime_settings ?? {}
  const loadedMaster = rs['security.ip_reputation_enabled'] === 'true'
  master.value.value = loadedMaster
  master.stored.value = loadedMaster
  const loadedThreshold = parseInt(rs['security.ip_reputation_threshold'] ?? '80', 10)
  threshold.value.value = loadedThreshold
  threshold.stored.value = loadedThreshold
  crowdsecUrl.value = rs['security.crowdsec_url'] ?? ''
  const loadedTor = rs['security.block_tor'] === 'true'
  blockTor.value.value = loadedTor
  blockTor.stored.value = loadedTor
  const loadedVpn = rs['security.block_vpn'] === 'true'
  blockVpn.value.value = loadedVpn
  blockVpn.stored.value = loadedVpn
  geoipPath.value = rs['geoip.mmdb_path'] ?? ''
  const loadedBlocked = parseCsv(rs['geoip.blocked_countries'] ?? '')
  blockedCountries.value.value = loadedBlocked
  blockedCountries.stored.value = loadedBlocked
  const loadedAllowed = parseCsv(rs['geoip.allowed_countries'] ?? '')
  allowedCountries.value.value = loadedAllowed
  allowedCountries.stored.value = loadedAllowed
  secretsSet.value = instance.secrets_set ?? {}
}

const { loading } = usePageLoad(loadAll, error)

const providers = computed(() => providerCount({
  abuseipdbKey: secretsSet.value['security.abuseipdb_key'] ? 'x' : '',
  crowdsecUrl: crowdsecUrl.value,
  crowdsecKey: secretsSet.value['security.crowdsec_key'] ? 'x' : '',
  getipintelEmail: secretsSet.value['security.getipintel_email'] ? 'x' : '',
}))
const hasProviders = computed(() => providers.value > 0)

// ── Action error — shared by every control on this tab. Hidden here (and
// shown instead inside CountriesSheet) while that sheet is open: BaseModal's
// fixed full-viewport overlay would otherwise cover this banner, making a
// PATCH failure invisible until the sheet closes. ─────────────────────────

const commits = [master, threshold, blockTor, blockVpn, blockedCountries, allowedCountries]
const actionError = computed(() => commits.map(commit => commit.error.value).find(Boolean) ?? '')
function dismissActionError() {
  for (const commit of commits) commit.error.value = ''
}

// ── Master switch ────────────────────────────────────────────────────────

// ── Reputation level ─────────────────────────────────────────────────────

const LEVEL_HINTS: Record<'relaxed' | 'standard' | 'strict' | 'custom', string> = {
  relaxed: 'pages.firewallPage.levelRelaxedHint',
  standard: 'pages.firewallPage.levelStandardHint',
  strict: 'pages.firewallPage.levelStrictHint',
  custom: 'pages.firewallPage.levelCustomHint',
}

/**
 * True only while the user has explicitly clicked the Custom radio without
 * yet having committed a value that differs from every preset. Needed
 * because `selectedLevel` is otherwise a pure function of the stored
 * threshold: if the threshold already equals a preset (e.g. Standard's 80),
 * clicking Custom wouldn't visibly select anything on its own
 * (`levelForThreshold(80)` still resolves to 'standard'). Cleared the
 * moment a preset is picked explicitly; once the stepper commits a value
 * that no longer matches a preset, `levelForThreshold` alone agrees it's
 * custom, so this flag going stale is harmless either way.
 */
const explicitCustom = ref(false)

const selectedLevel = computed(() => (explicitCustom.value ? 'custom' : levelForThreshold(threshold.value.value)))

function selectPreset(presetThreshold: number) {
  explicitCustom.value = false
  void threshold.commit(presetThreshold)
}

function selectCustom() {
  // Only reveals the stepper — the stored threshold hasn't changed yet, so
  // there is nothing to PATCH until the stepper itself reports a value.
  explicitCustom.value = true
}

function onCustomThresholdInput(next: number | null) {
  if (next === null) return // unreachable with show-reset disabled below
  void threshold.commit(next)
}

// ── Tor / VPN ─────────────────────────────────────────────────────────────

// ── Countries ─────────────────────────────────────────────────────────────

const geoipBlocked = blockedCountries.value
const geoipAllowed = allowedCountries.value

const countriesSummary = computed(() => {
  if (!geoipPath.value) return t('pages.firewallPage.countriesNotConfigured')
  if (geoipBlocked.value.length > 0) {
    return t('pages.firewallPage.countriesBlockedSummary', { list: geoipBlocked.value.join(', ') })
  }
  if (geoipAllowed.value.length > 0) {
    return t('pages.firewallPage.countriesAllowedSummary', { list: geoipAllowed.value.join(', ') })
  }
  return t('pages.firewallPage.layerOff')
})

const countriesSheetOpen = ref(false)
function openCountriesSheet() {
  if (!geoipPath.value) return // no MMDB configured — the row is a settings link instead, see template
  countriesSheetOpen.value = true
}
function closeCountriesSheet() {
  countriesSheetOpen.value = false
}

function commitBlockedCountries(next: string[]) {
  void blockedCountries.commit(next)
}

function commitAllowedCountries(next: string[]) {
  void allowedCountries.commit(next)
}
</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('pages.firewallPage.loading')" />
  <ErrorBanner v-else-if="error" :message="error" @dismiss="error = ''" />

  <div v-else class="automated-tab">
    <ErrorBanner
      v-if="actionError && !countriesSheetOpen"
      data-testid="fw-action-error"
      :message="actionError"
      @dismiss="dismissActionError"
    />

    <!-- Master row — always interactive, even while the groups below dim. -->
    <div class="group">
      <div class="row">
        <div class="r-main">
          <div class="r-title">{{ t('pages.firewallPage.masterTitle') }}</div>
          <div class="r-hint">{{ t('pages.firewallPage.masterSwitchHint') }}</div>
        </div>
        <ToggleSwitch
          data-testid="fw-master-switch"
          :model-value="master.value.value"
          :disabled="master.busy.value"
          :aria-label="t('pages.firewallPage.masterSwitchAriaLabel')"
          @update:model-value="master.commit($event)"
        />
      </div>
    </div>

    <!-- Reputation blocking level -->
    <div
      class="level-section" data-testid="fw-level-group"
      :class="{ 'opacity-50 pointer-events-none': !master.value.value }"
    >
      <div class="group-label">{{ t('pages.firewallPage.levelGroupLabel') }}</div>

      <template v-if="hasProviders">
        <div class="group" role="radiogroup" :aria-label="t('pages.firewallPage.levelGroupLabel')">
          <div v-for="preset in LEVEL_PRESETS" :key="preset.key" class="row level-row">
            <label class="level-row-select">
              <input
                type="radio"
                name="fw-level"
                class="sr-only-radio"
                :data-testid="`fw-level-${preset.key}`"
                :checked="selectedLevel === preset.key"
                :disabled="threshold.busy.value"
                @change="selectPreset(preset.threshold)"
              >
              <span class="radio-dot" aria-hidden="true" />
              <div class="r-main">
                <div class="r-title">{{ t(`pages.firewallPage.level.${preset.key}`) }}</div>
                <div class="r-hint">{{ t(LEVEL_HINTS[preset.key]) }}</div>
              </div>
            </label>
            <span class="r-value mono">{{ t('pages.firewallPage.levelScoreValue', { n: preset.threshold }) }}</span>
          </div>

          <div class="row level-row">
            <label class="level-row-select">
              <input
                type="radio"
                name="fw-level"
                class="sr-only-radio"
                data-testid="fw-level-custom"
                :checked="selectedLevel === 'custom'"
                :disabled="threshold.busy.value"
                @change="selectCustom"
              >
              <span class="radio-dot" aria-hidden="true" />
              <div class="r-main">
                <div class="r-title">{{ t('pages.firewallPage.level.custom') }}</div>
                <div class="r-hint">{{ t(LEVEL_HINTS.custom) }}</div>
              </div>
            </label>
            <NumberStepper
              v-if="selectedLevel === 'custom'"
              data-testid="fw-custom-threshold"
              :model-value="threshold.value.value"
              :min="0"
              :max="100"
              :show-reset="false"
              :disabled="threshold.busy.value"
              @update:model-value="onCustomThresholdInput"
            />
            <span v-else class="r-value mono">{{ t('pages.firewallPage.levelScoreValuePlaceholder') }}</span>
          </div>
        </div>
        <div class="group-foot">{{ t('pages.firewallPage.levelGroupFoot') }}</div>
      </template>

      <div v-else class="setup-hint" data-testid="fw-level-hint">
        <span>{{ t('pages.firewallPage.levelSetupHintPrefix') }}</span>
        <RouterLink to="/admin/settings/integrations">{{ t('pages.firewallPage.levelSetupHintLink') }}</RouterLink>
      </div>
    </div>

    <!-- Block categories -->
    <div
      class="categories-section" data-testid="fw-categories-group"
      :class="{ 'opacity-50 pointer-events-none': !master.value.value }"
    >
      <div class="group-label">{{ t('pages.firewallPage.categoriesGroupLabel') }}</div>
      <div class="group">
        <div class="row">
          <div class="r-main">
            <div class="r-title">{{ t('pages.firewallPage.torTitle') }}</div>
            <div class="r-hint">{{ t('pages.firewallPage.torHint') }}</div>
          </div>
          <ToggleSwitch
            data-testid="fw-tor-toggle"
            :model-value="blockTor.value.value"
            :disabled="blockTor.busy.value"
            :aria-label="t('pages.firewallPage.torTitle')"
            @update:model-value="blockTor.commit($event)"
          />
        </div>
        <div class="row">
          <div class="r-main">
            <div class="r-title">{{ t('pages.firewallPage.vpnTitle') }}</div>
            <div class="r-hint">{{ t('pages.firewallPage.vpnHint') }}</div>
          </div>
          <ToggleSwitch
            data-testid="fw-vpn-toggle"
            :model-value="blockVpn.value.value"
            :disabled="blockVpn.busy.value"
            :aria-label="t('pages.firewallPage.vpnTitle')"
            @update:model-value="blockVpn.commit($event)"
          />
        </div>

        <!-- No GeoIP database configured: the row IS the path to fix it
             (a real navigation link), not a dead end opening an empty sheet. -->
        <RouterLink
          v-if="!geoipPath"
          to="/admin/settings/integrations"
          data-testid="fw-countries-row"
          class="row countries-row"
        >
          <div class="r-main"><div class="r-title">{{ t('pages.firewallPage.countriesTitle') }}</div></div>
          <span class="r-value setup-link">{{ countriesSummary }}</span>
        </RouterLink>
        <button
          v-else
          type="button"
          data-testid="fw-countries-row"
          class="row countries-row"
          @click="openCountriesSheet"
        >
          <div class="r-main"><div class="r-title">{{ t('pages.firewallPage.countriesTitle') }}</div></div>
          <span class="r-value mono">{{ countriesSummary }}</span>
          <span class="chev i-carbon-chevron-right" aria-hidden="true" />
        </button>
      </div>
    </div>

    <p class="sources">
      {{ t('pages.firewallPage.automatedFootnote') }}
      <RouterLink to="/admin/settings/integrations">{{ t('pages.firewallPage.settingsIntegrationsLink') }}</RouterLink>
    </p>

    <CountriesSheet
      v-if="countriesSheetOpen"
      :blocked="geoipBlocked"
      :allowed="geoipAllowed"
      :blocked-pending="blockedCountries.busy.value"
      :allowed-pending="allowedCountries.busy.value"
      :error-message="actionError"
      @update:blocked="commitBlockedCountries"
      @update:allowed="commitAllowedCountries"
      @dismiss-error="dismissActionError"
      @close="closeCountriesSheet"
    />
  </div>
</template>

<style scoped>
.automated-tab {
  display: flex;
  flex-direction: column;
  gap: 0;
}
.group-label {
  font-size: 0.68rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.07em;
  color: var(--admin-muted);
  margin: 20px 2px 7px;
}
.group-label:first-child {
  margin-top: 0;
}
.group {
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  border-radius: 11px;
  overflow: hidden;
}
.row {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 12px 16px;
  min-height: 46px;
  border-bottom: 1px solid var(--admin-border);
}
.row:last-child {
  border-bottom: none;
}
.r-main {
  flex: 1;
  min-width: 0;
}
.r-title {
  font-size: 0.84rem;
  font-weight: 500;
  color: var(--admin-fg);
}
.r-hint {
  font-size: 0.72rem;
  color: var(--admin-muted);
  margin-top: 1px;
  line-height: 1.4;
}
.r-value {
  font-size: 0.8rem;
  color: var(--admin-muted);
  display: flex;
  align-items: center;
  gap: 6px;
  white-space: nowrap;
  flex-shrink: 0;
}
.mono {
  font-family: ui-monospace, 'SF Mono', Menlo, monospace;
}
.chev {
  color: var(--admin-muted);
  font-size: 0.9rem;
  flex-shrink: 0;
}
.group-foot {
  font-size: 0.68rem;
  color: var(--admin-muted);
  margin: 7px 2px 0;
  line-height: 1.5;
}
.setup-hint {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  padding: 11px 14px;
  border: 1px dashed var(--admin-border);
  border-radius: 9px;
  font-size: 0.76rem;
  color: var(--admin-muted);
  background: var(--admin-bg);
}
.setup-hint :deep(a),
.sources :deep(a),
.setup-link {
  color: var(--admin-accent);
  font-weight: 600;
  text-decoration: none;
}
.setup-hint :deep(a):hover,
.sources :deep(a):hover,
.countries-row:hover .setup-link {
  text-decoration: underline;
}

/* Radio rows (Reputation blocking level) — a semantic, keyboard-accessible
   native <input type="radio"> visually hidden per-row and replaced with a
   styled dot; the surrounding <label> makes the title+hint region clickable
   (System Settings row affordance). The trailing value/stepper sits OUTSIDE
   the label as a row sibling, never nested inside it — so NumberStepper's
   own +/- buttons never interact with the label's native click-forwarding
   behavior. On a narrow screen that value or stepper moves under the label
   instead of leaving the label too little room for its hint. */
.level-row {
  flex-wrap: wrap;
  row-gap: 8px;
}
.level-row-select {
  display: flex;
  align-items: center;
  gap: 14px;
  flex: 1 1 7rem;
  min-width: 0;
  cursor: pointer;
  position: relative;
}
.radio-dot {
  width: 16px;
  height: 16px;
  border-radius: 50%;
  border: 1.5px solid var(--admin-border);
  flex-shrink: 0;
  background: var(--admin-surface);
  position: relative;
}
.sr-only-radio:checked + .radio-dot {
  border-color: var(--admin-accent);
}
.sr-only-radio:checked + .radio-dot::after {
  content: '';
  position: absolute;
  inset: 3px;
  border-radius: 50%;
  background: var(--admin-accent);
}
.sr-only-radio:focus-visible + .radio-dot {
  box-shadow: 0 0 0 2px var(--admin-accent-soft), 0 0 0 3px var(--admin-accent);
}
.sr-only-radio:disabled + .radio-dot {
  opacity: 0.5;
}
/* Tailwind's sr-only equivalent, scoped so we don't depend on the utility
   (matches components/cards/CardCssEditor.vue's own local .sr-only). */
.sr-only-radio {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}

.countries-row {
  width: 100%;
  text-align: left;
  background: transparent;
  border: none;
  cursor: pointer;
  font: inherit;
  color: inherit;
  /* Explicit, not just inherited from .setup-link: the browser's default
     anchor underline is set on the <a> tag itself (the RouterLink IS this
     row when unconfigured) and draws under ALL its content — a child's own
     text-decoration:none can't punch a hole in an ancestor's decoration
     line. Without this, "Countries" (the plain title) would render
     underlined too, not just the intentionally-link-styled value text. */
  text-decoration: none;
}
/* The group clips what overflows it, so the focus ring is drawn inside the row. */
.countries-row:focus-visible { outline: 2px solid var(--admin-focus-ring, var(--admin-accent)); outline-offset: -2px; }
/* The label keeps its own width; the value takes the rest of the row,
   right-aligned, and wraps there instead of running over the label. */
.countries-row .r-main {
  flex: none;
}
.countries-row .r-value {
  flex: 1 1 0;
  min-width: 0;
  justify-content: flex-end;
  text-align: right;
  white-space: normal;
}

.sources {
  font-size: 0.72rem;
  color: var(--admin-muted);
  margin-top: 16px;
  padding: 0 2px;
  line-height: 1.6;
}
</style>
