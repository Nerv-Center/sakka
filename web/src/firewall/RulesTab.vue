<script setup lang="ts">
/**
 * Firewall / Rules — the unified, always-enforced manual list (allowlist +
 * blocklist merged into one recency-sorted view). All data-fetch/merge/
 * pagination logic lives in useFirewallRules.ts; this component only wires
 * it to the UI and owns the optimistic mutate-before-await/revert-in-catch
 * sequencing for each row action, the same idiom DashboardTab.vue uses for
 * its master switch.
 */
import { ref, computed, nextTick, onMounted, onUnmounted, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import Badge from '@/components/ui/Badge.vue'
import IconButton from '@/components/ui/IconButton.vue'
import BaseModal from '@/components/ui/BaseModal.vue'
import SegmentedControl, { type SegmentOption } from '@/components/ui/SegmentedControl.vue'
import { removeAllowlist, removeBlocklist } from '@/api/client'
import {
  useFirewallRules, flipVerdict, entryToRule, RevertFailedError,
  type FirewallRule, type RuleFilter, type RuleVerdict,
} from './useFirewallRules'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()

const {
  rules, totals, loadedCount, exhausted, filter, loading, error,
  loadMore, addRule, insertRule, removeRule,
} = useFirewallRules()

onMounted(() => { void loadMore() })

// ── Search (client-side, over already-loaded rows only — see brief) ────────

const searchQuery = ref('')
const searchInputRef = ref<HTMLInputElement | null>(null)

const visibleRules = computed<FirewallRule[]>(() => {
  const q = searchQuery.value.trim().toLowerCase()
  if (!q) return rules.value
  return rules.value.filter(r => r.ip.toLowerCase().includes(q) || r.note.toLowerCase().includes(q))
})

const emptyMessage = computed(() => {
  if (searchQuery.value.trim()) return t('pages.firewallPage.rules.emptySearch')
  if (filter.value !== 'all') return t('pages.firewallPage.rules.emptyFiltered')
  return t('pages.firewallPage.rules.empty')
})

// ── Verdict filter (All | Allow | Block) ────────────────────────────────────

const filterOptions = computed<SegmentOption[]>(() => [
  { value: 'all', label: t('pages.firewallPage.rules.filterAll') },
  { value: 'allow', label: t('pages.firewallPage.rules.filterAllow') },
  { value: 'block', label: t('pages.firewallPage.rules.filterBlock') },
])

function setFilter(value: string) {
  if (value === 'all' || value === 'allow' || value === 'block') filter.value = value as RuleFilter
}

const filterTotal = computed(() => {
  if (filter.value === 'allow') return totals.value.allow
  if (filter.value === 'block') return totals.value.block
  return totals.value.allow + totals.value.block
})

const groupLabel = computed(() => t('pages.firewallPage.rules.groupLabel', { n: totals.value.allow + totals.value.block }))

function verdictLabel(v: RuleVerdict): string {
  return v === 'allow' ? t('pages.firewallPage.rules.verdictAllow') : t('pages.firewallPage.rules.verdictBlock')
}

// ── '/' focuses search ──────────────────────────────────────────────────────
//
// Keep the local search shortcut out of editors and open dialogs.

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false
  if (target.isContentEditable) return true
  return target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.tagName === 'SELECT'
}

function onKeydown(event: KeyboardEvent) {
  if (event.defaultPrevented || addModalOpen.value || event.key !== '/') return
  if (event.ctrlKey || event.metaKey || event.altKey) return
  if (isEditableTarget(event.target)) return
  if (!searchInputRef.value) return
  event.preventDefault()
  searchInputRef.value.focus()
}

onMounted(() => document.addEventListener('keydown', onKeydown))
onUnmounted(() => document.removeEventListener('keydown', onKeydown))

// ── Scroll-bottom sentinel (IntersectionObserver) ───────────────────────────

const scrollEl = ref<HTMLElement | null>(null)
const sentinelEl = ref<HTMLElement | null>(null)
let observer: IntersectionObserver | null = null

watch(sentinelEl, (el) => {
  if (observer) {
    observer.disconnect()
    observer = null
  }
  if (!el || typeof IntersectionObserver === 'undefined') return
  observer = new IntersectionObserver((entries) => {
    if (entries.some(e => e.isIntersecting)) void loadMore()
  }, { root: scrollEl.value, rootMargin: '160px' })
  observer.observe(el)
}, { flush: 'post' })

onUnmounted(() => {
  if (observer) observer.disconnect()
})

// ── Row actions — optimistic mutate-before-await, revert-in-catch ──────────
// Same idiom as DashboardTab.vue's toggleMaster. `pendingIps` blocks a
// second action on the SAME row (by ip, which stays stable across a flip
// even though id/verdict don't) while one is already in flight.

const pendingIps = ref(new Set<string>())
function markPending(ip: string) { pendingIps.value = new Set(pendingIps.value).add(ip) }
function clearPending(ip: string) {
  const next = new Set(pendingIps.value)
  next.delete(ip)
  pendingIps.value = next
}

const rowActionError = ref('')

// One error banner (fw-action-error, per the testid list) covers both a
// failed loadMore() — the composable's own `error`, set on initial load or
// a lazy-load window — and a failed row action. Load failures take display
// priority since they mean the page itself couldn't get data; dismissing
// clears whichever is currently showing.
const displayedError = computed(() => error.value || rowActionError.value)
function dismissError() {
  error.value = ''
  rowActionError.value = ''
}

async function onFlip(rule: FirewallRule) {
  if (pendingIps.value.has(rule.ip)) return
  rowActionError.value = ''
  markPending(rule.ip)

  const newVerdict: RuleVerdict = rule.verdict === 'block' ? 'allow' : 'block'

  // The optimistic row needs an id that can't collide with a real row
  // already sitting in the TARGET cache: allow.id and block.id come from two
  // independently-autoincrementing tables, so a coincidental cross-table id
  // match (e.g. allow id 5 and block id 5 both genuinely existing) is
  // expected, not a corner case. insertRule() only dedupes by id, so reusing
  // rule.id verbatim across the table boundary would risk silently no-oping
  // the optimistic insert whenever it collided. Negating it guarantees no
  // clash with any real (always-positive) server id in either cache — but
  // only while it stays negative. On success below the placeholder is
  // replaced with the server's real id, so `rule.id` going into any LATER
  // flip of the same row is always a genuine positive id again, and negating
  // it stays safe indefinitely. Without that reconciliation, flipping the
  // same row back would compute -(-id) = the original positive id, which
  // could by then collide with a real, unrelated row already loaded into
  // that table's cache.
  const optimistic: FirewallRule = { ...rule, id: -rule.id, verdict: newVerdict }
  removeRule(rule.id, rule.verdict)
  insertRule(optimistic)

  try {
    const serverEntity = await flipVerdict(rule)
    removeRule(optimistic.id, optimistic.verdict)
    insertRule(entryToRule(serverEntity, newVerdict))
  } catch (e) {
    removeRule(optimistic.id, optimistic.verdict)
    if (e instanceof RevertFailedError) {
      // addBlocklist failed AND the automatic re-add-to-allow revert ALSO
      // failed — removeAllowlist already succeeded, so the rule is now in
      // NEITHER table server-side. Restoring it to the allow list here
      // would misrepresent that; leave it removed and say so plainly.
      rowActionError.value = t('pages.firewallPage.rules.actionErrorFlipRevertFailed', { ip: rule.ip })
    } else {
      insertRule(rule)
      rowActionError.value = toErrorMessage(e, t('pages.firewallPage.rules.actionErrorFlip'))
    }
  } finally {
    clearPending(rule.ip)
  }
}

async function onRemove(rule: FirewallRule) {
  if (pendingIps.value.has(rule.ip)) return
  rowActionError.value = ''
  markPending(rule.ip)

  removeRule(rule.id, rule.verdict)

  try {
    if (rule.verdict === 'allow') await removeAllowlist(rule.ip)
    else await removeBlocklist(rule.ip)
  } catch (e) {
    insertRule(rule)
    rowActionError.value = toErrorMessage(e, t('pages.firewallPage.rules.actionErrorRemove'))
  } finally {
    clearPending(rule.ip)
  }
}

// ── Add-rule modal (commit-only — see useFirewallRules.addRule doc) ────────

const addModalOpen = ref(false)
const addIp = ref('')
const addNote = ref('')
const addVerdict = ref<RuleVerdict>('block')
const adding = ref(false)
const addError = ref('')

const addFormId = useId()
const addErrorRef = ref<HTMLElement | null>(null)
const addCommitLabel = computed(() => t(adding.value
  ? 'pages.firewallPage.rules.modalCommitting'
  : addVerdict.value === 'allow'
    ? 'pages.firewallPage.rules.modalCommitAllow'
    : 'pages.firewallPage.rules.modalCommitBlock'))

function openAddModal() {
  addIp.value = ''
  addNote.value = ''
  addVerdict.value = 'block'
  addError.value = ''
  addModalOpen.value = true
}

function closeAddModal() {
  if (adding.value) return
  addModalOpen.value = false
}

const canCommitAdd = computed(() => addIp.value.trim() !== '' && !adding.value)

async function commitAdd() {
  const ip = addIp.value.trim()
  if (!ip || adding.value) return
  adding.value = true
  addError.value = ''
  try {
    await addRule(ip, addNote.value.trim(), addVerdict.value)
    addModalOpen.value = false
  } catch (e) {
    addError.value = toErrorMessage(e, t('pages.firewallPage.rules.actionErrorAdd'))
    await nextTick()
    addErrorRef.value?.focus()
  } finally {
    adding.value = false
  }
}
</script>

<template>
  <div class="rules-tab">
    <ErrorBanner v-if="displayedError" data-testid="fw-action-error" :message="displayedError" @dismiss="dismissError" />

    <div class="rules-label" data-testid="fw-rules-total">{{ groupLabel }}</div>

    <div class="rules-card">
      <div class="rules-head">
        <button type="button" class="btn-secondary rules-add-btn" data-testid="fw-rule-add" @click="openAddModal">
          <span class="i-carbon-add" />{{ t('pages.firewallPage.rules.addButton') }}
        </button>

        <div class="rules-search">
          <span class="i-carbon-search rules-search-icon" />
          <input
            ref="searchInputRef"
            v-model="searchQuery"
            type="text"
            data-testid="fw-rule-search"
            :placeholder="t('pages.firewallPage.rules.searchPlaceholder')"
            :aria-label="t('pages.firewallPage.rules.searchAriaLabel')"
            class="rules-search-input"
          >
          <span class="rules-kbd" aria-hidden="true">/</span>
        </div>

        <SegmentedControl
          data-testid="fw-rule-filter"
          :model-value="filter"
          :options="filterOptions"
          :aria-label="t('pages.firewallPage.rules.filterAriaLabel')"
          @update:model-value="setFilter"
        />
      </div>

      <div ref="scrollEl" class="rules-scroll">
        <LoadingPlaceholder v-if="loading" :text="t('pages.firewallPage.rules.loading')" />

        <template v-else>
          <EmptyState v-if="visibleRules.length === 0" data-testid="fw-rules-empty" icon="i-carbon-security">
            {{ emptyMessage }}
          </EmptyState>

          <div
            v-for="rule in visibleRules"
            :key="`${rule.verdict}:${rule.id}`"
            class="rule-row"
            data-testid="fw-rule-row"
          >
            <div class="r-main">
              <span class="rule-ip">{{ rule.ip }}</span>
              <div class="rule-note">{{ rule.note }}</div>
            </div>

            <div class="rule-actions">
              <button
                type="button"
                class="verdict-btn"
                data-testid="fw-rule-verdict"
                :disabled="pendingIps.has(rule.ip)"
                :aria-label="t('pages.firewallPage.rules.verdictAriaLabel', { verdict: verdictLabel(rule.verdict) })"
                @click="onFlip(rule)"
              >
                <Badge :variant="rule.verdict">
                  {{ verdictLabel(rule.verdict) }}
                  <span class="i-carbon-chevron-down vc" aria-hidden="true" />
                </Badge>
              </button>

              <span class="rule-rm">
                <IconButton
                  icon="i-carbon-close"
                  data-testid="fw-rule-remove"
                  :label="t('pages.firewallPage.rules.removeLabel')"
                  variant="danger"
                  size="sm"
                  :disabled="pendingIps.has(rule.ip)"
                  @click="onRemove(rule)"
                />
              </span>
            </div>
          </div>

          <div v-if="!exhausted" ref="sentinelEl" class="load-more" data-testid="fw-rules-loaded">
            {{ t('pages.firewallPage.rules.loadedCount', { loaded: loadedCount, total: filterTotal }) }}
          </div>
        </template>
      </div>

      <div class="rules-foot">{{ t('pages.firewallPage.rules.footnote') }}</div>
    </div>

    <BaseModal
      v-if="addModalOpen"
      :title="t('pages.firewallPage.rules.modalTitle')"
      width="520px"
      initial-focus="[data-testid='fw-rule-modal-ip']"
      :dismissible="!adding"
      @close="closeAddModal"
    >
      <form :id="addFormId" class="rule-form" data-testid="fw-rule-modal-form" :aria-busy="adding" @submit.prevent="commitAdd">
        <p class="rule-scope">{{ t('pages.firewallPage.rules.modalScope') }}</p>
        <div v-if="addError" ref="addErrorRef" class="rule-error" role="alert" tabindex="-1" data-testid="fw-rule-modal-error">
          {{ addError }}
        </div>

        <div class="rule-field">
          <label :for="`${addFormId}-ip`">{{ t('pages.firewallPage.rules.modalIp') }}</label>
          <input
            :id="`${addFormId}-ip`"
            v-model="addIp"
            type="text"
            required
            :disabled="adding"
            autocomplete="off"
            autocapitalize="off"
            :spellcheck="false"
            data-testid="fw-rule-modal-ip"
            :placeholder="t('pages.firewallPage.rules.modalIpPlaceholder')"
            :aria-label="t('pages.firewallPage.rules.modalIpAriaLabel')"
            :aria-describedby="`${addFormId}-ip-hint`"
            class="input-base rule-input font-mono"
          >
          <p :id="`${addFormId}-ip-hint`" class="rule-hint">{{ t('pages.firewallPage.rules.modalIpHint') }}</p>
        </div>

        <fieldset class="rule-action" data-testid="fw-rule-modal-verdict" :disabled="adding">
          <legend>{{ t('pages.firewallPage.rules.modalVerdict') }}</legend>
          <div class="rule-choices">
            <label v-for="verdict in (['block', 'allow'] as const)" :key="verdict" class="rule-choice" :class="{ 'rule-choice--selected': addVerdict === verdict }">
              <input
                v-model="addVerdict"
                type="radio"
                name="firewall-rule-verdict"
                :value="verdict"
                :aria-label="verdictLabel(verdict)"
                :aria-describedby="`${addFormId}-${verdict}-hint`"
              >
              <span class="rule-choice-copy">
                <span class="rule-choice-title">{{ verdictLabel(verdict) }}</span>
                <span :id="`${addFormId}-${verdict}-hint`" class="rule-choice-hint">{{ t(verdict === 'block' ? 'pages.firewallPage.rules.modalBlockHint' : 'pages.firewallPage.rules.modalAllowHint') }}</span>
              </span>
            </label>
          </div>
        </fieldset>

        <div class="rule-field">
          <label :for="`${addFormId}-note`">{{ t('pages.firewallPage.rules.modalNote') }} <span class="rule-optional">{{ t('pages.firewallPage.rules.modalOptional') }}</span></label>
          <input
            :id="`${addFormId}-note`"
            v-model="addNote"
            type="text"
            :disabled="adding"
            data-testid="fw-rule-modal-note"
            :placeholder="t('pages.firewallPage.rules.modalNotePlaceholder')"
            :aria-label="t('pages.firewallPage.rules.modalNoteAriaLabel')"
            class="input-base rule-input"
          >
        </div>
        <p class="rule-hint">{{ t('pages.firewallPage.rules.modalApplyHint') }}</p>
      </form>

      <template #footer>
        <button type="button" class="btn-secondary rule-button" data-testid="fw-rule-modal-cancel" :disabled="adding" @click="closeAddModal">
          {{ t('pages.firewallPage.rules.modalCancel') }}
        </button>
        <button type="submit" :form="addFormId" class="btn-primary rule-button" data-testid="fw-rule-modal-commit" :disabled="!canCommitAdd">
          {{ addCommitLabel }}
        </button>
      </template>
    </BaseModal>
  </div>
</template>

<style scoped>

.rule-form {
  padding: 20px;
  display: flex;
  flex-direction: column;
  gap: 20px;
  min-height: 0;
  overflow-y: auto;
}
.rule-scope, .rule-hint { margin: 0; color: var(--admin-muted); font-size: 0.75rem; line-height: 1.5; }
.rule-field { display: flex; flex-direction: column; gap: 8px; min-width: 0; }
.rule-field > label, .rule-action > legend { font-size: 0.8125rem; font-weight: 600; color: var(--admin-fg); }
.rule-input { box-sizing: border-box; min-width: 0; min-height: 40px; }
.rule-input:disabled { opacity: 0.65; }
.rule-input:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.rule-optional { margin-left: 6px; color: var(--admin-muted); font-size: 0.75rem; font-weight: 400; }
.rule-action { margin: 0; padding: 0; border: 0; min-width: 0; }
.rule-action > legend { padding: 0; margin-bottom: 8px; }
.rule-choices { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
.rule-choice { display: flex; align-items: flex-start; gap: 10px; padding: 12px; border: 1px solid var(--admin-border); border-radius: 8px; cursor: pointer; }
.rule-choice:hover { border-color: var(--admin-muted); }
.rule-choice--selected { background: color-mix(in srgb, var(--admin-accent) 8%, var(--admin-surface)); border-color: var(--admin-accent); }
.rule-choice:focus-within { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.rule-choice input { flex: none; margin: 2px 0 0; width: 16px; height: 16px; accent-color: var(--admin-accent); }
.rule-choice-copy { display: flex; flex-direction: column; gap: 6px; }
.rule-choice-title { font-size: 0.8125rem; font-weight: 600; }
.rule-choice-hint { font-size: 0.75rem; line-height: 1.5; color: var(--admin-muted); }
.rule-action:disabled .rule-choice { cursor: wait; opacity: 0.65; }
.rule-error { padding: 12px; border: 1px solid var(--admin-danger); border-radius: 6px; background: color-mix(in srgb, var(--admin-danger) 10%, var(--admin-surface)); color: var(--admin-fg); font-size: 0.8125rem; line-height: 1.5; overflow-wrap: anywhere; }
.rule-error:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.rule-button { min-height: 40px; }
@media (max-width: 420px) { .rule-choices { grid-template-columns: 1fr; } }

.rules-label {
  font-size: 0.68rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.07em;
  color: var(--admin-muted);
  margin: 0 2px 6px;
}

.rules-card {
  display: flex;
  flex-direction: column;
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  border-radius: 11px;
  overflow: hidden;
  /* Near-full tab height — a bounded, independently
     scrolling list rather than the whole page growing with every loaded
     row. The constants below are a reasonable estimate of the chrome
     above/around this card (PageHeader + tab strip + page padding), not a
     value tied to any other component's exact pixel height. */
  min-height: 360px;
  max-height: calc(100vh - 320px);
}

/* Wraps on a narrow card. The search's basis makes it move to a row of its
   own rather than shrink to its icon, and the verdict filter moves down
   instead of being cut off. */
.rules-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  border-bottom: 1px solid var(--admin-border);
  flex-shrink: 0;
}

.rules-add-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
}

.rules-search {
  flex: 1 1 8rem;
  display: flex;
  align-items: center;
  gap: 6px;
  background: var(--admin-bg);
  border-radius: 7px;
  padding: 5px 10px;
  min-width: 0;
}
/* The input inside has no border, so the focus ring goes round the field. */
.rules-search:focus-within { outline: 2px solid var(--admin-focus-ring, var(--admin-accent)); outline-offset: 2px; }
.rules-search-icon {
  color: var(--admin-muted);
  font-size: 0.8rem;
  flex-shrink: 0;
}
.rules-search-input {
  flex: 1;
  min-width: 0;
  border: none;
  background: transparent;
  outline: none;
  font-size: 0.76rem;
  color: var(--admin-fg);
}
.rules-search-input::placeholder {
  color: var(--admin-muted);
}
.rules-kbd {
  font-size: 0.62rem;
  color: var(--admin-muted);
  background: var(--admin-border);
  border-radius: 4px;
  padding: 1px 6px;
  font-family: ui-monospace, 'SF Mono', Menlo, monospace;
  flex-shrink: 0;
}

.rules-scroll {
  flex: 1;
  overflow-y: auto;
  min-height: 0;
}

/* The verdict and remove buttons move under the address together when the
   row is too narrow to give the address a readable width beside them. */
.rule-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px 14px;
  padding: 12px 16px;
  min-height: 46px;
  border-bottom: 1px solid var(--admin-border);
}
.rule-row:last-child {
  border-bottom: none;
}

.r-main {
  flex: 1 1 7rem;
  min-width: 0;
  overflow-wrap: anywhere;
}
.rule-actions {
  display: flex;
  align-items: center;
  gap: 14px;
  margin-left: auto;
}
.rule-ip {
  font-family: ui-monospace, 'SF Mono', Menlo, monospace;
  font-size: 0.76rem;
  font-weight: 600;
  color: var(--admin-fg);
}
.rule-note {
  font-size: 0.72rem;
  color: var(--admin-muted);
  margin-top: 1px;
}

.verdict-btn {
  background: transparent;
  border: none;
  padding: 0;
  margin: 0;
  cursor: pointer;
  flex-shrink: 0;
}
.verdict-btn:disabled {
  opacity: 0.5;
  cursor: default;
}
.vc {
  font-size: 0.55rem;
  margin-left: 2px;
  opacity: 0.7;
}

/* Remove control — hidden by default on a fine (mouse) pointer, revealed on
   hover OR keyboard focus-within (so tabbing to it doesn't land on an
   invisible control), and ALWAYS visible on a coarse (touch) pointer, which
   has no hover state at all to reveal it with. This is the one binding
   correction from the design audit: a hover-only remove control is
   unreachable on touch. */
.rule-rm {
  opacity: 0;
  transition: opacity 0.12s ease;
  flex-shrink: 0;
}
.rule-row:hover .rule-rm,
.rule-row:focus-within .rule-rm {
  opacity: 1;
}
@media (hover: none) {
  .rule-rm {
    opacity: 1;
  }
}

.load-more {
  text-align: center;
  font-size: 0.7rem;
  color: var(--admin-muted);
  padding: 10px 8px;
}

.rules-foot {
  font-size: 0.7rem;
  color: var(--admin-muted);
  padding: 9px 16px 11px;
  border-top: 1px solid var(--admin-border);
  background: var(--admin-bg);
  flex-shrink: 0;
}
</style>
