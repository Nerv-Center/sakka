<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { getSettings, updateSettings, listHoneypot, unblockHoneypot } from '../../api/client'
import { useSaveState } from '../../composables/useSaveState'
import { useFormSnapshot } from '../../composables/useFormSnapshot'
import { usePageLoad } from '../../composables/usePageLoad'
import type { HoneypotEntry } from '../../api/types'
import ErrorBanner from '../../components/ui/ErrorBanner.vue'
import SectionCard from '../../components/ui/SectionCard.vue'

// ── Tier definitions ──

type TierName = 'open' | 'standard' | 'restrictive' | 'lockdown'

interface TierDef {
  label: string
  desc: string
  badge: string
  badgeClass: string
  seoIndex: boolean
  aiRobots: boolean
  ai403: boolean
  aiXRobots: boolean
  honeypot: boolean
  tarpit: boolean
  details: { label: string; value: string; cls: string }[]
}

const TIERS: Record<TierName, TierDef> = {
  open: {
    label: 'Open',
    desc: 'All crawlers welcome. No restrictions on indexing or scraping.',
    badge: 'Unrestricted',
    badgeClass: 'bg-emerald-50 text-emerald-600',
    seoIndex: true, aiRobots: false, ai403: false, aiXRobots: false, honeypot: false, tarpit: false,
    details: [
      { label: 'Search engines', value: 'Allowed', cls: 'text-emerald-600' },
      { label: 'AI scrapers', value: 'Allowed', cls: 'text-emerald-600' },
      { label: 'robots.txt', value: 'Allow all', cls: 'text-gray-700' },
      { label: 'X-Robots-Tag', value: 'None', cls: 'text-gray-400' },
    ],
  },
  standard: {
    label: 'Standard',
    desc: 'Search engines can index your site. AI scrapers are politely blocked via robots.txt and headers.',
    badge: 'Recommended',
    badgeClass: 'bg-amber-50 text-amber-600',
    seoIndex: true, aiRobots: true, ai403: false, aiXRobots: true, honeypot: false, tarpit: false,
    details: [
      { label: 'Search engines', value: 'Allowed', cls: 'text-emerald-600' },
      { label: 'AI scrapers', value: 'Blocked (robots.txt)', cls: 'text-red-500' },
      { label: 'robots.txt', value: 'Disallow 28 known AI bots', cls: 'text-gray-700' },
      { label: 'X-Robots-Tag', value: 'noai, noimageai', cls: 'text-gray-700' },
    ],
  },
  restrictive: {
    label: 'Restrictive',
    desc: 'Search engines allowed with crawl-delay. AI scrapers actively rejected. Honeypot trap enabled.',
    badge: 'Aggressive',
    badgeClass: 'bg-orange-50 text-orange-600',
    seoIndex: true, aiRobots: true, ai403: true, aiXRobots: true, honeypot: true, tarpit: false,
    details: [
      { label: 'Search engines', value: 'Allowed (rate-limited)', cls: 'text-emerald-600' },
      { label: 'AI scrapers', value: '403 Forbidden', cls: 'text-red-500' },
      { label: 'Honeypot trap', value: 'Active — auto-bans bad IPs', cls: 'text-red-500' },
      { label: 'X-Robots-Tag', value: 'noai, noimageai', cls: 'text-gray-700' },
    ],
  },
  lockdown: {
    label: 'Lockdown',
    desc: 'Block all bots. Tarpit wastes their resources. Your site disappears from search engines.',
    badge: 'Nuclear',
    badgeClass: 'bg-red-50 text-red-600',
    seoIndex: false, aiRobots: true, ai403: true, aiXRobots: true, honeypot: true, tarpit: true,
    details: [
      { label: 'Search engines', value: 'Blocked (403)', cls: 'text-red-500' },
      { label: 'AI scrapers', value: 'Blocked + tarpitted', cls: 'text-red-500' },
      { label: 'Honeypot trap', value: 'Active — auto-bans bad IPs', cls: 'text-red-500' },
      { label: 'Tarpit', value: '5\u201315s delay + garbage HTML maze', cls: 'text-red-500' },
    ],
  },
}

const TIER_ORDER: TierName[] = ['open', 'standard', 'restrictive', 'lockdown']

// ── State ──

const policy = ref<TierName>('standard')
const advancedOpen = ref(false)
const honeypotEntries = ref<HoneypotEntry[]>([])

const { saving, saveStatus, error, save } = useSaveState()
const { isDirty, takeSnapshot } = useFormSnapshot(() => [policy.value])

const { loading } = usePageLoad(async () => {
  const [settings] = await Promise.all([
    getSettings(),
    loadHoneypot(),
  ])
  const raw = settings.runtime_settings?.['crawler.policy'] || 'standard'
  if (TIER_ORDER.includes(raw as TierName)) {
    policy.value = raw as TierName
  }
  takeSnapshot()
})

async function loadHoneypot() {
  try {
    const resp = await listHoneypot()
    honeypotEntries.value = resp.entries
  } catch {
    // Non-critical — page still works without honeypot data
  }
}

// ── Computed ──

const currentTier = computed(() => TIERS[policy.value])
const showLockdownWarning = computed(() => policy.value === 'lockdown')
const showHoneypot = computed(() => policy.value === 'restrictive' || policy.value === 'lockdown')
const totalHits = computed(() => honeypotEntries.value.reduce((s, e) => s + e.hits, 0))

// ── Handlers ──

function selectTier(tier: TierName) {
  policy.value = tier
}

function saveSettings() {
  save(async () => {
    await updateSettings({ crawler_policy: policy.value })
    takeSnapshot()
  })
}

async function handleUnblock(ip: string) {
  try {
    await unblockHoneypot(ip)
    honeypotEntries.value = honeypotEntries.value.filter(e => e.ip !== ip)
  } catch (e: unknown) {
    error.value = e instanceof Error ? e.message : 'Failed to unblock IP'
  }
}

function formatDate(ts: number) {
  return new Date(ts * 1000).toLocaleDateString(undefined, { dateStyle: 'medium' })
}

function formatTime(ts: number) {
  return new Date(ts * 1000).toLocaleString(undefined, { dateStyle: 'short', timeStyle: 'short' })
}
</script>

<template>
  <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">Loading settings...</div>

  <template v-else>
    <div class="max-w-2xl space-y-5">
      <div>
        <h2 class="text-lg font-semibold text-gray-900">Crawler Defense</h2>
        <p class="text-sm text-gray-500 mt-1">
          Control how search engines and AI scrapers interact with your site.
        </p>
      </div>

      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <!-- Tier cards -->
      <div class="space-y-3">
        <template v-for="tier in TIER_ORDER" :key="tier">
          <button
            class="w-full text-left rounded-lg border-2 p-5 transition-all"
            :class="policy === tier
              ? 'border-indigo-400 bg-indigo-50/40'
              : 'border-gray-200 bg-white hover:border-gray-300'"
            @click="selectTier(tier)"
          >
            <div class="flex items-start gap-4">
              <!-- Radio circle -->
              <div
                class="mt-0.5 w-5 h-5 rounded-full border-2 flex items-center justify-center shrink-0"
                :class="policy === tier ? 'border-indigo-500' : 'border-gray-300'"
              >
                <div
                  v-if="policy === tier"
                  class="w-2.5 h-2.5 rounded-full bg-indigo-500"
                />
              </div>

              <!-- Info -->
              <div class="flex-1 min-w-0">
                <div class="flex items-center gap-2">
                  <span class="font-semibold text-sm text-gray-900">{{ TIERS[tier].label }}</span>
                  <span
                    v-if="tier === 'standard'"
                    class="text-xs text-gray-400 font-normal"
                  >— default</span>
                </div>
                <p class="text-xs text-gray-500 mt-0.5">{{ TIERS[tier].desc }}</p>
              </div>

              <!-- Badge -->
              <span
                class="shrink-0 text-[11px] font-semibold px-2.5 py-1 rounded-full uppercase tracking-wide"
                :class="TIERS[tier].badgeClass"
              >{{ TIERS[tier].badge }}</span>
            </div>
          </button>

          <!-- Detail panel (only for selected tier) -->
          <div
            v-if="policy === tier"
            class="bg-gray-50 rounded-lg px-5 py-4 -mt-1 ml-9"
          >
            <div class="grid grid-cols-2 gap-3">
              <div v-for="d in TIERS[tier].details" :key="d.label" class="text-xs">
                <div class="text-gray-400 mb-0.5">{{ d.label }}</div>
                <div class="font-medium" :class="d.cls">{{ d.value }}</div>
              </div>
            </div>
          </div>
        </template>
      </div>

      <!-- Lockdown warning -->
      <div
        v-if="showLockdownWarning"
        class="flex gap-3 items-start bg-red-50 border border-red-200 rounded-lg px-4 py-3 text-sm"
      >
        <span class="text-red-500 text-base shrink-0">&#9888;</span>
        <div>
          <strong class="text-red-600">Lockdown removes your site from search engines.</strong>
          <span class="text-gray-600">
            This blocks Google, Bing, and all other search crawlers. Your site will become unfindable via search.
            If you only want to stop AI scrapers, use Restrictive instead.
          </span>
        </div>
      </div>

      <!-- Honeypot stats -->
      <div
        v-if="showHoneypot && honeypotEntries.length > 0"
        class="bg-white border border-gray-200 rounded-lg px-4 py-3 flex items-center gap-3 text-sm"
      >
        <span class="text-base">&#128375;</span>
        <div class="flex items-center gap-4">
          <div>
            <span class="font-semibold text-orange-600">{{ honeypotEntries.length }}</span>
            <span class="text-gray-500 ml-1">IPs caught</span>
          </div>
          <div>
            <span class="font-semibold text-orange-600">{{ totalHits }}</span>
            <span class="text-gray-500 ml-1">blocked requests</span>
          </div>
        </div>
        <button
          class="ml-auto text-xs text-indigo-500 hover:underline"
          @click="advancedOpen = !advancedOpen"
        >View blocked IPs</button>
      </div>

      <!-- Advanced: Blocked IPs list -->
      <SectionCard v-if="advancedOpen && honeypotEntries.length > 0" title="Blocked IPs">
        <div class="divide-y divide-gray-100 -mx-5 -mb-5">
          <div
            v-for="entry in honeypotEntries"
            :key="entry.ip"
            class="px-5 py-3 flex items-center gap-3"
          >
            <div class="flex-1 min-w-0">
              <div class="flex items-center gap-2">
                <code class="text-sm font-mono text-gray-800">{{ entry.ip }}</code>
                <span class="text-xs px-1.5 py-0.5 rounded bg-orange-100 text-orange-700">
                  {{ entry.hits }} hit{{ entry.hits !== 1 ? 's' : '' }}
                </span>
              </div>
              <p class="text-xs text-gray-400 mt-0.5 truncate" :title="entry.user_agent">
                {{ entry.user_agent || '(no user-agent)' }}
              </p>
              <p class="text-xs text-gray-400">
                First seen {{ formatTime(entry.first_seen) }}
                <template v-if="entry.first_seen !== entry.last_seen">
                  · Last {{ formatTime(entry.last_seen) }}
                </template>
              </p>
            </div>
            <button
              class="shrink-0 text-xs px-2.5 py-1.5 rounded border border-gray-200 text-gray-600 hover:bg-gray-50 transition-colors"
              @click="handleUnblock(entry.ip)"
            >Unblock</button>
          </div>
        </div>
      </SectionCard>

      <!-- Save bar -->
      <div class="flex items-center gap-3">
        <button class="btn-primary" :disabled="loading || !isDirty || saving" @click="saveSettings">
          {{ saving ? 'Saving...' : 'Save' }}
        </button>
        <span v-if="saveStatus === 'saved'" class="text-sm text-emerald-600">Saved</span>
      </div>
    </div>
  </template>
</template>
