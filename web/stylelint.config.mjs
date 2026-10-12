/** @type {import('stylelint').Config} */
export default {
  extends: ['stylelint-config-standard'],
  rules: {
    // Upstream split value syntax checks from property/value compatibility.
    'value-no-invalid': true,
    // Modern CSS features
    'at-rule-no-unknown': [true, {
      ignoreAtRules: ['layer', 'apply', 'mixin'],
    }],

    // Vendor prefixes — allow the ones still needed in 2026. Listed in BOTH
    // unprefixed and prefixed forms: the fixer has stripped entries listed
    // only unprefixed (it deleted -webkit-backdrop-filter/-webkit-box-
    // decoration-break while honoring line-clamp), and a stripped prefix is
    // a silent Safari regression.
    'property-no-vendor-prefix': [true, {
      ignoreProperties: [
        'line-clamp', '-webkit-line-clamp',
        'box-orient', '-webkit-box-orient',
        'backdrop-filter', '-webkit-backdrop-filter',
        'box-decoration-break', '-webkit-box-decoration-break',
        'user-select', '-webkit-user-select',
        'details-marker', '-webkit-details-marker',
      ],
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
