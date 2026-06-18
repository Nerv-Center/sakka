<script setup lang="ts">
import { onMounted, onBeforeUnmount, watch } from 'vue'
import { useCardCssEditor } from '@/composables/useCardCssEditor'

// The card's scoped-CSS surface, now a real CodeMirror editor (syntax
// highlighting + line numbers) instead of a bare textarea.
//
// e2e contract: a hidden but real <textarea data-testid="card-css"> mirrors
// the editor both ways. Playwright's .fill()/.inputValue()/.toHaveValue()
// only operate on form controls, never on a CodeMirror contenteditable — so
// the mirror keeps those selectors working: a programmatic .fill() fires
// `input`, which we push into CodeMirror; CodeMirror edits flow back out to
// the mirror's value via the parent v-model. The mirror is invisible and
// inert to real users (sr-only, tabindex -1, aria-hidden).

const props = withDefaults(defineProps<{
  modelValue: string
  styleKey?: string
  /** The CSS-hook prefix shown in the title bar before the key. Defaults to the
   *  card hook `.space-card--`; the section editor passes `.section--`. Purely
   *  the displayed selector chrome — the editor body is source-agnostic. */
  selectorPrefix?: string
  /** Save hook for the editor's Mod-S keybinding. */
  onSave?: () => void
}>(), {
  selectorPrefix: '.space-card--',
})

const emit = defineEmits<{ 'update:modelValue': [string] }>()

const { editorRef, mount, setContent, destroy } = useCardCssEditor({
  initial: props.modelValue,
  onChange: (v) => emit('update:modelValue', v),
  onSave: () => { props.onSave?.(); return true },
})

// External changes to modelValue (Reset, dimensions split-on-load, the e2e
// mirror) flow into the editor. setContent no-ops when already equal, so the
// user's own typing doesn't recurse or jump the cursor.
watch(() => props.modelValue, (v) => setContent(v))

// The hidden mirror's programmatic .fill() sets .value + fires `input`; route
// that into the shared modelValue (which setContent then applies to CM).
function onMirrorInput(e: Event) {
  emit('update:modelValue', (e.target as HTMLTextAreaElement).value)
}

onMounted(mount)
onBeforeUnmount(destroy)
</script>

<template>
  <div class="card-css-editor">
    <!-- macOS-style title bar matching the mockup's CodeMirror chrome -->
    <div class="cce-bar">
      <span class="cce-dot" style="background:#ff5f57"></span>
      <span class="cce-dot" style="background:#febc2e"></span>
      <span class="cce-dot" style="background:#28c840"></span>
      <code class="cce-selector">{{ selectorPrefix }}{{ styleKey || 'mycard' }}</code>
    </div>

    <!-- The real editor -->
    <div ref="editorRef" class="cce-cm"></div>

    <!-- Hidden e2e mirror — see component doc comment. -->
    <textarea
      data-testid="card-css"
      class="sr-only"
      tabindex="-1"
      aria-hidden="true"
      spellcheck="false"
      :value="modelValue"
      @input="onMirrorInput"
    />
  </div>
</template>

<style scoped>
.card-css-editor {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  border: 1px solid var(--admin-border);
  border-radius: 8px;
  overflow: hidden;
  background: var(--admin-surface);
}
.cce-bar {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  padding: 0.4rem 0.7rem;
  background: var(--admin-bg);
  border-bottom: 1px solid var(--admin-border);
  flex-shrink: 0;
}
.cce-dot {
  width: 9px;
  height: 9px;
  border-radius: 50%;
  flex-shrink: 0;
}
.cce-selector {
  margin-left: 0.5rem;
  font-family: var(--admin-mono, ui-monospace, monospace);
  font-size: 0.72rem;
  color: var(--admin-muted);
}
.cce-cm {
  flex: 1;
  min-height: 0;
  overflow: hidden;
}
/* Tailwind's sr-only equivalent, scoped so we don't depend on the utility. */
.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}
</style>
