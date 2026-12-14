// Run from the engine root. Node is required only for authoring.
import * as T from 'three'
import { GLTFExporter } from 'three/addons/exporters/GLTFExporter.js'
import { toCreasedNormals, mergeVertices } from 'three/addons/utils/BufferGeometryUtils.js'
import { readFileSync, copyFileSync, mkdirSync, mkdtempSync, writeFileSync, rmSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { tmpdir } from 'node:os'
import { execFileSync } from 'node:child_process'
import { parseArgs } from 'node:util'
import assert from 'node:assert/strict'
import { suit } from './soldier.mjs'
import { loadPortrait } from './portrait.mjs'
import { pieces } from './forms.mjs'
import { atlas, island, corner } from './bake.mjs'
import { rig, clips, skinned } from './motion.mjs'

const { values } = parseArgs({
  options: {
    help: { type: 'boolean' },
    out: { type: 'string', default: 'genos-debug/kestrel' },
    'genos-assets': { type: 'string', default: 'target/release/genos-assets' },
    'mesh-do': { type: 'string', default: 'target/release/examples/mesh_do' },
  },
})
if (values.help) {
  console.log(
    'node build.mjs [--out DIR] [--mesh-do PATH]\n  --out DIR       write Kestrel GLB, gmesh and maps (default ./genos-debug/kestrel)\n  --mesh-do PATH  native document writer (default target/release/examples/mesh_do)\n  --genos-assets PATH  joint limit checker (default target/release/genos-assets)\n  --help          show usage',
  )
  process.exit()
}
const output = values.out
const mesh = {
  vertices: [],
  faces: [],
  weights: [],
  bones: rig.bones,
  parts: [],
  uvs: [],
  objects: [],
  slots: [],
  seams: [],
  part_seams: [],
  selection: { mode: 'face', vertices: [], edges: [], faces: [] },
  references: [],
  clips,
}
const doc = {
  format: 'genos-mesh-document',
  version: 1,
  skeleton: { path: 'assets/rigs/humanoid.skeleton', key: rig.key },
  mesh,
}
// A scratch export must never carry the registered mesh's identity.
if (resolve(output) === resolve('assets/characters/kestrel')) {
  const manifest = JSON.parse(readFileSync(join(output, 'kestrel.manifest')))
  doc.key = manifest.files.find((f) => resolve(f.path) === resolve(output, 'kestrel.gmesh')).key
}
const parts = new Map(),
  stretch = [],
  positions = [],
  uv = [],
  joints = [],
  weights = []
const round = (n) => +n.toFixed(7)
const boneIndex = new Map(rig.bones.map((b, i) => [b.name, i]))
function add({ geometry, bone, part, mat }) {
  if (!parts.has(part)) parts.set(part, { name: part, parent: null, relation: { kind: 'unique' }, vertices: [] })
  const ids = parts.get(part).vertices
  const base = mesh.vertices.length + 1
  // Weld only within a solid, never across a joint or an overlapping plate.
  geometry.deleteAttribute('normal')
  geometry.deleteAttribute('uv')
  const g = mergeVertices(geometry, 0.001)
  const verts = Array.from({ length: g.attributes.position.count }, (_, i) =>
    new T.Vector3().fromBufferAttribute(g.attributes.position, i).multiplyScalar(0.001),
  )
  const box = new T.Box3().setFromPoints(verts)
  const center = box.getCenter(new T.Vector3())
  const binding = verts.map((v) => {
    const pairs = typeof bone === 'function' ? bone(v) : [[bone, 1]]
    assert(pairs.length <= 4 && pairs.every(([name, w]) => boneIndex.has(name) && w > 0))
    assert(Math.abs(pairs.reduce((total, [, w]) => total + w, 0) - 1) < 1e-6)
    return pairs
  })
  for (const [k, v] of verts.entries()) {
    const id = mesh.vertices.length + 1
    ids.push(id)
    mesh.vertices.push([id, ...v.toArray().map(round)])
    mesh.weights.push([id, binding[k]])
  }

  const piece = { mat, part, center, box, sides: [] }
  const edges = new Map()
  for (let i = 0; i < g.index.count; i += 3) {
    const indices = Array.from(g.index.array.slice(i, i + 3))
    const tri = new T.Triangle(...indices.map((k) => verts[k]))
    if (tri.getArea() < 1e-12) continue
    const normal = tri.getNormal(new T.Vector3()).toArray()
    // Preserve continuity over the features, then use side projections
    // where an oblique view would compress the cheek into too few texels.
    const p = tri.getMidpoint(new T.Vector3())
    const feature = Math.abs(p.x) < 0.047 && p.y > 1.577 && p.y < 1.685
    const front = mat === 'face' && normal[2] > (feature ? 0.12 : 0.55) && p.z > 0.071
    const axis = front ? 2 : normal.map(Math.abs).indexOf(Math.max(...normal.map(Math.abs)))
    // For orthographic projection one tangent scale is 1, the other is
    // the component of the unit normal along the projection axis.
    stretch.push(1 / Math.abs(normal[axis]))
    const group = island(piece, axis, Math.sign(normal[axis]))
    const id = mesh.faces.length + 1
    mesh.faces.push([id, indices.map((k) => base + k)])
    for (let j = 0; j < 3; j++) {
      const k = indices[j],
        l = indices[(j + 1) % 3]
      const edge = Math.min(k, l) + ',' + Math.max(k, l)
      const e = edges.get(edge) ?? [0, 0]
      edges.set(edge, [e[0] + 1, e[1] + Math.sign(k - l)])
      corner(group, verts[k], normal, mesh.uvs.length)
      mesh.uvs.push([id, base + k])
      positions.push(...verts[k].toArray())
      for (let lane = 0; lane < 4; lane++) {
        const pair = binding[k][lane]
        joints.push(pair ? boneIndex.get(pair[0]) : 0)
        weights.push(pair ? pair[1] : 0)
      }
    }
  }
  const faults = [...edges.values()].filter(([count, turn]) => count !== 2 || turn !== 0)
  assert.equal(
    faults.length,
    0,
    part + ' ' + mat + ' has open or flipped edges ' + JSON.stringify(faults.slice(0, 3)),
  )
}

// GLTFExporter uses browser FileReader even when there is no canvas.
globalThis.FileReader ??= class {
  async readAsArrayBuffer(blob) {
    this.result = await blob.arrayBuffer()
    this.onloadend()
  }
}
async function glb(maps) {
  const g = new T.BufferGeometry()
  g.setAttribute('position', new T.Float32BufferAttribute(positions, 3))
  g.setAttribute('uv', new T.Float32BufferAttribute(uv, 2))
  g.setAttribute('skinIndex', new T.Uint16BufferAttribute(joints, 4))
  g.setAttribute('skinWeight', new T.Float32BufferAttribute(weights, 4))
  const { skin, animations } = skinned(mergeVertices(toCreasedNormals(g, (Math.PI * 55) / 180), 1e-6))
  const exporter = new GLTFExporter()
  // Reuse the exact PNG bytes in both outputs without a browser canvas.
  exporter.register((w) => ({
    afterParse() {
      const json = w.json
      json.textures = [{ source: 0 }, { source: 1 }, { source: 2 }]
      json.images = []
      const mat = json.materials[0]
      mat.pbrMetallicRoughness.baseColorTexture = { index: 0 }
      mat.pbrMetallicRoughness.metallicRoughnessTexture = { index: 1 }
      mat.occlusionTexture = { index: 1 }
      mat.normalTexture = { index: 2 }
      for (const [index, png] of [maps.albedo, maps.orm, maps.normal].entries()) {
        w.pending.push(
          w.processBufferViewImage(new Blob([png])).then((bufferView) => {
            json.images[index] = { bufferView, mimeType: 'image/png' }
          }),
        )
      }
    },
  }))
  return new Uint8Array(await exporter.parseAsync(skin, { binary: true, animations }))
}

// Show where the editor's nearest-bone warning comes from. A vest, a boot
// and a finger require different visual checks. Never change the binding
// merely to pick a shorter distance.
function reportBindings() {
  const segments = rig.bones.map((b) => ({
    name: b.name,
    line: new T.Line3(new T.Vector3(...b.position), new T.Vector3(...b.tail)),
  }))
  const p = new T.Vector3(),
    q = new T.Vector3()
  const warnings = []
  for (const part of mesh.parts) {
    let count = 0
    for (const id of part.vertices) {
      p.fromArray(mesh.vertices[id - 1], 1)
      const strongest = mesh.weights[id - 1][1].reduce((a, b) => (a[1] > b[1] ? a : b))[0]
      let best = Infinity,
        next = Infinity,
        boneDistance = Infinity
      for (const { name, line } of segments) {
        const distance = p.distanceToSquared(line.closestPointToPoint(p, true, q))
        if (name === strongest) boneDistance = distance
        if (distance < best) {
          next = best
          best = distance
        } else next = Math.min(next, distance)
      }
      if (boneDistance > next) count++
    }
    if (count) warnings.push([part.name, count])
  }
  console.log('Nearest-bone warnings by part', Object.fromEntries(warnings.sort((a, b) => b[1] - a[1])))
}

loadPortrait()
suit(rig)
for (const piece of pieces) add(piece)
stretch.sort((a, b) => a - b)
const p95 = stretch[Math.floor(0.95 * stretch.length)]
console.log('Projected UV stretch p95', p95.toFixed(2))
assert(p95 <= 2, 'UV stretch exceeds the Genos editor limit')
mesh.parts = [...parts.values()]
reportBindings()
const maps = atlas(mesh, uv)
const bytes = await glb(maps)
const temp = mkdtempSync(join(tmpdir(), 'kestrel-'))
try {
  // Mesh references alone do not validate every embedded rotation. Give
  // the Genos clip checker the identical keys as a temporary clip set.
  mkdirSync(join(temp, 'assets/rigs'), { recursive: true })
  mkdirSync(join(temp, 'assets/anims'))
  copyFileSync(doc.skeleton.path, join(temp, doc.skeleton.path))
  const audit = 'assets/anims/kestrel.clips'
  writeFileSync(
    join(temp, audit),
    JSON.stringify({
      format: 'genos-clip-set',
      version: 1,
      skeleton: doc.skeleton,
      clips,
    }),
  )
  execFileSync(values['genos-assets'], ['check', '--root', temp, audit], { stdio: 'inherit' })
  const src = join(temp, 'kestrel.json')
  writeFileSync(src, JSON.stringify(doc))
  mkdirSync(output, { recursive: true })
  const path = join(output, 'kestrel.gmesh')
  const run = (file, cmd) =>
    execFileSync(values['mesh-do'], [file, JSON.stringify(cmd), '--no-save'], { encoding: 'utf8' })
  run(src, { command: 'save', path })
  const summary = JSON.parse(run(path, { command: 'describe' }))
  assert.deepEqual(summary.failures, [])
  assert.equal(summary.triangles, mesh.faces.length)
  console.log(summary)
  for (const [name, data] of Object.entries(maps)) writeFileSync(join(output, 'kestrel_' + name + '.png'), data)
  writeFileSync(join(output, 'kestrel.glb'), bytes)
  console.log({
    vertices: mesh.vertices.length,
    triangles: mesh.faces.length,
    parts: parts.size,
    joints: rig.bones.length,
    clips: clips.length,
  })
} finally {
  rmSync(temp, { recursive: true, force: true })
}
