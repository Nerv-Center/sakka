<script setup lang="ts">
import { ref, computed } from 'vue'
import { toErrorMessage } from '@/utils/error'
import { getSettings, updateSettings, listHoneypot, unblockHoneypot, getRobotsPreview, verifyCanary } from '@/api/client'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useSettingsSave } from '@/composables/useSettingsSave'
import { usePageLoad } from '@/composables/usePageLoad'
import type { HoneypotEntry } from '@/api/types'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'

// ── Tier definitions ──

type TierName = 'open' | 'standard' | 'restrictive' | 'lockdown' | 'custom'

interface TierDef {
  label: string
  desc: string
  badge: string
  badgeClass: string
  details: { label: string; value: string; cls: string }[]
}

const PRESET_TIERS: Record<Exclude<TierName, 'custom'>, TierDef> = {
  open: {
    label: 'Open',
    desc: 'All crawlers welcome. No restrictions on indexing or scraping.',
    badge: 'Unrestricted',
    badgeClass: 'bg-emerald-50 text-emerald-600',
    details: [
      { label: 'Search engines', value: 'Allowed', cls: 'text-emerald-600' },
      { label: 'AI scrapers', value: 'Allowed', cls: 'text-emerald-600' },
      { label: 'robots.txt', value: 'Allow all', cls: 'text-admin-fg' },
      { label: 'X-Robots-Tag', value: 'None', cls: 'text-admin-muted' },
    ],
  },
  standard: {
    label: 'Standard',
    desc: 'Search engines can index your site. AI scrapers are politely blocked via robots.txt and headers.',
    badge: 'Recommended',
    badgeClass: 'bg-amber-50 text-amber-600',
    details: [
      { label: 'Search engines', value: 'Allowed', cls: 'text-emerald-600' },
      { label: 'AI scrapers', value: 'Blocked (robots.txt)', cls: 'text-red-500' },
      { label: 'robots.txt', value: 'Disallow 28 known AI bots', cls: 'text-admin-fg' },
      { label: 'X-Robots-Tag', value: 'noai, noimageai', cls: 'text-admin-fg' },
    ],
  },
  restrictive: {
    label: 'Restrictive',
    desc: 'Search engines allowed with crawl-delay. AI scrapers actively rejected. Honeypot trap enabled.',
    badge: 'Aggressive',
    badgeClass: 'bg-orange-50 text-orange-600',
    details: [
      { label: 'Search engines', value: 'Allowed (rate-limited)', cls: 'text-emerald-600' },
      { label: 'AI scrapers', value: '403 Forbidden', cls: 'text-red-500' },
      { label: 'Honeypot trap', value: 'Active \u2014 auto-bans bad IPs', cls: 'text-red-500' },
      { label: 'X-Robots-Tag', value: 'noai, noimageai', cls: 'text-admin-fg' },
    ],
  },
  lockdown: {
    label: 'Lockdown',
    desc: 'Block all bots. Tarpit wastes their resources. Your site disappears from search engines.',
    badge: 'Nuclear',
    badgeClass: 'bg-red-50 text-red-600',
    details: [
      { label: 'Search engines', value: 'Blocked (403)', cls: 'text-red-500' },
      { label: 'AI scrapers', value: 'Blocked + tarpitted', cls: 'text-red-500' },
      { label: 'Honeypot trap', value: 'Active \u2014 auto-bans bad IPs', cls: 'text-red-500' },
      { label: 'Tarpit', value: '5\u201315s delay + garbage HTML maze', cls: 'text-red-500' },
    ],
  },
}

const PRESET_ORDER: (keyof typeof PRESET_TIERS)[] = ['open', 'standard', 'restrictive', 'lockdown']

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

const FLAG_DEFS: FlagDef[] = [
  { key: 'seoIndex', label: 'Search engine indexing', desc: 'Allow Google, Bing, and other search crawlers to index your site' },
  { key: 'aiRobots', label: 'Block AI in robots.txt', desc: 'Add Disallow rules for 28 known AI scrapers (GPTBot, CCBot, ClaudeBot, etc.)' },
  { key: 'ai403', label: 'Reject AI scrapers (403)', desc: 'Return 403 Forbidden to known AI crawler User-Agents' },
  { key: 'aiXRobots', label: 'X-Robots-Tag: noai', desc: 'Send noai, noimageai headers to signal content should not be used for AI training' },
  { key: 'honeypot', label: 'Honeypot trap', desc: 'Invisible link that auto-bans any IP that follows it (only bots can see it)', warnClass: 'text-orange-600', warnText: 'May occasionally catch aggressive prefetching tools' },
  { key: 'tarpit', label: 'Tarpit', desc: 'Slow-drip garbage HTML to waste blocked bots\u2019 resources (5\u201315s delay per request)', warnClass: 'text-red-500', warnText: 'Aggressive \u2014 holds connections open deliberately' },
]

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
  <div v-if="loading" class="text-sm text-admin-muted py-12 text-center">Loading settings...</div>

  <template v-else>
    <div class="max-w-2xl space-y-5">
      <div>
        <h2 class="text-lg font-semibold text-admin-fg">Bot Protection</h2>
        <p class="text-sm text-admin-muted mt-1">
          Control how search engines and AI scrapers interact with your site.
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
                  >&mdash; default</span>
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
                <span class="font-semibold text-sm text-admin-fg">Custom</span>
              </div>
              <p class="text-xs text-admin-muted mt-0.5">
                Mix and match protections. Be friendly to search engines but hostile to AI scrapers, or any combination you want.
              </p>
            </div>
            <span class="shrink-0 text-[11px] font-semibold px-2.5 py-1 rounded-full uppercase tracking-wide bg-admin-accent-soft text-admin-accent">
              Advanced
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
            {{ customFlagCount }} protection{{ customFlagCount !== 1 ? 's' : '' }} active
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
          <strong class="text-red-600">Lockdown removes your site from search engines.</strong>
          <span class="text-admin-muted">
            This blocks Google, Bing, and all other search crawlers. Your site will become unfindable via search.
            If you only want to stop AI scrapers, use Restrictive instead.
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
          <strong class="text-amber-700">Search engine indexing is disabled.</strong>
          <span class="text-admin-muted">
            Your site will not appear in Google, Bing, or other search results.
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
            <span class="text-admin-muted ml-1">IPs caught</span>
          </div>
          <div>
            <span class="font-semibold text-orange-600">{{ totalHits }}</span>
            <span class="text-admin-muted ml-1">blocked requests</span>
          </div>
        </div>
        <button
          class="ml-auto text-xs text-admin-accent hover:underline"
          @click="advancedOpen = !advancedOpen"
        >View blocked IPs</button>
      </div>

      <!-- Advanced: Blocked IPs list -->
      <SectionCard v-if="advancedOpen && honeypotEntries.length > 0" title="Blocked IPs">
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
                  {{ entry.hits }} hit{{ entry.hits !== 1 ? 's' : '' }}
                </span>
              </div>
              <p class="text-xs text-admin-muted mt-0.5 truncate" :title="entry.user_agent">
                {{ entry.user_agent || '(no user-agent)' }}
              </p>
              <p class="text-xs text-admin-muted">
                First seen {{ formatTime(entry.first_seen) }}
                <template v-if="entry.first_seen !== entry.last_seen">
                  &middot; Last {{ formatTime(entry.last_seen) }}
                </template>
              </p>
            </div>
            <button
              class="shrink-0 text-xs px-2.5 py-1.5 rounded border border-admin-border text-admin-muted hover:bg-admin-surface transition-colors"
              @click="handleUnblock(entry.ip)"
            >Unblock</button>
          </div>
        </div>
      </SectionCard>

      <!-- robots.txt preview -->
      <DisclosureSection
        v-model:open="robotsOpen"
        title="Preview generated robots.txt"
      >
        <pre class="text-xs font-mono text-admin-muted leading-relaxed whitespace-pre-wrap">{{ robotsPreview }}</pre>
      </DisclosureSection>

      <!-- Canary token verification -->
      <DisclosureSection
        v-if="showCanary"
        v-model:open="canaryOpen"
        title="Canary token verification"
        subtitle="Detect if your content was scraped"
      >
        <div class="space-y-3">
          <p class="text-xs text-admin-muted">
            Paste scraped content (HTML or text) to check if it contains a canary watermark from your site.
            Optionally provide the page path to verify the exact source page.
          </p>
          <textarea
            v-model="canaryText"
            rows="4"
            placeholder="Paste scraped HTML or text here..."
            class="input-base font-mono text-xs w-full"
          />
          <div class="flex items-end gap-3">
            <div class="flex-1">
              <label class="block text-xs font-medium text-admin-muted mb-1">Page path (optional)</label>
              <input
                v-model="canaryPagePath"
                type="text"
                placeholder="/blog/my-post"
                class="input-base text-sm"
              >
            </div>
            <button
              class="btn-primary shrink-0"
              :disabled="!canaryText.trim() || canaryChecking"
              @click="handleCanaryVerify"
            >{{ canaryChecking ? 'Checking...' : 'Verify' }}</button>
          </div>

          <!-- Result -->
          <div v-if="canaryResult" class="rounded-lg px-4 py-3 text-sm" :class="canaryResult.found ? 'bg-emerald-50 border border-emerald-200' : 'bg-admin-surface border border-admin-border'">
            <template v-if="canaryResult.found">
              <div class="font-medium text-emerald-700">Canary token found</div>
              <div class="text-xs text-admin-muted mt-1">
                Fingerprint: <code class="font-mono bg-admin-surface px-1 py-0.5 rounded">{{ canaryResult.fingerprint }}</code>
              </div>
              <div v-if="canaryResult.verified === true" class="text-xs text-emerald-600 mt-1 font-medium">
                Verified &mdash; this content came from {{ canaryPagePath }}
              </div>
              <div v-else-if="canaryResult.verified === false" class="text-xs text-orange-600 mt-1 font-medium">
                Token found but does not match the specified page path.
              </div>
              <div v-else class="text-xs text-admin-muted mt-1">
                Provide a page path to verify the exact source.
              </div>
            </template>
            <template v-else>
              <div class="font-medium text-admin-muted">No canary token found</div>
              <div class="text-xs text-admin-muted mt-1">
                The pasted content does not contain a canary watermark from this site.
              </div>
            </template>
          </div>
        </div>
      </DisclosureSection>

    </div>
  </template>
</template>
