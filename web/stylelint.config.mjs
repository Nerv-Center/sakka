/** @type {import('stylelint').Config} */
export default {
  extends: ['stylelint-config-standard'],
  rules: {
    // Modern CSS features
    'at-rule-no-unknown': [true, {
      ignoreAtRules: ['layer', 'apply', 'mixin'],
    }],

    // Vendor prefixes — allow the ones still needed in 2026
    'property-no-vendor-prefix': [true, {
      ignoreProperties: ['line-clamp', 'box-orient', 'backdrop-filter', 'user-select', 'details-marker'],
    }],
    'value-no-vendor-prefix': [true, {
      ignoreValues: ['box'],
    }],
    'selector-no-vendor-prefix': true,

    // Naming — allow BEM-style double-dash modifiers (.card--featured)
    'selector-class-pattern': [
      '^[a-z][a-z0-9]*(-[a-z0-9]+)*(--[a-z0-9]+(-[a-z0-9]+)*)?$',
      { message: 'Expected class selector to be kebab-case (BEM modifiers allowed)' },
    ],

    // Don't enforce shorthand — explicit properties are often clearer
    'declaration-block-no-redundant-longhand-properties': null,

    // Formatting — relaxed for a 2700-line handwritten file
    'rule-empty-line-before': null,
    'at-rule-empty-line-before': null,
    'comment-empty-line-before': null,
    'custom-property-empty-line-before': null,
    'declaration-empty-line-before': null,
    'declaration-block-single-line-max-declarations': 4,

    // Specificity — allow descending (common in theme files)
    'no-descending-specificity': null,

    // Allow id selectors (search overlay, etc.)
    'selector-max-id': null,

    // Nesting
    'selector-nested-pattern': null,

    // Colors — enforce modern notation (rgb not rgba, % for alpha)
    'color-function-notation': 'modern',
    'alpha-value-notation': 'percentage',
    'color-function-alias-notation': 'without-alpha',

    // Allow duplicate properties for vendor prefix fallbacks
    // (-webkit-backdrop-filter + backdrop-filter, etc.)
    'declaration-block-no-duplicate-properties': [true, {
      ignore: ['consecutive-duplicates-with-different-values'],
    }],

    // Allow unknown pseudo-class selectors (for ::-webkit-details-marker etc.)
    'selector-pseudo-element-no-unknown': [true, {
      ignorePseudoElements: ['-webkit-details-marker'],
    }],
  },
}
