import type { Component } from 'vue'

export interface SettingsSection {
  id: string
  label: string
  icon?: string
  component: () => Promise<{ default: Component }>
}

export const settingsSections: SettingsSection[] = [
  {
    id: 'general',
    label: 'General',
    icon: 'i-carbon-settings',
    component: () => import('./GeneralSettings.vue'),
  },
  {
    id: 'git',
    label: 'Versions',
    icon: 'i-carbon-recently-viewed',
    component: () => import('./GitSettings.vue'),
  },
  {
    id: 'media',
    label: 'Media',
    icon: 'i-carbon-image',
    component: () => import('./MediaSettings.vue'),
  },
  {
    id: 'editor',
    label: 'Editor',
    icon: 'i-carbon-code',
    component: () => import('./EditorSettings.vue'),
  },
  {
    id: 'invitations',
    label: 'Invitations',
    icon: 'i-carbon-send-alt',
    component: () => import('./InvitationsSettings.vue'),
  },
  {
    id: 'crawlers',
    label: 'Crawler Defense',
    icon: 'i-carbon-security',
    component: () => import('./CrawlerDefenseSettings.vue'),
  },
]
