import type { Component } from 'vue'

export interface SettingsSection {
  id: string
  label: string
  icon?: string
  component: () => Promise<{ default: Component }>
}

export const settingsSections: SettingsSection[] = [
  {
    id: 'site',
    label: 'Site',
    icon: 'i-carbon-settings',
    component: () => import('./SiteSettings.vue'),
  },
  {
    id: 'preferences',
    label: 'Preferences',
    icon: 'i-carbon-settings-adjust',
    component: () => import('./PreferencesSettings.vue'),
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
    label: 'Bot Protection',
    icon: 'i-carbon-bot',
    component: () => import('./BotProtectionSettings.vue'),
  },
  {
    id: 'custom',
    label: 'Custom Code',
    icon: 'i-carbon-terminal',
    component: () => import('./CustomSettings.vue'),
  },
]
