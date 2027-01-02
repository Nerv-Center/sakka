/**
 * Whether the page on screen holds work that the server does not have. Pages that know their unsaved changes report
 * them (`reportUnsavedWork`). On every page, text typed into a field counts until a save contains it. This is an
 * estimate for a warning: a switch that waits for Save on a page that reports nothing is not seen.
 */
import { getCurrentScope, onScopeDispose } from 'vue'

const reports = new Set<() => boolean>()
/** The fields typed into, and when that last happened, as `performance.now()` gives it. */
const typed = new Map<Element, number>()

/** Asks `isDirty` for the unsaved changes of the calling component until it unmounts. */
export function reportUnsavedWork(isDirty: () => boolean): void {
  reports.add(isDirty)
  if (getCurrentScope()) onScopeDispose(() => { reports.delete(isDirty) })
}

/** Controls that fire `input` without holding text. */
const NOT_TEXT = 'select,[type="checkbox"],[type="radio"],[type="range"],[type="color"],[type="file"]'
/** Fields that search or filter hold nothing to save. Mark one that is not `type="search"` with `data-search`. */
const SEARCHES = '[type="search"],[role="combobox"],[data-search],.cm-panel'

/** Fields whose value a page can send in another unit or time zone. */
const CONVERTED = '[type="number"],[type="date"],[type="time"],[type="datetime-local"],[inputmode="numeric"],[inputmode="decimal"]'

/** Listener for `input` events. */
export function noteTyping(event: Event): void {
  const field = event.target
  if (!(field instanceof Element) || field.matches(NOT_TEXT) || field.closest(SEARCHES)) return
  typed.set(field, performance.now())
}

/** Another page opened: what was typed on the last one is gone. */
export function forgetTypedText(): void {
  typed.clear()
}

/** What a field says apart from spaces and punctuation: a page may trim, split or slugify a text before it saves it. */
const letters = (text: string) => text.normalize('NFKC').toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '')

/** Every text and number in a JSON body, in order. */
function lettersOfBody(body: unknown): string {
  const found: string[] = []
  const collect = (value: unknown) => {
    if (typeof value === 'string' || typeof value === 'number') found.push(letters(String(value)))
    else if (typeof value === 'object' && value !== null) Object.values(value).forEach(collect)
  }
  try { collect(typeof body === 'string' ? JSON.parse(body) : null) } catch { /* Not JSON: it saved no typed text. */ }
  return found.join('')
}

/**
 * The server accepted a change sent at `sentAt` with this body. It saved the fields whose text the body contains. An
 * editor's text can be sent in another form and a number or a time converted, so any change counts as their save.
 */
export function typedTextSaved(sentAt: number, body: unknown): void {
  if (typed.size === 0) return
  const sent = lettersOfBody(body)
  for (const [field, typedAt] of typed) {
    if (typedAt > sentAt) continue
    const known = 'value' in field && !field.matches(CONVERTED)
    if (!known || sent.includes(letters(String(field.value)))) typed.delete(field)
  }
}

/** A field that was emptied, or is no longer on the page, holds no text that could be lost. */
function holdsText(field: Element): boolean {
  return field.isConnected && ('value' in field ? field.value !== '' : field.textContent !== '')
}

export function hasUnsavedWork(): boolean {
  return [...typed.keys()].some(holdsText) || [...reports].some(isDirty => isDirty())
}
