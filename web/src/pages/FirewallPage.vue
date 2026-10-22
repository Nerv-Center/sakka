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
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import PageHeader from '@/components/ui/PageHeader.vue'
import DashboardTab from '@/firewall/DashboardTab.vue'
import RulesTab from '@/firewall/RulesTab.vue'
import AutomatedTab from '@/firewall/AutomatedTab.vue'

const { t } = useI18n()
const route = useRoute()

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

// Tab <-> panel ARIA pairing. The three tabs are real navigation (their own
// deep-linkable URLs via RouterLink, not a JS-driven tab widget), and share
// one panel container that swaps its content by route — so `PANEL_ID` is a
// single fixed id every tab's aria-controls points at, and `tabDomId` is the
// one id each tab carries, reused by the panel's aria-labelledby for
// whichever tab is currently active.
const PANEL_ID = 'fw-tabpanel'

function tabDomId(id: FwTab): string {
  return `fw-tab-${id}`
}
</script>

<template>
  <PageHeader :title="t('pages.firewallPage.title')" :subtitle="t('pages.firewallPage.subtitle')" />

  <div class="flex-1 overflow-y-auto">
    <nav class="fw-tabs" role="tablist" :aria-label="t('pages.firewallPage.title')">
      <RouterLink
        v-for="tab in TABS" :key="tab.id"
        :to="tab.to"
        :id="tabDomId(tab.id)"
        :data-testid="`fw-tab-${tab.id}`"
        role="tab"
        :aria-selected="activeTab === tab.id"
        :aria-controls="PANEL_ID"
        class="fw-tab"
        :class="{ 'fw-tab--active': activeTab === tab.id }"
      >{{ t(tab.labelKey) }}</RouterLink>
    </nav>

    <div :id="PANEL_ID" class="p-8" role="tabpanel" :aria-labelledby="tabDomId(activeTab)">
      <DashboardTab v-if="activeTab === 'dashboard'" />
      <RulesTab v-else-if="activeTab === 'rules'" />
      <AutomatedTab v-else-if="activeTab === 'automated'" />
    </div>
  </div>
</template>

<style scoped>
/* Same tab-strip idiom as components/editor/EditorTabStrip.vue (underline on
   the active tab, admin-accent colour), adapted from that toolbar layout to
   a plain top-of-page nav row. */
.fw-tabs {
  background: var(--admin-surface);
  border-bottom: 1px solid var(--admin-border);
  padding: 0 32px;
  display: flex;
  /* A 320 px screen has no room for all three tabs at this padding; the
     last one moves to a second row instead of being cut off. */
  flex-wrap: wrap;
  column-gap: 26px;
}
.fw-tab {
  padding: 10px 4px 9px;
  color: var(--admin-muted);
  border-bottom: 2px solid transparent;
  text-decoration: none;
  font-size: 0.8rem;
  font-weight: 600;
  cursor: pointer;
  white-space: nowrap;
}
.fw-tab:hover:not(.fw-tab--active) {
  color: var(--admin-fg);
}
.fw-tab--active {
  color: var(--admin-accent);
  border-bottom-color: var(--admin-accent);
}
/* The page scroll clips the tab strip's top edge, so the focus ring is drawn inside the tab. */
.fw-tab:focus-visible { outline: 2px solid var(--admin-focus-ring, var(--admin-accent)); outline-offset: -2px; }
</style>
