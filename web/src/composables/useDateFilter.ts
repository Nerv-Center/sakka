import { ref, computed, watch, unref } from 'vue'
import i18n from '@/i18n'

export interface DatePreset {
  value: string
  label: string
  /** Number of days for the cutoff (e.g. 7 for "Last 7 days") */
  days?: number
  /** 'within' = items within last N days (default), 'before' = items older than N days */
  mode?: 'within' | 'before'
}

const MS_PER_DAY = 86_400_000

/**
 * Headless composable for date preset + custom range filtering.
 *
 * Returns reactive state and a `matches(dateStr)` predicate.
 * Wire `preset` to an OptionSelect v-model, `customFrom`/`customTo`
 * to date inputs, and call `matches()` inside your filter computed.
 */
export function useDateFilter(presets: DatePreset[]) {
  const preset = ref('')
  const customFrom = ref('')
  const customTo = ref('')

  watch(preset, (val) => {
    if (val !== 'custom') {
      customFrom.value = ''
      customTo.value = ''
    }
  })

  const active = computed(() => !!preset.value)

  const label = computed<string | undefined>(() => {
    if (preset.value !== 'custom') return undefined
    if (!customFrom.value && !customTo.value) return 'Custom range'
    const fmt = (d: string) =>
      new Date(d + 'T00:00').toLocaleDateString(unref(i18n.global.locale), { month: 'short', day: 'numeric' })
    if (customFrom.value && customTo.value) return `${fmt(customFrom.value)} – ${fmt(customTo.value)}`
    if (customFrom.value) return `From ${fmt(customFrom.value)}`
    return `Until ${fmt(customTo.value)}`
  })

  /** Call from date input @change. Returns true when both dates are filled (range complete). */
  function applyCustomRange(): boolean {
    if (customFrom.value || customTo.value) {
      preset.value = 'custom'
    }
    return !!(customFrom.value && customTo.value)
  }

  /** Test whether a date string passes the current filter. */
  function matches(dateStr: string): boolean {
    if (!preset.value) return true

    const itemTime = new Date(dateStr).getTime()

    if (preset.value === 'custom') {
      if (customFrom.value && itemTime < new Date(customFrom.value + 'T00:00').getTime()) return false
      if (customTo.value && itemTime > new Date(customTo.value + 'T23:59:59').getTime()) return false
      return true
    }

    const def = presets.find(p => p.value === preset.value)
    if (!def?.days) return true
    const cutoff = Date.now() - def.days * MS_PER_DAY
    return def.mode === 'before' ? itemTime < cutoff : itemTime >= cutoff
  }

  function clear() {
    preset.value = ''
    customFrom.value = ''
    customTo.value = ''
  }

  return { preset, customFrom, customTo, label, active, presets, applyCustomRange, matches, clear }
}
