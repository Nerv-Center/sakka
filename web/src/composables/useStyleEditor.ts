import { ref, computed, watch, onBeforeUnmount, type Ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { usePageLoad } from '@/composables/usePageLoad'
import { useSaveState } from '@/composables/useSaveState'
import { toErrorMessage } from '@/utils/error'

// The engine behind the card style editor, which also fits a section style.
// Both are a theme sub-resource keyed by a slug: a visual structure (slots)
// plus CSS, with a create/duplicate/edit flow, a debounced live preview, and
// dirty tracking.
//
// Everything that differs between a card and a section is CSS policy, captured
// in a `StyleCssModel`: a card keeps a managed dimensions block separate from
// the hand-written CSS (compose/split round-trip) and targets `.space-card--`;
// a section stores its CSS verbatim and rekeys `.section--` selectors. The model
// owns `userCss` (and, for a card, its dimensions) so this engine stays CSS-blind.

const BUILTIN_SLUG = 'vanilla-base'

export interface StyleSpec<Slot> {
  style: string
  slots: Slot[]
}

/** The per-kind CSS strategy. Owns the editable CSS (and any extra state, like a
 *  card's dimensions); every method is keyed so the engine never touches CSS. */
export interface StyleCssModel {
  /** The hand-written CSS bound to the CSS editor. */
  userCss: Ref<string>
  /** Populate the editor CSS from a freshly fetched payload (or '' for blank). */
  applyLoaded(loadedCss: string): void
  /** Revert the editor CSS to a baseline snapshot, re-keyed for the live view. */
  restore(baseCss: string, fromKey: string, toKey: string): void
  /** The CSS to persist / preview / snapshot, keyed to `toKey`. */
  forKey(fromKey: string, toKey: string): string
  /** Rewrite the editor CSS selectors from one key to another, in place. */
  rekey(fromKey: string, toKey: string): void
  /** A guard run before save (e.g. reject managed markers); null = OK. */
  validateForSave(): string | null
  /** After a successful save, fold the persisted CSS back into the editor. */
  syncToSaved(savedCss: string): void
}

export interface StyleEditorConfig<Spec extends StyleSpec<Slot>, Slot> {
  /** The thing being edited, for error copy: 'card' | 'section'. */
  noun: string
  /** The theme sub-resource path for post-save navigation: 'cards' | 'sections'. */
  routeBase: string
  /** A fresh blank spec (single default slot). */
  blankSpec(): Spec
  api: {
    get(slug: string, key: string): Promise<{ spec: Spec; css: string }>
    put(slug: string, key: string, body: { spec: Spec; css: string }): Promise<unknown>
    preview(slug: string, key: string, body: { spec: Spec; css: string }): Promise<string>
  }
  css: StyleCssModel
}

export function useStyleEditor<Spec extends StyleSpec<Slot>, Slot>(
  config: StyleEditorConfig<Spec, Slot>,
) {
  const { css } = config
  const route = useRoute()
  const router = useRouter()

  // Reactive route identity — derived from the live route, NOT captured once.
  // Vue Router reuses this component across a same-route param change (saving a
  // new style replaces the `new` key with the saved one); reading these once in
  // setup would leave the editor stuck in "create" mode until a hard reload.
  const slug = computed(() => route.params.slug as string)
  const keyParam = computed(() => route.params.key as string)
  const fromQuery = computed(() => route.query.from as string | undefined)
  const isNew = computed(() => keyParam.value === 'new')

  const activeGroup = ref('structure')
  // The Style panel uses a wide editor-beside-preview split, so its config lives
  // in the preview area, not the side rail. Suppress the side panel there.
  const styleActive = computed(() => activeGroup.value === 'style')

  const loadError = ref('')
  const newKey = ref('')
  const spec = ref(config.blankSpec()) as Ref<Spec>
  // The selected structure zone (drives the inline config + the labelled overlay
  // highlighting the matching region on the preview).
  const selectedZone = ref<number | null>(null)
  // Save baseline (slots + css), serialized — drives dirty tracking + Reset.
  const baseline = ref('')

  const { saving, saveStatus, error: saveError, save: doSave } = useSaveState()

  // The key actually used for API calls and preview URLs.
  const effectiveKey = computed(() => (isNew.value ? newKey.value.trim() : keyParam.value))
  // Built-in slug detection — the API returns 403 on write; surface proactively.
  const isBuiltin = computed(() => slug.value === BUILTIN_SLUG)

  // ── Live preview ───────────────────────────────────────────────────────────
  // `keyedTo` tracks the key the editor CSS selectors currently target: the
  // edited style's own key, the SOURCE key on a fresh duplicate, or the temp
  // `preview` key for a blank style. The preview renders under the typed key,
  // falling back to `keyedTo` — so a duplicate previews STYLED immediately
  // (CSS + preview agree on the source key) before any key is typed.
  const keyedTo = ref('preview')
  const previewKey = computed(() => effectiveKey.value || keyedTo.value)
  const previewCss = computed(() => css.forKey(keyedTo.value, previewKey.value))
  const previewHtml = ref('')
  const previewError = ref('')

  // The preview frame auto-sizes to the rendered output so it never scrolls; its
  // height varies with content, so a fixed frame would clip or scroll. The srcdoc
  // is same-origin, so we read its content height on load (and after it settles).
  const previewHeight = ref(420)
  function onPreviewLoad(e: Event) {
    const iframe = e.target as HTMLIFrameElement | null
    const measure = () => {
      try {
        const body = iframe?.contentDocument?.body
        if (!body) return
        // Measure the BODY, not documentElement: the root's scrollHeight is
        // clamped to at least the iframe's viewport, so sizing the frame from it
        // ratchets — it could grow but never shrink. The body is auto-height, so
        // it reports the true content height in both directions.
        const h = body.scrollHeight
        if (h > 0) previewHeight.value = Math.min(700, Math.max(180, h + 8))
      } catch { /* cross-origin — never for srcdoc, but stay safe */ }
    }
    // Layout settles in stages (inlined CSS, then aspect-ratio media): measure on
    // load, next frame, and once more after a beat to catch the final height.
    measure()
    requestAnimationFrame(measure)
    setTimeout(measure, 150)
  }

  // When a real key is typed (or changed), rewrite the CSS selectors from the key
  // they currently target to the new one, so the rules keep matching what the
  // preview renders. Only fires for a non-empty key — a blank style keeps the
  // `preview` fallback until the author commits to a key.
  watch(effectiveKey, (next) => {
    if (next && next !== keyedTo.value) {
      css.rekey(keyedTo.value, next)
      keyedTo.value = next
    }
  })

  // Debounced live render: POST the in-progress {key, spec, css} ~250ms after the
  // last change and show the returned page. A brand-new style previews too.
  let previewTimer: ReturnType<typeof setTimeout> | undefined
  async function renderPreview() {
    const key = previewKey.value
    try {
      const html = await config.api.preview(slug.value, key, {
        spec: { ...spec.value, style: key, slots: spec.value.slots },
        css: previewCss.value,
      })
      previewHtml.value = html
      previewError.value = ''
    } catch (e) {
      previewError.value = e instanceof Error ? e.message : 'Preview failed'
    }
  }
  function schedulePreview() {
    if (previewTimer) clearTimeout(previewTimer)
    previewTimer = setTimeout(renderPreview, 250)
  }
  // Re-render whenever the structure, composed CSS, or key changes.
  watch(
    () => [JSON.stringify(spec.value.slots), previewCss.value, previewKey.value],
    schedulePreview,
  )
  onBeforeUnmount(() => { if (previewTimer) clearTimeout(previewTimer) })

  // Key validation: [A-Za-z0-9_-], 1–64 chars.
  function validateKey(k: string): string | null {
    if (!k) return 'Key is required.'
    if (!/^[A-Za-z0-9_-]{1,64}$/.test(k)) {
      return 'Key must be 1–64 characters: letters, digits, underscore, or hyphen.'
    }
    return null
  }
  const keyError = computed(() => (isNew.value ? validateKey(newKey.value.trim()) : null))

  // Serialized snapshot of the persistable content (slots + css), keyed to the
  // effective key for a stable comparison across the blank-style `preview`
  // fallback. Baseline is set from this on load; dirty = snapshot !== baseline.
  const snapshot = computed(() =>
    JSON.stringify({
      slots: spec.value.slots,
      css: css.forKey(keyedTo.value, effectiveKey.value || keyedTo.value),
    }),
  )
  const isDirty = computed(() => {
    if (isBuiltin.value) return false
    // A new style is saveable as soon as it has a valid key (even a bare
    // duplicate); once saved, isNew flips and dirty tracks edits vs the baseline.
    if (isNew.value) return !keyError.value
    return snapshot.value !== baseline.value
  })

  // ── Load (factored so a route-param change can re-run it) ────────────────────
  async function load() {
    // The key the loaded CSS selectors target: the edited style's own key, or the
    // source key on a duplicate. A blank new style loads no CSS, so its selectors
    // start at the temp `preview` key the editor previews under.
    let sourceKey = 'preview'
    if (!isNew.value) {
      const payload = await config.api.get(slug.value, keyParam.value)
      spec.value = { ...payload.spec }
      css.applyLoaded(payload.css)
      sourceKey = keyParam.value
    } else if (fromQuery.value) {
      const payload = await config.api.get(slug.value, fromQuery.value)
      spec.value = { ...payload.spec }
      css.applyLoaded(payload.css)
      sourceKey = fromQuery.value
    } else {
      // A blank new style (no ?from): reset to the default single slot so a
      // navigation in from another style doesn't carry its structure over.
      spec.value = config.blankSpec()
      css.applyLoaded('')
    }
    // The loaded selectors target the source key as-is — DON'T rewrite them here.
    // A fresh duplicate keeps targeting the source key and previews under it
    // (styled immediately); the rekey happens only once the author commits to a
    // new key. Edit mode's source key IS the style's key.
    keyedTo.value = sourceKey
    selectedZone.value = null
    baseline.value = snapshot.value
    // Kick off the live render (the change-watchers fire only on later edits).
    renderPreview()
  }
  const { loading } = usePageLoad(load, loadError)

  // Vue Router REUSES this component across a same-route param change, so going
  // from …/a to …/b would otherwise keep `a`'s state under `b`'s key. Reload on a
  // genuine key change — but skip the save-driven new→saved-key transition: there
  // the editor is committing in place (the data is already correct), and
  // reloading would refetch + flash. `savedKey` is set by save() before it navigates.
  let savedKey = ''
  watch(keyParam, async (next, prev) => {
    if (next === prev || next === savedKey) {
      savedKey = ''
      return
    }
    newKey.value = ''
    try {
      await load()
    } catch (e) {
      loadError.value = toErrorMessage(e, `Could not load ${config.noun}. Reload the page to try again.`)
    }
  })

  // ── Save ─────────────────────────────────────────────────────────────────────
  function save() {
    if (isBuiltin.value) return
    if (isNew.value) {
      const err = validateKey(newKey.value.trim())
      if (err) {
        saveError.value = err
        return
      }
    }
    const guard = css.validateForSave()
    if (guard) {
      saveError.value = guard
      return
    }
    doSave(async () => {
      const k = effectiveKey.value
      // keyedTo equals k here (the effectiveKey watch has flushed before this
      // click), so forKey produces the CSS targeted at the saved key.
      const savedCss = css.forKey(keyedTo.value, k)
      await config.api.put(slug.value, k, {
        spec: { ...spec.value, style: k, slots: spec.value.slots },
        css: savedCss,
      })
      css.syncToSaved(savedCss)
      baseline.value = snapshot.value
      if (isNew.value) {
        savedKey = k
        await router.replace(
          `/admin/themes/${slug.value}/${config.routeBase}/${encodeURIComponent(k)}`,
        )
      }
    })
  }

  // Reset reverts unsaved edits (slots + css back to the baseline).
  function reset() {
    const base = JSON.parse(baseline.value) as { slots: Slot[]; css: string }
    spec.value = { ...spec.value, slots: base.slots }
    // The baseline css is keyed to the effective key; re-target it to whatever the
    // editor currently previews under so the live preview stays styled.
    css.restore(base.css, effectiveKey.value || keyedTo.value, keyedTo.value)
    selectedZone.value = null
  }

  function refreshPreview() {
    renderPreview()
  }
  function updateSlots(s: Slot[]) {
    spec.value = { ...spec.value, slots: s }
  }

  return {
    // route identity + mode
    slug, keyParam, isNew, effectiveKey, isBuiltin,
    // editor UI
    activeGroup, styleActive,
    // create-flow key field
    newKey, keyError,
    // content
    spec, selectedZone, updateSlots, userCss: css.userCss,
    // live preview
    previewHtml, previewError, previewHeight, onPreviewLoad,
    // status
    loading, loadError, saveError, saving, saveStatus, isDirty,
    // actions
    save, reset, refreshPreview,
  }
}
