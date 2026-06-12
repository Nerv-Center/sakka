/**
 * Slim a space list down to SearchSelect options.
 *
 * SearchSelect's OptionRecord allows only primitive values, and SpaceInfo
 * carries nested data (`sections` is an array of objects), so passing full
 * SpaceInfo rows is a type error. The select only ever reads `slug` (value)
 * and `name` (label).
 */
export function spaceOptions(
  spaces: ReadonlyArray<{ slug: string; name: string }>,
): { slug: string; name: string }[] {
  return spaces.map(s => ({ slug: s.slug, name: s.name }))
}
