<script setup lang="ts">
/**
 * /admin/firewall (dashboard, default) · /admin/firewall/rules ·
 * /admin/firewall/automated — one page component for all three tabs
 * (router/index.ts points all three child routes at this same component,
 * distinguished by `route.meta.fwTab`). This file is only the shell:
 * PageHeader, the tab bar, and a switch over which tab body to render. Each
 * tab owns its own data-fetching and state.
 */
import { computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import PageHeader from '@/components/ui/PageHeader.vue'
import TabBar from '@/components/ui/TabBar.vue'
import DashboardTab from '@/firewall/DashboardTab.vue'
import RulesTab from '@/firewall/RulesTab.vue'
import AutomatedTab from '@/firewall/AutomatedTab.vue'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()

type FwTab = 'dashboard' | 'rules' | 'automated'

const activeTab = computed<FwTab>(() => {
  const tab = route.meta.fwTab
  return tab === 'rules' || tab === 'automated' ? tab : 'dashboard'
})

const TABS: { id: FwTab; to: string; labelKey: string }[] = [
  { id: 'dashboard', to: '/admin/firewall', labelKey: 'pages.firewallPage.tabDashboard' },
  { id: 'rules', to: '/admin/firewall/rules', labelKey: 'pages.firewallPage.tabRules' },
  { id: 'automated', to: '/admin/firewall/automated', labelKey: 'pages.firewallPage.tabAutomated' },
]

// Tab <-> panel ARIA pairing. Each tab has its own deep-linkable URL; choosing one
// navigates to it. The three tabs share one panel container that swaps its content by route — so `PANEL_ID` is a
// single fixed id every tab's aria-controls points at, and `tabDomId` is the
// one id each tab carries, reused by the panel's aria-labelledby for
// whichever tab is currently active.
const PANEL_ID = 'fw-tabpanel'

function tabDomId(id: FwTab): string {
  return `fw-tab-${id}`
}

const tabs = computed(() => TABS.map(tab => ({
  id: tab.id, label: t(tab.labelKey), domId: tabDomId(tab.id), to: tab.to, testId: `fw-tab-${tab.id}`, controls: PANEL_ID,
})))

function openTab(id: string) {
  const tab = TABS.find(candidate => candidate.id === id)
  if (tab && tab.to !== route.path) void router.push(tab.to)
}
</script>

<template>
  <PageHeader :title="t('pages.firewallPage.title')" />

  <div class="flex-1 overflow-y-auto">
    <div class="fw-tabs">
      <TabBar :model-value="activeTab" :tabs="tabs" :label="t('pages.firewallPage.title')" @update:model-value="openTab" />
    </div>

    <div :id="PANEL_ID" class="p-8" role="tabpanel" :aria-labelledby="tabDomId(activeTab)">
      <DashboardTab v-if="activeTab === 'dashboard'" />
      <RulesTab v-else-if="activeTab === 'rules'" />
      <AutomatedTab v-else-if="activeTab === 'automated'" />
    </div>
  </div>
</template>

<style scoped>
.fw-tabs { background: var(--admin-surface); padding: 0 32px; }
</style>
