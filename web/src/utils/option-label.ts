/** Display text for a select option that has no label of its own. */
const OPTION_LABELS: Record<string, string> = {
  compact: 'Compact',
  comfy: 'Comfortable',
  spacious: 'Spacious',
  'ui-monospace': 'Monospace',
}

export function optionLabel(value: string): string {
  return OPTION_LABELS[value] ?? value.charAt(0).toUpperCase() + value.slice(1)
}
