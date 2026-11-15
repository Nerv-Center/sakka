import { describe,expect,it } from 'vitest'
import { isProjection } from './projection-validation'
import { projectionFixture } from './test-projections'
import type { ProjectionNode } from './types'
const range=(from:number,to:number)=>({from,to})
function paragraphLimit() {
 const nodes:ProjectionNode[]=[]
 for(let i=0;i<32768;i++) {
  nodes.push({kind:'editable',range:range(i*32,i*32+30),text:'Hello words and retained text.'})
  nodes.push({kind:'opaque',range:range(i*32+30,(i+1)*32),reason:'unsupported_syntax'})
 }
 return {revision:0,mode:'visual',byteLength:1048576,nodes,diagnostics:[]}
}
describe('projection wire budgets',()=>{
 it('accepts a full one MiB paragraph projection with its CST boundary caret',()=>{
  const projection=paragraphLimit()
  projection.nodes.push({kind:'editable',range:range(1048576,1048576),text:''})
  expect(isProjection(projection)).toBe(true)
 })
 it('allows both document boundary carets without increasing the ordinary node budget',()=>{
  const projection=paragraphLimit()
  projection.nodes.unshift({kind:'editable',range:range(0,0),text:''})
  projection.nodes.push({kind:'editable',range:range(1048576,1048576),text:''})
  expect(isProjection(projection)).toBe(true)
  projection.nodes.splice(projection.nodes.length-1,0,{kind:'opaque',range:range(1048576,1048576),reason:'extra'})
  expect(isProjection(projection)).toBe(false)
 })
})

describe('append-table proof', () => {
  const projection = { revision: 0, mode: 'visual', byteLength: 0, nodes: [{kind:'editable',range:range(0,0),text:''}], diagnostics: [] }
  it.each([null, 1, 0, 'true', {}])('rejects a non-boolean proof %j', proof => {
    expect(isProjection({ ...projection, canAppendTable: proof })).toBe(false)
  })
  it('accepts only a boolean claim from a visual CST', () => {
    expect(isProjection({ ...projection, canAppendTable: true })).toBe(true)
    expect(isProjection({ ...projection, canAppendTable: false })).toBe(true)
    expect(isProjection({ ...projection, mode: 'source', nodes: [], canAppendTable: true })).toBe(false)
    expect(isProjection({ ...projection, mode: 'source', nodes: [], canAppendTable: false })).toBe(true)
  })
})

it('rejects insertion proof outside its current visual source boundary', () => {
  const projection = { revision: 0, mode: 'visual', byteLength: 1, nodes: [{ kind: 'editable', range: range(0, 1), text: 'a' }], diagnostics: [] }
  for (const tableInsertionEnd of [-1, 2, 0.5, null, '1']) expect(isProjection({ ...projection, tableInsertionEnd })).toBe(false)
  expect(isProjection({ ...projection, tableInsertionEnd: 0 })).toBe(true)
  expect(isProjection({ ...projection, tableInsertionEnd: 1 })).toBe(true)
  expect(isProjection({ ...projection, mode: 'source', nodes: [], tableInsertionEnd: 0 })).toBe(false)
})
describe('media blocks', () => {
  const media = () => structuredClone(projectionFixture('media-image').projection) as unknown as {
    byteLength: number; nodes: Record<string, any>[]; sakkaImport?: Record<string, any>; mediaInsertionEnd?: unknown; mode: string
  }
  it('accepts a media node with proved arguments', () => {
    const projection = projectionFixture('media-image').projection
    expect(isProjection(projection)).toBe(true)
    const node = projection.nodes[1]!
    expect(node.kind === 'editable' && node.role === 'media' && node.media?.arguments.map(argument => argument.name)).toEqual(['alt', 'width', 'align'])
    for (const name of ['media-video', 'media-youtube', 'media-caption-content', 'image-call-opaque'])
      expect(isProjection(projectionFixture(name).projection)).toBe(true)
  })
  it('rejects a media argument outside its node', () => {
    const outside = media()
    outside.nodes[1]!.media.arguments[0].range = { from: 10, to: 56 }
    expect(isProjection(outside)).toBe(false)
    const past = media()
    past.nodes[1]!.media.arguments[2].valueRange = { from: 77, to: 85 }
    expect(isProjection(past)).toBe(false)
    const gap = media()
    gap.nodes[1]!.media.arguments[1].removeRange = { from: 57, to: 68 }
    expect(isProjection(gap)).toBe(false)
    const append = media()
    append.nodes[1]!.media.appendAt = 90
    expect(isProjection(append)).toBe(false)
  })
  it('rejects media values and names the call cannot take', () => {
    const youtube = structuredClone(projectionFixture('media-youtube').projection) as unknown as { nodes: Record<string, any>[] }
    youtube.nodes[1]!.media.arguments[0].name = 'alt'
    expect(isProjection(youtube)).toBe(false)
    for (const value of [{ kind: 'ratio', percent: -1 }, { kind: 'length', value: 1, unit: 'fr' }, { kind: 'align', value: 'top' }, { kind: 'none' }]) {
      const projection = media()
      projection.nodes[1]!.media.arguments[1].value = value
      expect(isProjection(projection), JSON.stringify(value)).toBe(false)
    }
    const editable = media()
    delete editable.nodes[1]!.capabilities
    expect(isProjection(editable)).toBe(false)
    const plain = media()
    delete plain.nodes[1]!.media
    expect(isProjection(plain)).toBe(false)
  })
  it('rejects import and insertion proofs outside the visual source', () => {
    const projection = media()
    expect(isProjection({ ...projection, mediaInsertionEnd: 84 })).toBe(true)
    for (const mediaInsertionEnd of [-1, 85, 0.5, null, '1']) expect(isProjection({ ...projection, mediaInsertionEnd })).toBe(false)
    expect(isProjection({ ...projection, sakkaImport: { ...projection.sakkaImport, itemsEnd: 27 } })).toBe(false)
    expect(isProjection({ ...projection, sakkaImport: { ...projection.sakkaImport, names: [1] } })).toBe(false)
    expect(isProjection({ ...projection, sakkaImport: { ...projection.sakkaImport, wildcard: 'no' } })).toBe(false)
    const source = { ...projection, mode: 'source', nodes: [], canAppendTable: false, tableInsertionEnd: undefined }
    expect(isProjection({ ...source, sakkaImport: undefined })).toBe(true)
    expect(isProjection(source)).toBe(false)
    expect(isProjection({ ...source, sakkaImport: undefined, mediaInsertionEnd: 0 })).toBe(false)
  })
})
