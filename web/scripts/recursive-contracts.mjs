/** Emit TypeBox recursion for local JSON Schema references. The existing
 * converter dereferences cycles into cyclic JavaScript objects, then fails
 * while stringifying options. Keep the reference as a Type.Recursive self type.
 * Unsupported schema constructs fail generation rather than becoming Any.
 */
export function hasRecursiveReferences(schema) {
  const definitions = schema.$defs ?? {}
  const refs = node => {
    if (!node || typeof node !== 'object') return []
    if (node.$ref) return [node.$ref]
    return Object.entries(node).filter(([key]) => key !== '$defs').flatMap(([, value]) => refs(value))
  }
  function cyclic(ref, path = new Set()) {
    if (path.has(ref)) return true
    const name = ref.replace('#/$defs/', '')
    return refs(definitions[name]).some(next => cyclic(next, new Set([...path, ref])))
  }
  return refs(schema).some(ref => cyclic(ref))
}

export function recursiveContract(schema) {
  const definitions = schema.$defs ?? {}
  let serial = 0
  const literal = value => `Type.Literal(${JSON.stringify(value)})`
  const union = nodes => nodes.length === 1 ? nodes[0] : `Type.Union([${nodes.join(', ')}])`
  function emit(node, active = new Map()) {
    if (node === false) return 'Type.Never()'
    if (!node || node === true || typeof node !== 'object') throw new Error('Unconstrained recursive schema')
    const supported = ['$schema', '$defs', '$ref', 'title', 'description', 'default', 'const', 'enum', 'type', 'properties', 'required', 'items', 'allOf', 'anyOf', 'oneOf', 'minLength', 'maxLength', 'minimum', 'maximum', 'minItems', 'maxItems', 'pattern', 'format', 'additionalProperties']
    for (const key of Object.keys(node)) {
      if (!supported.includes(key)) throw new Error(`Unsupported recursive schema keyword: ${key}`)
    }
    if (node.$ref) {
      if (!node.$ref.startsWith('#/$defs/')) throw new Error(`Non-local reference: ${node.$ref}`)
      if (active.has(node.$ref)) return active.get(node.$ref)
      const def = definitions[node.$ref.slice(8)]
      if (!def) throw new Error(`Missing definition: ${node.$ref}`)
      const self = `Self${++serial}`
      const body = emit(def, new Map([...active, [node.$ref, self]]))
      return new RegExp(`\\b${self}\\b`).test(body) ? `Type.Recursive(${self} => ${body})` : body
    }
    if ('const' in node) return literal(node.const)
    if (node.enum) return union(node.enum.map(literal))
    if (node.allOf) return `Type.Intersect([${node.allOf.map(n => emit(n, active)).join(', ')}])`
    if (node.anyOf) return union(node.anyOf.map(n => emit(n, active)))
    if (node.oneOf) {
      // Disjoint tags make oneOf and union equivalent. Never weaken overlapping oneOf.
      const discriminant = Object.keys(node.oneOf[0]?.properties ?? {}).find(key => {
        const tags = node.oneOf.map(n => n.required?.includes(key) ? n.properties?.[key]?.const : undefined)
        return tags.every(t => t !== undefined && (t === null || ['string', 'number', 'boolean'].includes(typeof t))) && new Set(tags).size === tags.length
      })
      if (!discriminant) throw new Error('Recursive oneOf needs distinct type tags')
      return union(node.oneOf.map(n => emit(n, active)))
    }
    if (Array.isArray(node.type)) return union(node.type.map(type => emit({ ...node, type }, active)))
    const options = Object.fromEntries(Object.entries(node).filter(([key]) => ['default', 'minLength', 'maxLength', 'minimum', 'maximum', 'minItems', 'maxItems', 'pattern', 'format', 'description', 'additionalProperties'].includes(key)))
    if (options.additionalProperties && typeof options.additionalProperties === 'object') {
      if (node.type !== 'object' || Object.keys(node.properties ?? {}).length || node.required?.length) {
        throw new Error('Schema-valued additionalProperties requires a pure record')
      }
      const value = emit(options.additionalProperties, active)
      delete options.additionalProperties
      const recordOpts = Object.keys(options).length ? `, ${JSON.stringify(options)}` : ''
      return `Type.Record(Type.String(), ${value}${recordOpts})`
    }
    const opts = Object.keys(options).length ? JSON.stringify(options) : ''
    switch (node.type) {
      case 'object': {
        const fields = Object.entries(node.properties ?? {}).map(([key, value]) => {
          const type = emit(value, active)
          return `${JSON.stringify(key)}: ${node.required?.includes(key) ? type : `Type.Optional(${type})`}`
        })
        return `Type.Object({${fields.join(',\n')} }${opts ? `, ${opts}` : ''})`
      }
      case 'array': return `Type.Array(${emit(node.items, active)}${opts ? `, ${opts}` : ''})`
      case 'string': return `Type.String(${opts})`
      case 'integer': return `Type.Integer(${opts})`
      case 'number': return `Type.Number(${opts})`
      case 'boolean': return `Type.Boolean(${opts})`
      case 'null': return 'Type.Null()'
      default: throw new Error(`Unsupported recursive schema: ${JSON.stringify(node)}`)
    }
  }
  if (!/^[A-Za-z][A-Za-z0-9]*$/.test(schema.title)) throw new Error('Invalid schema title')
  return `// Generated from Rust JSON Schema. Do not edit.\nimport { Type, type Static } from '@sinclair/typebox'\nexport const ${schema.title} = ${emit(schema)}\nexport type ${schema.title} = Static<typeof ${schema.title}>\n`
}
