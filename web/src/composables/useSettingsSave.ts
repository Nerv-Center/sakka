import { ref, shallowReactive, computed, type Ref, type InjectionKey, inject, provide, onBeforeUnmount, onMounted } from 'vue'
import { onBeforeRouteLeave } from 'vue-router'
import { toErrorMessage } from '@/utils/error'

// ── Types ──

export interface SettingsSaveContext {
  /** A child registers its dirty state, save function, and optional discard function under a unique id. */
  register(id: symbol, isDirty: Ref<boolean>, saveFn: () => Promise<void>, discardFn?: () => Promise<void>): void
  /** A child unregisters (called on unmount) */
  unregister(id: symbol): void
  /** Parent triggers save — awaits every dirty child's save fn, sequentially */
  save(): void
  /** Parent triggers discard — reloads every dirty child's data without a page reload */
  discard(): void
  /** Reactive state exposed to the footer */
  isDirty: Ref<boolean>
  saving: Ref<boolean>
  saveStatus: Ref<'idle' | 'saved' | 'error'>
  error: Ref<string>
}

export const settingsSaveKey: InjectionKey<SettingsSaveContext> = Symbol('settings-save')

interface RegisteredChild {
  dirty: Ref<boolean>
  save: () => Promise<void>
  discard?: () => Promise<void>
}

// ── Provider (used by SettingsPage.vue, BotProtectionPage.vue, kanri's SettingsPanel.vue) ──

export function provideSettingsSave(): SettingsSaveContext {
  // shallowReactive so structural changes (register/unregister) invalidate
  // anything that iterates the map, while stored entries stay UN-proxied.
  // A deep reactive(Map) auto-unwraps a Ref stored as an object property on
  // .get() — entry.dirty would silently become the already-unwrapped
  // boolean, so entry.dirty.value reads `.value` off a primitive and always
  // yields undefined, permanently breaking isDirty. shallowReactive returns
  // entries exactly as stored, so entry.dirty stays the real Ref and its own
  // reactivity does the rest. (Verified with a standalone Vue repro before
  // relying on it here — this is not a guess.)
  const children = shallowReactive(new Map<symbol, RegisteredChild>())

  const saving = ref(false)
  const discarding = ref(false)
  const saveStatus = ref<'idle' | 'saved' | 'error'>('idle')
  const error = ref('')
  let timer: ReturnType<typeof setTimeout> | null = null

  const isDirty = computed(() => {
    for (const child of children.values()) {
      if (child.dirty.value) return true
    }
    return false
  })

  function register(id: symbol, dirty: Ref<boolean>, saveFn: () => Promise<void>, discardFn?: () => Promise<void>) {
    children.set(id, { dirty, save: saveFn, discard: discardFn })
    // Reset status on registration (e.g. a RouterView tab swap mounting its
    // new child) so a stale saved/error flash doesn't bleed into the new view.
    saveStatus.value = 'idle'
    error.value = ''
  }

  function unregister(id: symbol) {
    children.delete(id)
  }

  async function save() {
    const dirtyChildren = [...children.values()].filter(c => c.dirty.value)
    if (dirtyChildren.length === 0) return
    saving.value = true
    error.value = ''
    saveStatus.value = 'idle'
    if (timer) clearTimeout(timer)
    // Every dirty child is attempted, even after an earlier one rejects —
    // only the FIRST error message surfaces, so one broken section never
    // silently blocks another section's save.
    let firstError: string | null = null
    try {
      for (const child of dirtyChildren) {
        try {
          await child.save()
        } catch (e: unknown) {
          firstError ??= toErrorMessage(e, 'Save failed')
        }
      }
      if (firstError !== null) {
        error.value = firstError
        saveStatus.value = 'error'
      } else {
        saveStatus.value = 'saved'
        timer = setTimeout(() => { saveStatus.value = 'idle' }, 2000)
      }
    } finally {
      saving.value = false
    }
  }

  async function discard() {
    const dirtyChildren = [...children.values()].filter(c => c.dirty.value && c.discard)
    if (dirtyChildren.length === 0) return
    discarding.value = true
    error.value = ''
    let firstError: string | null = null
    try {
      for (const child of dirtyChildren) {
        try {
          await child.discard!()
        } catch (e: unknown) {
          firstError ??= toErrorMessage(e, 'Failed to reload settings')
        }
      }
      if (firstError !== null) {
        error.value = firstError
      } else {
        saveStatus.value = 'idle'
      }
    } finally {
      discarding.value = false
    }
  }

  // Browser tab close / external navigation guard
  function beforeUnloadHandler(e: BeforeUnloadEvent) {
    if (isDirty.value) {
      e.preventDefault()
    }
  }

  onMounted(() => {
    window.addEventListener('beforeunload', beforeUnloadHandler)
  })

  onBeforeUnmount(() => {
    if (timer) clearTimeout(timer)
    window.removeEventListener('beforeunload', beforeUnloadHandler)
  })

  // Vue Router guard — leaving /settings entirely
  onBeforeRouteLeave(() => {
    if (isDirty.value) {
      return window.confirm('You have unsaved changes. Leave without saving?')
    }
  })

  const ctx: SettingsSaveContext = { register, unregister, save, discard, isDirty, saving, saveStatus, error }
  provide(settingsSaveKey, ctx)
  return ctx
}

// ── Consumer (used by child settings tabs / surfaces) ──

export function useSettingsSave(isDirty: Ref<boolean>, saveFn: () => Promise<void>, discardFn?: () => Promise<void>) {
  const ctx = inject(settingsSaveKey)
  if (!ctx) {
    // Fallback: not inside a provider — shouldn't happen but be safe
    return
  }
  // Each consumer owns a private id so N concurrent children (e.g. kanri's
  // SettingsSurface + PresentationSection, mounted together) can register
  // without clobbering each other; a single child (SettingsPage tabs via
  // RouterView, BotProtectionPage) is just the N=1 case.
  const id = Symbol('settings-save-child')
  ctx.register(id, isDirty, saveFn, discardFn)
  onBeforeUnmount(() => ctx.unregister(id))
}
