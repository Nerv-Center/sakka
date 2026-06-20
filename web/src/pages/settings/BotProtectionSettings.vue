<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { toErrorMessage } from '@/utils/error'
import { getSettings, updateSettings, listHoneypot, unblockHoneypot, getRobotsPreview, verifyCanary } from '@/api/client'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useSettingsSave } from '@/composables/useSettingsSave'
import { usePageLoad } from '@/composables/usePageLoad'
import type { HoneypotEntry } from '@/api/types'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'

const { t } = useI18n()

// ── Tier definitions ──

type TierName = 'open' | 'standard' | 'restrictive' | 'lockdown' | 'custom'

interface TierDef {
  label: string
  desc: string
  badge: string
  badgeClass: string
  details: { label: string; value: string; cls: string }[]
}

const PRESET_TIERS = computed<Record<Exclude<TierName, 'custom'>, TierDef>>(() => ({
  open: {
    label: t('settings.botProtectionSettings.tiers.open.label'),
    desc: t('settings.botProtectionSettings.tiers.open.desc'),
    badge: t('settings.botProtectionSettings.tiers.open.badge'),
    badgeClass: 'bg-emerald-50 text-emerald-600',
    details: [
      { label: t('settings.botProtectionSettings.details.searchEngines'), value: t('settings.botProtectionSettings.details.allowed'), cls: 'text-emerald-600' },
      { label: t('settings.botProtectionSettings.details.aiScrapers'), value: t('settings.botProtectionSettings.details.allowed'), cls: 'text-emerald-600' },
      { label: t('settings.botProtectionSettings.details.robotsTxt'), value: t('settings.botProtectionSettings.details.allowAll'), cls: 'text-admin-fg' },
      { label: t('settings.botProtectionSettings.details.xRobotsTag'), value: t('settings.botProtectionSettings.details.none'), cls: 'text-admin-muted' },
    ],
  },
  standard: {
    label: t('settings.botProtectionSettings.tiers.standard.label'),
    desc: t('settings.botProtectionSettings.tiers.standard.desc'),
    badge: t('settings.botProtectionSettings.tiers.standard.badge'),
    badgeClass: 'bg-amber-50 text-amber-600',
    details: [
      { label: t('settings.botProtectionSettings.details.searchEngines'), value: t('settings.botProtectionSettings.details.allowed'), cls: 'text-emerald-600' },
      { label: t('settings.botProtectionSettings.details.aiScrapers'), value: t('settings.botProtectionSettings.details.blockedRobots'), cls: 'text-red-500' },
      { label: t('settings.botProtectionSettings.details.robotsTxt'), value: t('settings.botProtectionSettings.details.disallow28'), cls: 'text-admin-fg' },
      { label: t('settings.botProtectionSettings.details.xRobotsTag'), value: t('settings.botProtectionSettings.details.noaiNoimageai'), cls: 'text-admin-fg' },
    ],
  },
  restrictive: {
    label: t('settings.botProtectionSettings.tiers.restrictive.label'),
    desc: t('settings.botProtectionSettings.tiers.restrictive.desc'),
    badge: t('settings.botProtectionSettings.tiers.restrictive.badge'),
    badgeClass: 'bg-orange-50 text-orange-600',
    details: [
      { label: t('settings.botProtectionSettings.details.searchEngines'), value: t('settings.botProtectionSettings.details.allowedRateLimited'), cls: 'text-emerald-600' },
      { label: t('settings.botProtectionSettings.details.aiScrapers'), value: t('settings.botProtectionSettings.details.forbidden403'), cls: 'text-red-500' },
      { label: t('settings.botProtectionSettings.details.honeypotTrap'), value: t('settings.botProtectionSettings.details.honeypotActive'), cls: 'text-red-500' },
      { label: t('settings.botProtectionSettings.details.xRobotsTag'), value: t('settings.botProtectionSettings.details.noaiNoimageai'), cls: 'text-admin-fg' },
    ],
  },
  lockdown: {
    label: t('settings.botProtectionSettings.tiers.lockdown.label'),
    desc: t('settings.botProtectionSettings.tiers.lockdown.desc'),
    badge: t('settings.botProtectionSettings.tiers.lockdown.badge'),
    badgeClass: 'bg-red-50 text-red-600',
    details: [
      { label: t('settings.botProtectionSettings.details.searchEngines'), value: t('settings.botProtectionSettings.details.blocked403'), cls: 'text-red-500' },
      { label: t('settings.botProtectionSettings.details.aiScrapers'), value: t('settings.botProtectionSettings.details.blockedTarpitted'), cls: 'text-red-500' },
      { label: t('settings.botProtectionSettings.details.honeypotTrap'), value: t('settings.botProtectionSettings.details.honeypotActive'), cls: 'text-red-500' },
      { label: t('settings.botProtectionSettings.details.tarpit'), value: t('settings.botProtectionSettings.details.tarpitDelay'), cls: 'text-red-500' },
    ],
  },
}))

const PRESET_ORDER: (Exclude<TierName, 'custom'>)[] = ['open', 'standard', 'restrictive', 'lockdown']

// ── Custom flag definitions ──

type CustomFlagsValue = {
  seoIndex: boolean
  aiRobots: boolean
  ai403: boolean
  aiXRobots: boolean
  honeypot: boolean
  tarpit: boolean
}

interface FlagDef {
  key: keyof CustomFlagsValue
  label: string
  desc: string
  warnClass?: string
  warnText?: string
}

const FLAG_DEFS = computed<FlagDef[]>(() => [
  { key: 'seoIndex', label: t('settings.botProtectionSettings.flags.seoIndex.label'), desc: t('settings.botProtectionSettings.flags.seoIndex.desc') },
  { key: 'aiRobots', label: t('settings.botProtectionSettings.flags.aiRobots.label'), desc: t('settings.botProtectionSettings.flags.aiRobots.desc') },
  { key: 'ai403', label: t('settings.botProtectionSettings.flags.ai403.label'), desc: t('settings.botProtectionSettings.flags.ai403.desc') },
  { key: 'aiXRobots', label: t('settings.botProtectionSettings.flags.aiXRobots.label'), desc: t('settings.botProtectionSettings.flags.aiXRobots.desc') },
  { key: 'honeypot', label: t('settings.botProtectionSettings.flags.honeypot.label'), desc: t('settings.botProtectionSettings.flags.honeypot.desc'), warnClass: 'text-orange-600', warnText: t('settings.botProtectionSettings.flags.honeypot.warn') },
  { key: 'tarpit', label: t('settings.botProtectionSettings.flags.tarpit.label'), desc: t('settings.botProtectionSettings.flags.tarpit.desc'), warnClass: 'text-red-500', warnText: t('settings.botProtectionSettings.flags.tarpit.warn') },
])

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
const canaryResult = ref<{ found: boolean; verified: boolean | null; fingerprint: string | null } | null>(null)

const error = ref('')
const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  policy.value,
  customFlags.value.seoIndex,
  customFlags.value.aiRobots,
  customFlags.value.ai403,
  customFlags.value.aiXRobots,
  customFlags.value.honeypot,
  customFlags.value.tarpit,
])

async function loadSettings() {
  const [settings] = await Promise.all([
    getSettings(),
    loadHoneypot(),
    loadRobotsPreview(),
  ])
  const raw = settings.runtime_settings?.['crawler.policy'] || 'standard'
  const allTiers: TierName[] = [...PRESET_ORDER, 'custom']
  if (allTiers.includes(raw as TierName)) {
    policy.value = raw as TierName
  }
  if (raw === 'custom') {
    customFlags.value = {
      seoIndex: (settings.runtime_settings?.['crawler.seo_index'] ?? 'true') === 'true',
      aiRobots: (settings.runtime_settings?.['crawler.ai_robots'] ?? 'true') === 'true',
      ai403: (settings.runtime_settings?.['crawler.ai_403'] ?? 'false') === 'true',
      aiXRobots: (settings.runtime_settings?.['crawler.ai_xrobots'] ?? 'true') === 'true',
      honeypot: (settings.runtime_settings?.['crawler.honeypot'] ?? 'false') === 'true',
      tarpit: (settings.runtime_settings?.['crawler.tarpit'] ?? 'false') === 'true',
    }
  }
  takeSnapshot()
}

useSettingsSave(isDirty, saveSettings, loadSettings)

const { loading } = usePageLoad(loadSettings)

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

function selectTier(tier: TierName) {
  policy.value = tier
}

async function saveSettings() {
  if (policy.value === 'custom') {
    await updateSettings({
      crawler_policy: 'custom',
      crawler_seo_index: customFlags.value.seoIndex,
      crawler_ai_robots: customFlags.value.aiRobots,
      crawler_ai_403: customFlags.value.ai403,
      crawler_ai_xrobots: customFlags.value.aiXRobots,
      crawler_honeypot: customFlags.value.honeypot,
      crawler_tarpit: customFlags.value.tarpit,
    })
  } else {
    await updateSettings({ crawler_policy: policy.value })
  }
  takeSnapshot()
  loadRobotsPreview()
}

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
    <div class="max-w-2xl space-y-5">
      <div>
        <h2 class="text-lg font-semibold text-admin-fg">{{ t('settings.botProtectionSettings.title') }}</h2>
        <p class="text-sm text-admin-muted mt-1">
          {{ t('settings.botProtectionSettings.subtitle') }}
        </p>
      </div>

      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Preset tier cards -->
      <div class="space-y-3">
        <template v-for="tier in PRESET_ORDER" :key="tier">
          <button
            class="w-full text-left rounded-lg border-2 p-5 transition-all"
            :class="policy === tier
              ? 'border-admin-accent bg-admin-accent-soft'
              : 'border-admin-border bg-admin-surface hover:border-admin-border'"
            @click="selectTier(tier)"
          >
            <div class="flex items-start gap-4">
              <!-- Radio circle -->
              <div
                class="mt-0.5 w-5 h-5 rounded-full border-2 flex items-center justify-center shrink-0"
                :class="policy === tier ? 'border-admin-accent' : 'border-admin-border'"
              >
                <div
                  v-if="policy === tier"
                  class="w-2.5 h-2.5 rounded-full bg-admin-accent"
                />
              </div>

              <!-- Info -->
              <div class="flex-1 min-w-0">
                <div class="flex items-center gap-2">
                  <span class="font-semibold text-sm text-admin-fg">{{ PRESET_TIERS[tier].label }}</span>
                  <span
                    v-if="tier === 'standard'"
                    class="text-xs text-admin-muted font-normal"
                  >&mdash; {{ t('settings.botProtectionSettings.defaultLabel') }}</span>
                </div>
                <p class="text-xs text-admin-muted mt-0.5">{{ PRESET_TIERS[tier].desc }}</p>
              </div>

              <!-- Badge -->
              <span
                class="shrink-0 text-[11px] font-semibold px-2.5 py-1 rounded-full uppercase tracking-wide"
                :class="PRESET_TIERS[tier].badgeClass"
              >{{ PRESET_TIERS[tier].badge }}</span>
            </div>
          </button>

          <!-- Detail panel (only for selected tier) -->
          <div
            v-if="policy === tier"
            class="bg-admin-surface rounded-lg px-5 py-4 -mt-1 ml-9"
          >
            <div class="grid grid-cols-2 gap-3">
              <div v-for="d in PRESET_TIERS[tier].details" :key="d.label" class="text-xs">
                <div class="text-admin-muted mb-0.5">{{ d.label }}</div>
                <div class="font-medium" :class="d.cls">{{ d.value }}</div>
              </div>
            </div>
          </div>
        </template>

        <!-- Custom tier card -->
        <button
          class="w-full text-left rounded-lg border-2 p-5 transition-all"
          :class="policy === 'custom'
            ? 'border-admin-accent bg-admin-accent-soft'
            : 'border-admin-border bg-admin-surface hover:border-admin-border'"
          @click="selectTier('custom')"
        >
          <div class="flex items-start gap-4">
            <div
              class="mt-0.5 w-5 h-5 rounded-full border-2 flex items-center justify-center shrink-0"
              :class="policy === 'custom' ? 'border-admin-accent' : 'border-admin-border'"
            >
              <div
                v-if="policy === 'custom'"
                class="w-2.5 h-2.5 rounded-full bg-admin-accent"
              />
            </div>
            <div class="flex-1 min-w-0">
              <div class="flex items-center gap-2">
                <span class="font-semibold text-sm text-admin-fg">{{ t('settings.botProtectionSettings.tiers.custom.label') }}</span>
              </div>
              <p class="text-xs text-admin-muted mt-0.5">
                {{ t('settings.botProtectionSettings.tiers.custom.desc') }}
              </p>
            </div>
            <span class="shrink-0 text-[11px] font-semibold px-2.5 py-1 rounded-full uppercase tracking-wide bg-admin-accent-soft text-admin-accent">
              {{ t('settings.botProtectionSettings.tiers.custom.badge') }}
            </span>
          </div>
        </button>

        <!-- Custom flags panel -->
        <div v-if="policy === 'custom'" class="bg-admin-surface rounded-lg px-5 py-4 -mt-1 ml-9">
          <div class="space-y-3">
            <label
              v-for="flag in FLAG_DEFS"
              :key="flag.key"
              class="flex items-start gap-3 cursor-pointer"
            >
              <input
                v-model="customFlags[flag.key]"
                type="checkbox"
                class="mt-0.5 w-4 h-4 rounded border-admin-border text-admin-accent focus:ring-admin-accent"
              >
              <div class="flex-1 min-w-0">
                <span class="text-sm text-admin-fg">{{ flag.label }}</span>
                <p class="text-xs text-admin-muted mt-0.5">{{ flag.desc }}</p>
                <p v-if="flag.warnText && customFlags[flag.key]" class="text-[10px] mt-0.5" :class="flag.warnClass">
                  {{ flag.warnText }}
                </p>
              </div>
            </label>
          </div>
          <p class="text-[10px] text-admin-muted mt-3">
            {{ customFlagCount }} {{ customFlagCount !== 1 ? t('settings.botProtectionSettings.protectionsActive.plural') : t('settings.botProtectionSettings.protectionsActive.singular') }}
          </p>
        </div>
      </div>

      <!-- Lockdown warning -->
      <div
        v-if="showLockdownWarning"
        class="flex gap-3 items-start bg-red-50 border border-red-200 rounded-lg px-4 py-3 text-sm"
      >
        <span class="text-red-500 text-base shrink-0">&#9888;</span>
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
        <span class="text-amber-500 text-base shrink-0">&#9888;</span>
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
        <span class="text-base">&#128375;</span>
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
