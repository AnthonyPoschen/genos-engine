import { readFileSync, statSync } from 'node:fs'
import assert from 'node:assert/strict'
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js'
import * as T from 'three'
import { motions } from './gait.mjs'

const [file, reference, ...extra] = process.argv.slice(2)
if (!file || file === '--help' || extra.length) {
  console.log(
    'node check.mjs FILE.glb [REFERENCE.glb]\n  FILE.glb  validate the exported Kestrel and sample motion in Three.js\n  REFERENCE.glb  compare every animation key and bind pose with a previous Kestrel\n  --help    show usage',
  )
  process.exit(file === '--help' ? 0 : 2)
}
// Node needs no image decoder for the pose test. Genos checks the images.
const loader = new GLTFLoader()
loader.register(() => ({ name: 'pose_only', loadMaterial: async () => new T.MeshStandardMaterial() }))
async function open(path) {
  const bytes = readFileSync(path)
  console.log(path, statSync(path).mtime.toISOString())
  return loader.parseAsync(Uint8Array.from(bytes).buffer, '')
}
const { scene, animations, parser } = await open(file)
const skin = scene.getObjectByName('Kestrel')
assert.equal(animations.length, motions.length)
const joints = skin.skeleton.bones
assert.equal(joints.length, 59)
const material = parser.json.materials[0]
const maps = [material.pbrMetallicRoughness.baseColorTexture, material.normalTexture, material.occlusionTexture]
assert.equal(material.occlusionTexture.index, material.pbrMetallicRoughness.metallicRoughnessTexture.index)
assert.equal(new Set(maps.map((m) => m.index)).size, 3)
for (const map of maps) {
  const image = parser.json.images[parser.json.textures[map.index].source]
  const png = new DataView(await parser.getDependency('bufferView', image.bufferView))
  assert.equal(png.getUint32(0), 0x89504e47)
  assert.equal(png.getUint32(16), 2048)
  assert.equal(png.getUint32(20), 2048)
}
if (reference) {
  const previous = await open(reference)
  const rest = previous.scene.getObjectByName('Kestrel').skeleton
  assert.deepEqual(skin.skeleton.boneInverses, rest.boneInverses)
  const hierarchy = (bones) => bones.map((j) => [j.name, j.parent.name])
  assert.deepEqual(hierarchy(joints), hierarchy(rest.bones))
  assert.equal(animations.length, previous.animations.length)
  let count = 0
  for (const clip of animations) {
    const old = T.AnimationClip.findByName(previous.animations, clip.name)
    assert.equal(clip.duration, old.duration)
    assert.equal(clip.tracks.length, old.tracks.length)
    for (const [i, track] of clip.tracks.entries()) {
      const other = old.tracks[i]
      assert.equal(track.name, other.name)
      assert.equal(track.getInterpolation(), other.getInterpolation())
      assert.deepEqual(track.times, other.times)
      assert.deepEqual(track.values, other.values)
      count += track.times.length
    }
  }
  console.log('Identical bind pose, hierarchy and animation keys', count)
}
const { position, skinIndex, skinWeight } = skin.geometry.attributes
let blended = 0
for (let i = 0; i < position.count; i++) {
  const w = new T.Vector4().fromBufferAttribute(skinWeight, i)
  assert(Math.abs(w.manhattanLength() - 1) < 1e-6)
  if (w.y > 0) blended++
}
assert(blended > 0)
console.log('Blended render vertices', blended, 'of', position.count)
// Trace the actual exported surface. An atlas can be 2048 square and still
// leave the face only a few dozen texels across. Both pupils must land on
// the same island. The profile check also rejects a flat portrait card.
function faceLandmarks() {
  const {
    index,
    attributes: { uv },
  } = skin.geometry
  const head = joints.findIndex((b) => b.name === 'head')
  const points = [new T.Vector3(), new T.Vector3(), new T.Vector3()]
  function hit(x, y) {
    const ray = new T.Ray(new T.Vector3(x * 0.001, y * 0.001, 0.3), new T.Vector3(0, 0, -1))
    const intersection = new T.Vector3()
    let depth = 0,
      st
    for (let i = 0; i < index.count; i += 3) {
      if (skinIndex.getX(index.getX(i)) !== head) continue
      for (let k = 0; k < 3; k++) points[k].fromBufferAttribute(position, index.getX(i + k))
      if (!ray.intersectTriangle(...points, false, intersection) || intersection.z <= depth) continue
      depth = intersection.z
      const bary = T.Triangle.getBarycoord(intersection, ...points, new T.Vector3())
      st = new T.Vector2()
      for (let k = 0; k < 3; k++)
        st.addScaledVector(new T.Vector2().fromBufferAttribute(uv, index.getX(i + k)), bary.getComponent(k))
    }
    assert(st, 'Missed facial landmark at ' + [x, y])
    return { z: depth * 1000, uv: st }
  }
  const left = hit(30.5, 1664),
    right = hit(-30.5, 1664)
  const pixels = left.uv.distanceTo(right.uv) * 2048
  const projection = hit(0, 1630).z - (left.z + right.z) * 0.5
  const mouth = hit(0, 1594).z
  const chin = hit(0, 1563).z
  // A sharp change of slope belongs at the lips. The first projection
  // carried it across the cheek to the strap on both sides of the head.
  let cheekTurn = 0
  for (const x of [-48, -42, 42, 48]) {
    const slope = (y) => Math.atan((hit(x, y + 1).z - hit(x, y - 1).z) / 2)
    for (let y = 1592; y <= 1597; y++) {
      cheekTurn = Math.max(cheekTurn, T.MathUtils.radToDeg(Math.abs(slope(y + 1) - slope(y - 1))))
    }
  }
  console.log(
    'Face | pupil spacing in texels, nose to eye plane mm, mouth and chin Z mm',
    ...[pixels, projection, mouth, chin].map((n) => n.toFixed(1)),
  )
  console.log('Cheek turn over 2 mm at mouth height, degrees', cheekTurn.toFixed(2))
  const perMm = pixels / 61
  for (const x of [-30.5, 30.5]) {
    const local = hit(x - 2, 1664).uv.distanceTo(hit(x + 2, 1664).uv) * 2048 / 4
    assert(Math.abs(local - perMm) < 0.1, 'Pupils span separate UV islands or uneven texture density')
  }
  assert(pixels > 195 && pixels < 250, 'Pupil texture span outside the portrait island')
  assert(cheekTurn < 5, 'Lip crease extends across the cheeks')
  assert(Math.abs(left.z - right.z) < 1, 'Eye depth mismatch')
  assert(projection > 34 && projection < 50, 'Check eye sockets and nose depth against portrait.png')
  assert(Math.abs(mouth - 137) < 5 && Math.abs(chin - 139) < 5, 'Lower face missed the profile')
}
faceLandmarks()
const feet = ['foot_l', 'foot_r'].map((name) => {
  const joint = scene.getObjectByName(name)
  const index = joints.indexOf(joint)
  const sole = []
  for (let i = 0; i < position.count; i++) {
    if (skinIndex.getX(i) === index && position.getY(i) < 0.045) {
      sole.push(new T.Vector3().fromBufferAttribute(position, i).applyMatrix4(skin.skeleton.boneInverses[index]))
    }
  }
  assert(sole.length)
  return { joint, sole }
})
const round = (n) => (n * 1000).toFixed(2)
const point = new T.Vector3()
const mixer = new T.AnimationMixer(scene)
const errors = []
console.log(
  'clip | drift mm | lowest sole mm | landing gap mm | head travel mm | step peaks | closest ankles mm',
)
for (const [name, length, vx = 0, vz = 0, stance] of motions) {
  const clip = T.AnimationClip.findByName(animations, name)
  assert(clip && Math.abs(clip.duration - length) < 1e-5 && clip.validate(), name)
  const action = mixer.clipAction(clip)
  action.clampWhenFinished = true
  action.setLoop(T.LoopOnce, 1).play()
  const n = Math.round(240 * length)
  const head = [],
    first = [],
    anchors = [null, null]
  let low = Infinity,
    gap = 0,
    drift = 0,
    minSpan = Infinity,
    seam = 0,
    contact = 0
  for (let i = 0; i <= n; i++) {
    const t = i / n
    mixer.setTime(clip.duration * t)
    scene.updateMatrixWorld(true)
    if (i === 0) first.push(...joints.map((j) => j.matrixWorld.clone()))
    if (i === n)
      joints.forEach((j, k) => {
        const dist = new T.Vector3()
          .setFromMatrixPosition(j.matrixWorld)
          .distanceTo(point.setFromMatrixPosition(first[k]))
        seam = Math.max(seam, dist)
      })
    head.push(scene.getObjectByName('head').matrixWorld.elements[13])
    const ankles = []
    let ground = Infinity
    feet.forEach(({ joint, sole }, k) => {
      const ankle = new T.Vector3().setFromMatrixPosition(joint.matrixWorld)
      ankles.push(ankle)
      let bottom = Infinity
      for (const p of sole) bottom = Math.min(bottom, point.copy(p).applyMatrix4(joint.matrixWorld).y)
      low = Math.min(low, bottom)
      ground = Math.min(ground, bottom)
      const phase = (t + 0.5 * k) % 1
      if (stance && phase > 0.08 && phase < 0.65 * stance) {
        const world = ankle.clone().add(new T.Vector3(vx, 0, vz).multiplyScalar(t * length))
        anchors[k] ??= world
        drift = Math.max(drift, anchors[k].distanceTo(world))
        contact++
      } else anchors[k] = null
    })
    minSpan = Math.min(minSpan, ankles[0].distanceTo(ankles[1]))
    if ((!stance || stance >= 0.5) && !(name === 'jump' && t * length > 0.6 && t * length < 1))
      gap = Math.max(gap, ground)
  }
  const peaks = head.slice(0, n).filter((y, i) => y > head[(i + n - 1) % n] && y >= head[(i + 1) % n]).length
  const travel = Math.max(...head) - Math.min(...head)
  console.log(name, ...[drift, low, gap, travel].map(round), peaks, round(minSpan))
  if (!name.startsWith('turn') && seam > 0.0001) errors.push(name + ' loop seam ' + round(seam))
  if (stance && (!contact || drift > 0.002)) errors.push(name + ' foot drift')
  if (low < -0.002 || gap > 0.003) errors.push(name + ' ground contact')
  if (minSpan < 0.158) errors.push(name + ' ankle clearance')
  if (stance && peaks !== 2) errors.push(name + ' vertical bounce')
  if (name === 'jump' && travel < 0.3) errors.push(name + ' jump height')
  mixer.stopAllAction()
}
assert.deepEqual(errors, [])
