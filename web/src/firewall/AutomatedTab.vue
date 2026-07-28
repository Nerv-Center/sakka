<script setup lang="ts">
/**
 * Firewall / Automated — the data-driven layer's configuration: the master
 * switch (the SAME setting as the Dashboard hero's kill switch — see
 * DashboardTab.vue's own doc comment on why the two stay in sync without a
 * shared component), the reputation blocking level, and the Tor/VPN/
 * Countries block-categories group. Every control here follows the same
 * optimistic mutate-before-await/revert-in-catch idiom as DashboardTab.vue's
 * toggleMaster: update the local ref first, PATCH the scoped instance
 * settings, and roll back + surface fw-action-error on failure. No
 * SaveFooter — everything commits on interaction.
 *
 * This tab deliberately does NOT share a load composable with
 * DashboardTab.vue. It reads a strict subset of the same runtime settings
 * (skipping FirewallStatus and the allow/blocklist totals, which only the
 * Dashboard's cockpit and layer grid need) via its own `loadAll` — a direct,
 * smaller analog of DashboardTab's own load function, not a shared
 * abstraction. See the task report for the reasoning.
 */
import { ref, computed, type Ref } from 'vue'
import { useI18n } from 'vue-i18n'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import CountriesSheet from './CountriesSheet.vue'
import { getSettings, getInstanceSettings, patchInstanceSettings } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { toErrorMessage } from '@/utils/error'
import { LEVEL_PRESETS, levelForThreshold, providerCount, parseCsv } from './firewallState'

const { t } = useI18n()

// ── Load ──────────────────────────────────────────────────────────────────

const error = ref('')
const masterOn = ref(false)
const threshold = ref(80)
const crowdsecUrl = ref('')
const torOn = ref(false)
const vpnOn = ref(false)
const geoipPath = ref('')
const geoipBlocked = ref<string[]>([])
const geoipAllowed = ref<string[]>([])
const secretsSet = ref<Record<string, boolean>>({})

async function loadAll() {
  const [settings, instance] = await Promise.all([getSettings(), getInstanceSettings()])
  const rs = settings.runtime_settings ?? {}
  masterOn.value = rs['security.ip_reputation_enabled'] === 'true'
  threshold.value = parseInt(rs['security.ip_reputation_threshold'] ?? '80', 10)
  crowdsecUrl.value = rs['security.crowdsec_url'] ?? ''
  torOn.value = rs['security.block_tor'] === 'true'
  vpnOn.value = rs['security.block_vpn'] === 'true'
  geoipPath.value = rs['geoip.mmdb_path'] ?? ''
  geoipBlocked.value = parseCsv(rs['geoip.blocked_countries'] ?? '')
  geoipAllowed.value = parseCsv(rs['geoip.allowed_countries'] ?? '')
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

const actionError = ref('')
function dismissActionError() { actionError.value = '' }

/**
 * The optimistic mutate-before-await/revert-in-catch idiom, shared by every
 * control on this tab (master, level, Tor, VPN, both country lists — five
 * near-identical call sites without this, the same shape DashboardTab.vue's
 * toggleMaster uses standalone). `guard` re-entrancy-blocks a second commit
 * for THIS control while one is already in flight (mirrored per control,
 * never a shared/global guard — a Tor commit must never block a VPN one).
 * `buildPatch` maps the new value to the one instance-settings key this
 * control owns; kept local to this component rather than promoted to
 * firewallState.ts since nothing outside AutomatedTab.vue calls it yet.
 */
async function commitSetting<T>(
  target: Ref<T>,
  guard: Ref<boolean>,
  buildPatch: (value: T) => Record<string, unknown>,
  next: T,
  fallbackErrorKey: string,
): Promise<void> {
  if (guard.value) return
  guard.value = true
  actionError.value = ''
  const previous = target.value
  target.value = next
  try {
    await patchInstanceSettings(buildPatch(next))
  } catch (e) {
    target.value = previous
    actionError.value = toErrorMessage(e, t(fallbackErrorKey))
  } finally {
    guard.value = false
  }
}

// ── Master switch ────────────────────────────────────────────────────────

const togglingMaster = ref(false)

function toggleMaster(next: boolean) {
  void commitSetting(masterOn, togglingMaster, v => ({ 'security.ip_reputation_enabled': v }), next, 'pages.firewallPage.actionErrorMaster')
}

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

const selectedLevel = computed(() => (explicitCustom.value ? 'custom' : levelForThreshold(threshold.value)))

const patchingThreshold = ref(false)

function commitThreshold(next: number) {
  return commitSetting(threshold, patchingThreshold, v => ({ 'security.ip_reputation_threshold': v }), next, 'pages.firewallPage.actionErrorLevel')
}

function selectPreset(presetThreshold: number) {
  explicitCustom.value = false
  void commitThreshold(presetThreshold)
}

function selectCustom() {
  // Only reveals the stepper — the stored threshold hasn't changed yet, so
  // there is nothing to PATCH until the stepper itself reports a value.
  explicitCustom.value = true
}

function onCustomThresholdInput(next: number | null) {
  if (next === null) return // unreachable with show-reset disabled below
  void commitThreshold(next)
}

// ── Tor / VPN ─────────────────────────────────────────────────────────────

const togglingTor = ref(false)
function toggleTor(next: boolean) {
  void commitSetting(torOn, togglingTor, v => ({ 'security.block_tor': v }), next, 'pages.firewallPage.actionErrorTor')
}

const togglingVpn = ref(false)
function toggleVpn(next: boolean) {
  void commitSetting(vpnOn, togglingVpn, v => ({ 'security.block_vpn': v }), next, 'pages.firewallPage.actionErrorVpn')
}

// ── Countries ─────────────────────────────────────────────────────────────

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

const patchingBlockedCountries = ref(false)
function commitBlockedCountries(next: string[]) {
  void commitSetting(geoipBlocked, patchingBlockedCountries, v => ({ 'geoip.blocked_countries': v.join(',') }), next, 'pages.firewallPage.actionErrorBlockedCountries')
}

const patchingAllowedCountries = ref(false)
function commitAllowedCountries(next: string[]) {
  void commitSetting(geoipAllowed, patchingAllowedCountries, v => ({ 'geoip.allowed_countries': v.join(',') }), next, 'pages.firewallPage.actionErrorAllowedCountries')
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
          :model-value="masterOn"
          :disabled="togglingMaster"
          :aria-label="t('pages.firewallPage.masterSwitchAriaLabel')"
          @update:model-value="toggleMaster"
        />
      </div>
    </div>

    <!-- Reputation blocking level -->
    <div
      class="level-section" data-testid="fw-level-group"
      :class="{ 'opacity-50 pointer-events-none': !masterOn }"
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
                :disabled="patchingThreshold"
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
                :disabled="patchingThreshold"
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
              :model-value="threshold"
              :min="0"
              :max="100"
              :show-reset="false"
              :disabled="patchingThreshold"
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
      :class="{ 'opacity-50 pointer-events-none': !masterOn }"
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
            :model-value="torOn"
            :disabled="togglingTor"
            :aria-label="t('pages.firewallPage.torTitle')"
            @update:model-value="toggleTor"
          />
        </div>
        <div class="row">
          <div class="r-main">
            <div class="r-title">{{ t('pages.firewallPage.vpnTitle') }}</div>
            <div class="r-hint">{{ t('pages.firewallPage.vpnHint') }}</div>
          </div>
          <ToggleSwitch
            data-testid="fw-vpn-toggle"
            :model-value="vpnOn"
            :disabled="togglingVpn"
            :aria-label="t('pages.firewallPage.vpnTitle')"
            @update:model-value="toggleVpn"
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
      :blocked-pending="patchingBlockedCountries"
      :allowed-pending="patchingAllowedCountries"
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
  white-space: nowrap;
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
   behavior. */
.level-row-select {
  display: flex;
  align-items: center;
  gap: 14px;
  flex: 1;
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

.sources {
  font-size: 0.72rem;
  color: var(--admin-muted);
  margin-top: 16px;
  padding: 0 2px;
  line-height: 1.6;
}
</style>
