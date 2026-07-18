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
    id: 'content',
    label: 'Content',
    icon: 'i-carbon-document',
    component: () => import('./ContentSettings.vue'),
  },
  {
    id: 'branding',
    label: 'Branding',
    icon: 'i-carbon-star',
    component: () => import('./BrandingSettings.vue'),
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
    id: 'integrations',
    label: 'Integrations',
    icon: 'i-carbon-api',
    component: () => import('./IntegrationsSettings.vue'),
  },
  {
    id: 'security',
    label: 'Security',
    icon: 'i-carbon-lock',
    component: () => import('./SecuritySettings.vue'),
  },
  {
    id: 'bot-protection',
    label: 'Bot Protection',
    icon: 'i-carbon-bot',
    component: () => import('./BotProtectionSection.vue'),
  },
]
