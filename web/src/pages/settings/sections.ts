import type { Component } from 'vue'

export interface SettingsSection {
  id: string
  /** Locale key of the page heading; shared with the shell sub-nav item that opens the page. */
  labelKey: string
  icon?: string
  component: () => Promise<{ default: Component }>
}

export const settingsSections: SettingsSection[] = [
  { id: 'identity', labelKey: 'kanri.shell.nav.views.identityLanguage', icon: 'i-carbon-identification', component: () => import('./IdentitySettings.vue') },
  { id: 'appearance', labelKey: 'kanri.shell.nav.views.appearance', icon: 'i-carbon-color-palette', component: () => import('./AppearanceSettings.vue') },
  { id: 'space-permissions', labelKey: 'kanri.shell.nav.views.spacePermissions', icon: 'i-carbon-unlocked', component: () => import('./SpacePermissionsSettings.vue') },
  {
    id: 'general',
    labelKey: 'kanri.shell.nav.views.general',
    icon: 'i-carbon-settings',
    component: () => import('./GeneralSettings.vue'),
  },
  {
    id: 'content',
    labelKey: 'kanri.shell.nav.views.publishing',
    icon: 'i-carbon-document',
    component: () => import('./ContentSettings.vue'),
  },
  {
    id: 'tag-lists',
    labelKey: 'tagLists.nav.tagLists',
    icon: 'i-carbon-tag-group',
    component: () => import('./TagListsSettings.vue'),
  },
  {
    id: 'branding',
    labelKey: 'kanri.shell.nav.views.branding',
    icon: 'i-carbon-star',
    component: () => import('./BrandingSettings.vue'),
  },
  {
    id: 'git',
    labelKey: 'kanri.shell.nav.views.versions',
    icon: 'i-carbon-recently-viewed',
    component: () => import('./GitSettings.vue'),
  },
  {
    id: 'media',
    labelKey: 'kanri.shell.nav.views.mediaProcessing',
    icon: 'i-carbon-image',
    component: () => import('./MediaSettings.vue'),
  },
  {
    id: 'integrations',
    labelKey: 'kanri.shell.nav.views.integrations',
    icon: 'i-carbon-api',
    component: () => import('./IntegrationsSettings.vue'),
  },
  {
    id: 'security',
    labelKey: 'kanri.shell.nav.views.authentication',
    icon: 'i-carbon-lock',
    component: () => import('./SecuritySettings.vue'),
  },
  {
    id: 'bot-protection',
    labelKey: 'kanri.shell.nav.views.botProtection',
    icon: 'i-carbon-bot',
    component: () => import('./BotProtectionSection.vue'),
  },
]
