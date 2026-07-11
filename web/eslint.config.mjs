import js from '@eslint/js'
import globals from 'globals'
import pluginVue from 'eslint-plugin-vue'
import tseslint from 'typescript-eslint'

export default tseslint.config(
  {
    ignores: [
      'dist/**',
      'node_modules/**',
      // Generated artifacts — regenerated, never hand-edited.
      'src/api/generated/**',
      'src/editor/typst-parser.js',
      'test-results/**',
      'playwright-report/**',
    ],
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  // The essential tier: error-prevention only (v-for keys, duplicate attrs,
  // v-model misuse). The recommended tiers add template FORMATTING rules that
  // fight the codebase's compact-template idiom — adopting a formatter is a
  // separate policy decision, not a lint gate's.
  ...pluginVue.configs['flat/essential'],
  {
    files: ['**/*.vue'],
    languageOptions: { parserOptions: { parser: tseslint.parser } },
  },
  {
    // TypeScript (and TS-in-vue) code: the compiler already errors on unknown
    // identifiers with full knowledge of DOM globals and SFC compiler macros;
    // eslint's no-undef has neither and only false-positives here (the
    // typescript-eslint guidance is to keep it off for TS).
    files: ['**/*.ts', '**/*.vue'],
    rules: { 'no-undef': 'off' },
  },
  {
    // Plain-JS node scripts (build tooling).
    files: ['*.mjs', 'scripts/**/*.mjs'],
    languageOptions: { globals: globals.node },
  },
  {
    // Browser-served plain JS (the reader-side FAB snippet).
    files: ['sakka-fab.js'],
    languageOptions: { globals: globals.browser },
  },
  {
    // Tests: `any` is idiomatic mock/fixture glue; keep the signal for src.
    files: ['**/*.test.ts', 'e2e/**/*.ts'],
    rules: { '@typescript-eslint/no-explicit-any': 'off' },
  },
  {
    rules: {
      // Components are named by role, not by word count (Badge, Watch, ...).
      'vue/multi-word-component-names': 'off',
      // Visible debt, not a gate-blocker: the typecheck governs type safety;
      // each remaining `any` in src is a conscious cast to burn down.
      '@typescript-eslint/no-explicit-any': 'warn',
      // `_`-prefixed args/vars are the codebase's deliberate-unused marker.
      '@typescript-eslint/no-unused-vars': [
        'error',
        { argsIgnorePattern: '^_', varsIgnorePattern: '^_', caughtErrors: 'none' },
      ],
    },
  },
)
