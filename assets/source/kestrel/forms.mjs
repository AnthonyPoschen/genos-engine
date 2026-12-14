// Dimensions in mm. A frame points its local -Y down a limb.
import * as T from 'three'
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js'

const up = new T.Vector3(0, -1, 0)
const point = (xyz) => new T.Vector3(...xyz)
const rotation = ([x = 0, y = 0, z = 0]) =>
  new T.Quaternion().setFromEuler(new T.Euler(...[x, y, z].map(T.MathUtils.degToRad), 'ZYX'))
export const pieces = []
const zero = [0, 0, 0]

export function frame(bone, part, at = zero, turn = zero) {
  const origin = point(at)
  const q = turn.isQuaternion ? turn : rotation(turn)
  const place = (xyz) => point(xyz).applyQuaternion(q).add(origin)
  const local = (xyz, angles) => frame(bone, part, place(xyz).toArray(), q.clone().multiply(rotation(angles)))
  function put(mat, geometry, xyz = zero, rot = zero) {
    const matrix = new T.Matrix4().compose(place(xyz), q.clone().multiply(rotation(rot)), new T.Vector3(1, 1, 1))
    geometry.applyMatrix4(matrix)
    pieces.push({ bone, part, mat, geometry })
  }
  const box = (m, p, size, r = 3, rot = zero) =>
    put(m, r ? new RoundedBoxGeometry(...size, 1, r) : new T.BoxGeometry(...size), p, rot)
  const oval = (m, p, size, rot = zero, n = 12) => put(m, new T.SphereGeometry(1, n, 8).scale(...size), p, rot)
  const drum = (m, p, r, h, rot = zero, n = 12) => put(m, new T.CylinderGeometry(r, r, h, n), p, rot)
  // Closed sections from bottom to top. Exponent 1 gives an ellipse.
  // Optional fifth field tips a ring up or down toward the front.
  function shell(m, rows, n = 16, squareness = 0.76, shape) {
    const verts = [],
      idx = []
    const bend = (x) => Math.sign(x) * Math.abs(x) ** squareness
    for (let j = 0; j < rows.length; j++) {
      const [y, w, d, z = 0, tilt = 0, x = 0] = rows[j]
      for (let i = 0; i < n; i++) {
        const a = (2 * Math.PI * (i + 0.5)) / n,
          u = bend(Math.sin(a)),
          v = bend(Math.cos(a))
        const p = [x + w * u, y + tilt * v, z + d * v]
        verts.push(...(shape ? shape(p, a, j) : p))
        const b = j * n + i,
          c = j * n + ((i + 1) % n)
        if (j) idx.push(b - n, c - n, b, b, c - n, c)
      }
    }
    const offset = n * (rows.length - 1)
    for (let i = 1; i < n - 1; i++) idx.push(0, i + 1, i, offset, offset + i, offset + i + 1)
    const g = new T.BufferGeometry()
    g.setAttribute('position', new T.Float32BufferAttribute(verts, 3))
    g.setIndex(idx)
    put(m, g)
  }
  function panel(m, xy, z, depth = 5, r = 1.5, shape) {
    const outline = new T.Shape(xy.map((v) => new T.Vector2(...v)))
    const geo = new T.ExtrudeGeometry(outline, {
      depth,
      bevelEnabled: r > 0,
      bevelThickness: r,
      bevelSize: r,
      bevelSegments: 1,
    })
    if (shape) {
      const p = geo.attributes.position
      for (let i = 0; i < p.count; i++) p.setXYZ(i, ...shape([p.getX(i), p.getY(i), p.getZ(i)]))
    }
    put(m, geo, [0, 0, z])
  }
  function cord(m, pts, r, n = 10) {
    const curve = new T.CatmullRomCurve3(pts.map(point))
    const geo = new T.TubeGeometry(curve, n, r, 6)
    const idx = Array.from(geo.index.array),
      end = 7 * n
    for (let i = 1; i < 5; i++) idx.push(0, i, i + 1, end, end + i + 1, end + i)
    geo.setIndex(idx)
    put(m, geo)
  }
  return { local, box, shell, drum, oval, panel, cord }
}

export function limb(b, part = b.name) {
  const vec = point(b.tail).sub(point(b.position))
  return frame(
    b.name,
    part,
    point(b.position).multiplyScalar(1000).toArray(),
    new T.Quaternion().setFromUnitVectors(up, vec.normalize()),
  )
}
