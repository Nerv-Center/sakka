<script setup lang="ts">
import { ref, onMounted } from 'vue'
import PageHeader from '@/components/ui/PageHeader.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import Badge from '@/components/ui/Badge.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import BotProtectionSettings from './settings/BotProtectionSettings.vue'
import { provideSettingsSave } from '@/composables/useSettingsSave'
import { listHoneypot, unblockHoneypot } from '@/api/client'
import type { HoneypotEntry } from '@/api/types'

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
  <PageHeader title="Bot Protection" subtitle="Control how search engines and AI scrapers interact with your site." />

  <div class="flex-1 overflow-y-auto">
    <div class="p-8" :class="isDirty ? 'pb-24' : ''">
      <BotProtectionSettings />

      <!-- Honeypot: Trapped IPs -->
      <SectionCard title="Trapped IPs" subtitle="Bots that hit the honeypot link. Unblock false positives." class="mt-6">
        <EmptyState v-if="honeypotEntries.length === 0" icon="i-carbon-bee" compact>
          No bots trapped yet.
        </EmptyState>

        <table v-else class="w-full text-sm">
          <thead>
            <tr class="text-left text-xs text-gray-400 uppercase tracking-wide border-b border-gray-100">
              <th class="pb-2 font-medium">IP Address</th>
              <th class="pb-2 font-medium">User Agent</th>
              <th class="pb-2 font-medium text-right">Hits</th>
              <th class="pb-2 font-medium">First Seen</th>
              <th class="pb-2 font-medium">Last Seen</th>
              <th class="pb-2 font-medium text-right">Actions</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="entry in honeypotEntries"
              :key="entry.ip"
              class="border-b border-gray-50 hover:bg-gray-50/50"
            >
              <td class="py-2.5 font-mono text-xs text-gray-600">{{ entry.ip }}</td>
              <td class="py-2.5 text-xs text-gray-500 max-w-xs truncate">{{ entry.user_agent }}</td>
              <td class="py-2.5 text-right text-gray-600">{{ entry.hits }}</td>
              <td class="py-2.5 text-xs text-gray-400">{{ formatTime(entry.first_seen) }}</td>
              <td class="py-2.5 text-xs text-gray-400">{{ formatTime(entry.last_seen) }}</td>
              <td class="py-2.5 text-right">
                <button
                  class="text-xs text-emerald-600 hover:text-emerald-700 bg-emerald-50 hover:bg-emerald-100 px-2 py-0.5 rounded border border-emerald-200"
                  @click="handleUnblock(entry.ip)"
                >Unblock</button>
              </td>
            </tr>
          </tbody>
        </table>
      </SectionCard>
    </div>
  </div>

  <!-- Sticky save footer -->
  <Transition name="save-footer">
    <div
      v-if="isDirty || saving || saveStatus === 'saved'"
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
          @click="discard()"
        >Discard</button>
        <button
          class="btn-primary"
          :disabled="saving || !isDirty"
          @click="save()"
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
