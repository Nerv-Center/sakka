/** Keep flattened discriminated objects intact when passing them to schema2typebox.
 * The upstream converter selects properties before oneOf; express their existing
 * conjunction explicitly so both runtime validation and Static types keep it.
 */
export function normalizeSchema(schema) {
  if (Array.isArray(schema)) return schema.map(normalizeSchema)
  if (schema === null || typeof schema !== 'object') return schema
  const normalized = Object.fromEntries(Object.entries(schema).map(([key, value]) => [key, normalizeSchema(value)]))
  if (!Array.isArray(normalized.oneOf) || !normalized.properties) return normalized
  const { oneOf, ...common } = normalized
  const annotations = {}
  for (const key of ['$schema', '$id', '$defs', 'title', 'description', 'default', 'examples']) {
    if (key in common) { annotations[key] = common[key]; delete common[key] }
  }
  return { ...annotations, allOf: [common, { oneOf }] }
}
