import { ref, shallowRef, computed, type Ref, type ShallowRef, type InjectionKey, inject, provide, onBeforeUnmount, onMounted } from 'vue'
import { onBeforeRouteLeave } from 'vue-router'
import { toErrorMessage } from '@/utils/error'

// ── Types ──

export interface SettingsSaveContext {
  /** Child tab registers its dirty state, save function, and optional discard function */
  register(isDirty: Ref<boolean>, saveFn: () => Promise<void>, discardFn?: () => Promise<void>): void
  /** Child tab unregisters (called on unmount) */
  unregister(): void
  /** Parent triggers save — calls the currently registered save fn */
  save(): void
  /** Parent triggers discard — reloads data without page reload */
  discard(): void
  /** Reactive state exposed to the footer */
  isDirty: Ref<boolean>
  saving: Ref<boolean>
  saveStatus: Ref<'idle' | 'saved' | 'error'>
  error: Ref<string>
}

export const settingsSaveKey: InjectionKey<SettingsSaveContext> = Symbol('settings-save')

// ── Provider (used by SettingsPage.vue) ──

export function provideSettingsSave(): SettingsSaveContext {
  // shallowRef keeps the inner Ref un-unwrapped at runtime; the cast is needed
  // because the conditional in shallowRef's overload distributes over unions,
  // incorrectly inferring Ref<boolean>|ShallowRef<null> instead of the intended
  // ShallowRef<Ref<boolean>|null>. The cast is safe: shallowRef(null) creates a
  // reactive container whose .value we immediately assign in register().
  const childDirty = shallowRef(null) as ShallowRef<Ref<boolean> | null>
  const childSave = ref<(() => Promise<void>) | null>(null)
  const childDiscard = ref<(() => Promise<void>) | null>(null)

  const saving = ref(false)
  const discarding = ref(false)
  const saveStatus = ref<'idle' | 'saved' | 'error'>('idle')
  const error = ref('')
  let timer: ReturnType<typeof setTimeout> | null = null

  const isDirty = computed(() => childDirty.value?.value ?? false)

  function register(dirty: Ref<boolean>, saveFn: () => Promise<void>, discardFn?: () => Promise<void>) {
    childDirty.value = dirty
    childSave.value = saveFn
    childDiscard.value = discardFn ?? null
    // Reset status when switching tabs
    saveStatus.value = 'idle'
    error.value = ''
  }

  function unregister() {
    childDirty.value = null
    childSave.value = null
    childDiscard.value = null
  }

  async function save() {
    const fn = childSave.value
    if (!fn) return
    saving.value = true
    error.value = ''
    saveStatus.value = 'idle'
    if (timer) clearTimeout(timer)
    try {
      await fn()
      saveStatus.value = 'saved'
      timer = setTimeout(() => { saveStatus.value = 'idle' }, 2000)
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'Save failed')
      saveStatus.value = 'error'
    } finally {
      saving.value = false
    }
  }

  async function discard() {
    const fn = childDiscard.value
    if (!fn) return
    discarding.value = true
    error.value = ''
    try {
      await fn()
      saveStatus.value = 'idle'
    } catch (e: unknown) {
      error.value = toErrorMessage(e, 'Failed to reload settings')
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

// ── Consumer (used by child settings tabs) ──

export function useSettingsSave(isDirty: Ref<boolean>, saveFn: () => Promise<void>, discardFn?: () => Promise<void>) {
  const ctx = inject(settingsSaveKey)
  if (!ctx) {
    // Fallback: not inside SettingsPage — shouldn't happen but be safe
    return
  }
  ctx.register(isDirty, saveFn, discardFn)
  onBeforeUnmount(() => ctx.unregister())
}
