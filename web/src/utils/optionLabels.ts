// Friendly labels for section/hero select option values, shared by the space
// Portal (PortalSurface) and the home Portal (HomeSectionsPage). Unmapped
// values fall back to the raw value, so other selects are unaffected.
export const OPTION_LABELS: Record<string, string> = {
  spaces: 'Feature blogs',
  recent: 'Recent posts',
  picked: 'Picked posts',
  transparent: 'Transparent',
  solid: 'Solid',
  behind: 'Behind hero',
  front: 'In front of hero',
}

export function optionLabel(v: string): string {
  return OPTION_LABELS[v] ?? v
}
