<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import PageHeader from '@/components/ui/PageHeader.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import Badge from '@/components/ui/Badge.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import SaveFooter from '@/components/ui/SaveFooter.vue'
import BotProtectionSettings from './settings/BotProtectionSettings.vue'
import { provideSettingsSave } from '@/composables/useSettingsSave'
import { listHoneypot, unblockHoneypot } from '@/api/client'
import type { HoneypotEntry } from '@/api/types'

const { t } = useI18n()
const { isDirty, saving, saveStatus, save, discard } = provideSettingsSave()

// --- Honeypot trapped IPs ---
const honeypotEntries = ref<HoneypotEntry[]>([])

async function loadHoneypot() {
  try {
    const resp = await listHoneypot()
    honeypotEntries.value = resp.entries
  } catch { /* non-critical */ }
}

async function handleUnblock(ip: string) {
  await unblockHoneypot(ip)
  honeypotEntries.value = honeypotEntries.value.filter(e => e.ip !== ip)
}

function formatTime(ts: number): string {
  return new Date(ts * 1000).toLocaleString()
}

onMounted(loadHoneypot)
</script>

<template>
  <PageHeader :title="t('pages.botProtectionPage.title')" :subtitle="t('pages.botProtectionPage.subtitle')" />

  <div class="flex-1 overflow-y-auto">
    <div class="p-8" :class="isDirty ? 'pb-24' : ''">
      <BotProtectionSettings />

      <!-- Honeypot: Trapped IPs -->
      <SectionCard :title="t('pages.botProtectionPage.trappedIpsTitle')" :subtitle="t('pages.botProtectionPage.trappedIpsSubtitle')" class="mt-6">
        <EmptyState v-if="honeypotEntries.length === 0" icon="i-carbon-bee" compact>
          {{ t('pages.botProtectionPage.noBotsTrapped') }}
        </EmptyState>

        <table v-else class="w-full text-sm">
          <thead>
            <tr class="text-left text-xs text-admin-muted uppercase tracking-wide border-b border-admin-border">
              <th class="pb-2 font-medium">{{ t('pages.botProtectionPage.colIpAddress') }}</th>
              <th class="pb-2 font-medium">{{ t('pages.botProtectionPage.colUserAgent') }}</th>
              <th class="pb-2 font-medium text-right">{{ t('pages.botProtectionPage.colHits') }}</th>
              <th class="pb-2 font-medium">{{ t('pages.botProtectionPage.colFirstSeen') }}</th>
              <th class="pb-2 font-medium">{{ t('pages.botProtectionPage.colLastSeen') }}</th>
              <th class="pb-2 font-medium text-right">{{ t('pages.botProtectionPage.colActions') }}</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="entry in honeypotEntries"
              :key="entry.ip"
              class="border-b border-admin-border hover:bg-admin-surface/50"
            >
              <td class="py-2.5 font-mono text-xs text-admin-muted">{{ entry.ip }}</td>
              <td class="py-2.5 text-xs text-admin-muted max-w-xs truncate">{{ entry.user_agent }}</td>
              <td class="py-2.5 text-right text-admin-muted">{{ entry.hits }}</td>
              <td class="py-2.5 text-xs text-admin-muted">{{ formatTime(entry.first_seen) }}</td>
              <td class="py-2.5 text-xs text-admin-muted">{{ formatTime(entry.last_seen) }}</td>
              <td class="py-2.5 text-right">
                <button
                  class="text-xs text-emerald-600 hover:text-emerald-700 bg-emerald-50 hover:bg-emerald-100 px-2 py-0.5 rounded border border-emerald-200"
                  @click="handleUnblock(entry.ip)"
                >{{ t('pages.botProtectionPage.unblock') }}</button>
              </td>
            </tr>
          </tbody>
        </table>
      </SectionCard>
    </div>
  </div>

  <SaveFooter :dirty="isDirty" :saving="saving" :save-status="saveStatus" @save="save()" @discard="discard()" />
</template>

<style scoped>
</style>
