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
    label: 'Git',
    icon: 'i-carbon-logo-github',
    component: () => import('./GitSettings.vue'),
  },
]
