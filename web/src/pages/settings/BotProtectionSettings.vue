<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { toErrorMessage } from '@/utils/error'
import { getInstanceSettings, patchInstanceSettings, listHoneypot, unblockHoneypot, getRobotsPreview, verifyCanary } from '@/api/client'
import { INSTANCE_SCOPE } from '@/settings/scope'
import SettingRow from '@/components/settings/SettingRow.vue'
import { usePageLoad } from '@/composables/usePageLoad'
import type { HoneypotEntry } from '@/api/types'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'
import RadioCardGroup, { type RadioCardOption } from '@/components/ui/RadioCardGroup.vue'

const { t } = useI18n()

type TierName = 'open' | 'standard' | 'restrictive' | 'lockdown' | 'custom'
const tiers: TierName[] = ['open', 'standard', 'restrictive', 'lockdown', 'custom']
const tierOptions = computed<RadioCardOption[]>(() => tiers.map(value => ({
  value,
  label: t('settings.botProtectionSettings.tiers.' + value + '.label'),
  desc: t('settings.botProtectionSettings.tiers.' + value + '.desc'),
  ...(value === 'standard' ? { badge: t('settings.botProtectionSettings.tiers.standard.badge'), badgeVariant: 'gray' } : {}),
})))
const FLAG_KEYS = {
  seoIndex: 'crawler.seo_index', aiRobots: 'crawler.ai_robots', ai403: 'crawler.ai_403',
  aiXRobots: 'crawler.ai_xrobots', honeypot: 'crawler.honeypot', tarpit: 'crawler.tarpit',
} as const
type CustomFlagsValue = Record<keyof typeof FLAG_KEYS, boolean>
const flagsOpen = ref(true)
const policyChanging = ref(false)

// ── State ──

const policy = ref<TierName>('standard')
const advancedOpen = ref(false)
const honeypotEntries = ref<HoneypotEntry[]>([])

const customFlags = ref<CustomFlagsValue>({
  seoIndex: true,
  aiRobots: true,
  ai403: true,
  aiXRobots: true,
  honeypot: false,
  tarpit: false,
})

// robots.txt preview
const robotsPreview = ref('')
const robotsOpen = ref(false)

// canary verification
const canaryOpen = ref(false)
const canaryText = ref('')
const canaryPagePath = ref('')
const canaryChecking = ref(false)
const canaryResult = ref<{ found: boolean; verified?: boolean | null; fingerprint?: string | null } | null>(null)

const error = ref('')
async function loadSettings() {
  const [settings] = await Promise.all([getInstanceSettings(), loadHoneypot(), loadRobotsPreview()])
  const values = (settings.values ?? {}) as Record<string, unknown>
  const raw = String(values['crawler.policy'] ?? 'standard') as TierName
  policy.value = tiers.includes(raw) ? raw : 'standard'
  for (const [field, key] of Object.entries(FLAG_KEYS)) {
    const value = values[key]
    if (typeof value === 'boolean') customFlags.value[field as keyof CustomFlagsValue] = value
  }
}
const { loading } = usePageLoad(loadSettings, error)

async function commitPolicy(next: unknown) {
  policyChanging.value = true
  try { await patchInstanceSettings({ 'crawler.policy': next }) }
  finally { policyChanging.value = false }
}
function policyCommitted(next: unknown) {
  policy.value = next as TierName
  void loadRobotsPreview()
  void loadHoneypot()
}
function flagCommitted(field: keyof CustomFlagsValue, next: unknown) {
  customFlags.value[field] = next === true
  void loadRobotsPreview()
  if (field === 'honeypot') void loadHoneypot()
}

async function loadHoneypot() {
  try {
    const resp = await listHoneypot()
    honeypotEntries.value = resp.entries
  } catch {
    // Non-critical — page still works without honeypot data
  }
}

async function loadRobotsPreview() {
  try {
    const resp = await getRobotsPreview()
    robotsPreview.value = resp.robots_txt
  } catch {
    // Non-critical
  }
}

// ── Computed ──

const showLockdownWarning = computed(() => policy.value === 'lockdown')
const showSeoWarning = computed(() => policy.value === 'custom' && !customFlags.value.seoIndex)
const showHoneypot = computed(() => {
  if (policy.value === 'restrictive' || policy.value === 'lockdown') return true
  if (policy.value === 'custom' && customFlags.value.honeypot) return true
  return false
})
const showCanary = computed(() => policy.value !== 'open')
const totalHits = computed(() => honeypotEntries.value.reduce((s, e) => s + e.hits, 0))

// Summary of active custom flags for the badge
const customFlagCount = computed(() => {
  const f = customFlags.value
  return [f.aiRobots, f.ai403, f.aiXRobots, f.honeypot, f.tarpit].filter(Boolean).length
})

// ── Handlers ──

async function handleCanaryVerify() {
  if (!canaryText.value.trim()) return
  canaryChecking.value = true
  canaryResult.value = null
  try {
    canaryResult.value = await verifyCanary({
      text: canaryText.value,
      page_path: canaryPagePath.value.trim() || undefined,
    })
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to verify canary')
  } finally {
    canaryChecking.value = false
  }
}

async function handleUnblock(ip: string) {
  try {
    await unblockHoneypot(ip)
    honeypotEntries.value = honeypotEntries.value.filter(e => e.ip !== ip)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to unblock IP')
  }
}

function formatTime(ts: number) {
  return new Date(ts * 1000).toLocaleString(undefined, { dateStyle: 'short', timeStyle: 'short' })
}
</script>

<template>
  <div v-if="loading" class="text-sm text-admin-muted py-12 text-center">{{ t('settings.botProtectionSettings.loadingSettings') }}</div>

  <template v-else>
    <div class="max-w-3xl space-y-5">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <SettingRow key-name="crawler.policy" :scope="INSTANCE_SCOPE" :initial-value="policy" multiline :commit-fn="commitPolicy" @committed="policyCommitted">
        <template #default="{ value, commit, disabled, controlAttrs }">
          <RadioCardGroup :model-value="String(value)" :options="tierOptions" :disabled="disabled" v-bind="controlAttrs" class="w-full" @update:model-value="commit($event)" />
        </template>
      </SettingRow>
      <DisclosureSection v-model:open="flagsOpen" :title="t('settings.botProtectionSettings.individualProtections')" data-setting-id="bot-protection-flags">
        <div class="px-4 pb-3">
          <p v-if="policy !== 'custom'" class="text-xs text-admin-muted mb-3">{{ t('settings.fields.crawler.needsCustom') }}</p>
          <SettingRow
            v-for="(key, field) in FLAG_KEYS" :key="key" :key-name="key" :scope="INSTANCE_SCOPE"
            :initial-value="customFlags[field]" :disabled="policyChanging || policy !== 'custom'"
            @committed="flagCommitted(field, $event)"
          />
          <p v-if="policy === 'custom'" class="text-xs text-admin-muted mt-2">{{ customFlagCount }} {{ t('settings.botProtectionSettings.protectionsActive.plural') }}</p>
        </div>
      </DisclosureSection>

      <!-- Lockdown warning -->
      <div
        v-if="showLockdownWarning"
        class="flex gap-3 items-start bg-red-50 border border-red-200 rounded-lg px-4 py-3 text-sm"
      >
        <span class="i-carbon-warning-alt text-admin-danger shrink-0" aria-hidden="true" />
        <div>
          <strong class="text-red-600">{{ t('settings.botProtectionSettings.lockdownWarning.title') }}</strong>
          <span class="text-admin-muted">
            {{ t('settings.botProtectionSettings.lockdownWarning.body') }}
          </span>
        </div>
      </div>

      <!-- Custom SEO warning -->
      <div
        v-if="showSeoWarning"
        class="flex gap-3 items-start bg-amber-50 border border-amber-200 rounded-lg px-4 py-3 text-sm"
      >
        <span class="i-carbon-warning-alt text-admin-warning shrink-0" aria-hidden="true" />
        <div>
          <strong class="text-amber-700">{{ t('settings.botProtectionSettings.seoWarning.title') }}</strong>
          <span class="text-admin-muted">
            {{ t('settings.botProtectionSettings.seoWarning.body') }}
          </span>
        </div>
      </div>

      <!-- Honeypot stats -->
      <div
        v-if="showHoneypot && honeypotEntries.length > 0"
        class="bg-admin-surface border border-admin-border rounded-lg px-4 py-3 flex items-center gap-3 text-sm"
      >
        <span class="i-carbon-warning-alt" aria-hidden="true" />
        <div class="flex items-center gap-4">
          <div>
            <span class="font-semibold text-orange-600">{{ honeypotEntries.length }}</span>
            <span class="text-admin-muted ml-1">{{ t('settings.botProtectionSettings.honeypot.ipsCaught') }}</span>
          </div>
          <div>
            <span class="font-semibold text-orange-600">{{ totalHits }}</span>
            <span class="text-admin-muted ml-1">{{ t('settings.botProtectionSettings.honeypot.blockedRequests') }}</span>
          </div>
        </div>
        <button
          class="ml-auto text-xs text-admin-accent hover:underline"
          @click="advancedOpen = !advancedOpen"
        >{{ t('settings.botProtectionSettings.honeypot.viewBlockedIps') }}</button>
      </div>

      <!-- Advanced: Blocked IPs list -->
      <SectionCard v-if="advancedOpen && honeypotEntries.length > 0" :title="t('settings.botProtectionSettings.honeypot.blockedIpsTitle')">
        <div class="divide-y divide-admin-border -mx-5 -mb-5">
          <div
            v-for="entry in honeypotEntries"
            :key="entry.ip"
            class="px-5 py-3 flex items-center gap-3"
          >
            <div class="flex-1 min-w-0">
              <div class="flex items-center gap-2">
                <code class="text-sm font-mono text-admin-fg">{{ entry.ip }}</code>
                <span class="text-xs px-1.5 py-0.5 rounded bg-orange-100 text-orange-700">
                  {{ entry.hits }} {{ entry.hits !== 1 ? t('settings.botProtectionSettings.honeypot.hits') : t('settings.botProtectionSettings.honeypot.hit') }}
                </span>
              </div>
              <p class="text-xs text-admin-muted mt-0.5 truncate" :title="entry.user_agent">
                {{ entry.user_agent || t('settings.botProtectionSettings.honeypot.noUserAgent') }}
              </p>
              <p class="text-xs text-admin-muted">
                {{ t('settings.botProtectionSettings.honeypot.firstSeen') }} {{ formatTime(entry.first_seen) }}
                <template v-if="entry.first_seen !== entry.last_seen">
                  &middot; {{ t('settings.botProtectionSettings.honeypot.last') }} {{ formatTime(entry.last_seen) }}
                </template>
              </p>
            </div>
            <button
              class="shrink-0 text-xs px-2.5 py-1.5 rounded border border-admin-border text-admin-muted hover:bg-admin-surface transition-colors"
              @click="handleUnblock(entry.ip)"
            >{{ t('settings.botProtectionSettings.honeypot.unblock') }}</button>
          </div>
        </div>
      </SectionCard>

      <!-- robots.txt preview -->
      <DisclosureSection
        v-model:open="robotsOpen"
        :title="t('settings.botProtectionSettings.robotsPreview.title')"
      >
        <pre class="text-xs font-mono text-admin-muted leading-relaxed whitespace-pre-wrap">{{ robotsPreview }}</pre>
      </DisclosureSection>

      <!-- Canary token verification -->
      <DisclosureSection
        v-if="showCanary"
        data-setting-id="bot-protection-honeypot"
        v-model:open="canaryOpen"
        :title="t('settings.botProtectionSettings.canary.title')"
        :subtitle="t('settings.botProtectionSettings.canary.subtitle')"
      >
        <div class="space-y-3">
          <p class="text-xs text-admin-muted">
            {{ t('settings.botProtectionSettings.canary.hint') }}
          </p>
          <textarea
            v-model="canaryText"
            rows="4"
            :placeholder="t('settings.botProtectionSettings.canary.placeholder')"
            class="input-base font-mono text-xs w-full"
          />
          <div class="flex items-end gap-3">
            <div class="flex-1">
              <label class="block text-xs font-medium text-admin-muted mb-1">{{ t('settings.botProtectionSettings.canary.pagePathLabel') }}</label>
              <input
                v-model="canaryPagePath"
                type="text"
                :placeholder="t('settings.botProtectionSettings.canary.pagePathPlaceholder')"
                class="input-base text-sm"
              >
            </div>
            <button
              class="btn-primary shrink-0"
              :disabled="!canaryText.trim() || canaryChecking"
              @click="handleCanaryVerify"
            >{{ canaryChecking ? t('settings.botProtectionSettings.canary.checking') : t('settings.botProtectionSettings.canary.verify') }}</button>
          </div>

          <!-- Result -->
          <div v-if="canaryResult" class="rounded-lg px-4 py-3 text-sm" :class="canaryResult.found ? 'bg-emerald-50 border border-emerald-200' : 'bg-admin-surface border border-admin-border'">
            <template v-if="canaryResult.found">
              <div class="font-medium text-emerald-700">{{ t('settings.botProtectionSettings.canary.tokenFound') }}</div>
              <div class="text-xs text-admin-muted mt-1">
                {{ t('settings.botProtectionSettings.canary.fingerprint') }}: <code class="font-mono bg-admin-surface px-1 py-0.5 rounded">{{ canaryResult.fingerprint }}</code>
              </div>
              <div v-if="canaryResult.verified === true" class="text-xs text-emerald-600 mt-1 font-medium">
                {{ t('settings.botProtectionSettings.canary.verified', { path: canaryPagePath }) }}
              </div>
              <div v-else-if="canaryResult.verified === false" class="text-xs text-orange-600 mt-1 font-medium">
                {{ t('settings.botProtectionSettings.canary.mismatch') }}
              </div>
              <div v-else class="text-xs text-admin-muted mt-1">
                {{ t('settings.botProtectionSettings.canary.providePathHint') }}
              </div>
            </template>
            <template v-else>
              <div class="font-medium text-admin-muted">{{ t('settings.botProtectionSettings.canary.notFound') }}</div>
              <div class="text-xs text-admin-muted mt-1">
                {{ t('settings.botProtectionSettings.canary.notFoundDesc') }}
              </div>
            </template>
          </div>
        </div>
      </DisclosureSection>

    </div>
  </template>
</template>
