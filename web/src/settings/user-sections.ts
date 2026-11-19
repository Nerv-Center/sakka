/** The sections of the signed-in user's own settings page, in rail order. */
export const USER_SETTINGS_SECTIONS = [
  { id: 'profile', labelKey: 'editor.editorSettingsDialog.catProfile', icon: 'i-carbon-user' },
  { id: 'layout', labelKey: 'editor.editorSettingsDialog.catLayout', icon: 'i-carbon-template' },
  { id: 'editor', labelKey: 'editor.editorSettingsDialog.catEditor', icon: 'i-carbon-text-font' },
  { id: 'appearance', labelKey: 'editor.editorSettingsDialog.catAppearance', icon: 'i-carbon-color-palette' },
  { id: 'accessibility', labelKey: 'editor.editorSettingsDialog.catAccessibility', icon: 'i-carbon-accessibility' },
] as const

export type UserSettingsSectionId = typeof USER_SETTINGS_SECTIONS[number]['id']

export function isUserSettingsSectionId(value: unknown): value is UserSettingsSectionId {
  return USER_SETTINGS_SECTIONS.some(section => section.id === value)
}
