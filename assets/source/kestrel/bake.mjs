// Unwrap each closed piece in six directions. A separate island per direction
// leaves room to paint shadows where two pieces meet without repeating them.
import { paint, png } from './palette.mjs'
const size = 2048,
  pad = 4
const groups = []
export function island(piece, axis, sign) {
  const key = 2 * axis + (sign < 0 ? 1 : 0)
  if (!piece.sides[key]) {
    const group = {
      piece,
      axis,
      sign,
      corners: [],
      left: Infinity,
      top: Infinity,
      right: -Infinity,
      bottom: -Infinity,
    }
    groups.push(group)
    piece.sides[key] = group
  }
  return piece.sides[key]
}
export function corner(g, vertex, normal, index) {
  const coords = vertex.toArray()
  const u = coords[(g.axis + 1) % 3] * g.sign,
    v = coords[(g.axis + 2) % 3]
  g.left = Math.min(g.left, u)
  g.right = Math.max(g.right, u)
  g.top = Math.min(g.top, v)
  g.bottom = Math.max(g.bottom, v)
  g.corners.push({ u, v, coords, normal, index })
}
function pack() {
  for (let density = 850; density >= 280; density -= 20) {
    for (const g of groups) {
      // Only the forward island needs the full resolution of the portrait.
      const name = g.piece.part
      if (name === 'face') g.scale = g.axis === 2 && g.sign > 0 ? 3700 : 930
      else if (name === 'ear') g.scale = 1930
      else if (name === 'neck') g.scale = 735
      else g.scale = density * (name === 'helmet' ? 1.25 : 1)
      g.w = Math.ceil((g.right - g.left) * g.scale) + 2 * pad + 1
      g.h = Math.ceil((g.bottom - g.top) * g.scale) + 2 * pad + 1
    }
    // Fit shorter pieces beside the tall portrait without reserving
    // an entire atlas row at its height. Each span has a level top.
    groups.sort((a, b) => b.h - a.h || b.w - a.w)
    const spans = [{ x: 0, y: 0, w: size }]
    let fits = true
    for (const g of groups) {
      let x, y = size, first, last
      for (let i = 0; i < spans.length; i++) {
        const start = spans[i].x
        if (start + g.w > size) break
        let top = 0
        for (let j = i; j < spans.length; j++) {
          const s = spans[j]
          top = Math.max(top, s.y)
          if (top >= y) break
          if (s.x + s.w >= start + g.w) {
            x = start
            y = top
            first = i
            last = j
            break
          }
        }
      }
      if (y + g.h > size) {
        fits = false
        break
      }
      const end = spans[last]
      const remainder = end.x + end.w - (x + g.w)
      const replacement = [{ x, y: y + g.h, w: g.w }]
      if (remainder) replacement.push({ x: x + g.w, y: end.y, w: remainder })
      spans.splice(first, last - first + 1, ...replacement)
      g.x = x + pad + 0.5
      g.y = y + pad + 0.5
    }
    if (fits) {
      console.log(groups.length, 'islands at', density, 'texels/m')
      return
    }
  }
  throw Error('Atlas overflow')
}

// Rasterize the same triangles in texture space and in directional depth maps.
function triangle(a, b, c, stride, visit) {
  const [x, y] = a,
    ux = b[0] - x,
    uy = b[1] - y,
    vx = c[0] - x,
    vy = c[1] - y
  const det = ux * vy - uy * vx
  if (Math.abs(det) < 1e-10) return
  const x0 = Math.ceil(Math.min(x, b[0], c[0])),
    x1 = Math.floor(Math.max(x, b[0], c[0]))
  const y0 = Math.ceil(Math.min(y, b[1], c[1])),
    y1 = Math.floor(Math.max(y, b[1], c[1]))
  for (let j = y0; j <= y1; j++)
    for (let i = x0; i <= x1; i++) {
      const s = ((i - x) * vy - (j - y) * vx) / det,
        t = (ux * (j - y) - uy * (i - x)) / det
      if (s >= -1e-6 && t >= -1e-6 && s + t <= 1.000001) visit(j * stride + i, 1 - s - t, s, t)
    }
}

function occlusion(mesh, samples, points) {
  const dim = 1280,
    depth = new Float32Array(dim * dim)
  const shadow = new Float32Array(samples.length),
    sum = new Float32Array(samples.length)
  const projected = mesh.vertices.map(() => [0, 0, 0])
  // Uniform directions on the sphere. Weight visibility by projected area.
  const count = 52
  for (let r = 0; r < count; r++) {
    const y = 1 - (2 * (r + 0.5)) / count,
      h = Math.sqrt(1 - y * y)
    const u = Math.cos(r * 2.399963),
      v = Math.sin(r * 2.399963)
    function project(x, b, z, out) {
      out[0] = dim * (0.5 + 0.465 * (v * x - u * z))
      out[1] = dim * (0.5 + 0.465 * (h * (b - 0.9) - y * (u * x + v * z)))
      out[2] = h * (u * x + v * z) + y * (b - 0.9)
    }
    depth.fill(-2)
    for (let i = 0; i < projected.length; i++) {
      const a = mesh.vertices[i]
      project(a[1], a[2], a[3], projected[i])
    }
    for (const [, f] of mesh.faces) {
      const a = projected[f[0] - 1],
        b = projected[f[1] - 1],
        c = projected[f[2] - 1]
      triangle(a, b, c, dim, (px, s, t, w) => {
        const d = a[2] * s + b[2] * t + c[2] * w
        if (depth[px] < d) depth[px] = d
      })
    }
    const p = [0, 0, 0]
    for (let j = 0; j < samples.length; j++) {
      const k = samples[j] * 6
      const cos = h * (points[k + 3] * u + points[k + 5] * v) + y * points[k + 4]
      if (cos < 0.1) continue
      project(points[k], points[k + 1], points[k + 2], p)
      const delta = depth[Math.round(p[1]) * dim + Math.round(p[0])] - p[2]
      sum[j] += cos
      if (delta > 0.0016 / cos) shadow[j] += cos / (1 + 3 * delta)
    }
  }
  return shadow.map((s, i) => s / Math.max(0.01, sum[i]))
}

export function atlas(mesh, uv) {
  pack()
  const area = size * size
  const points = new Float32Array(area * 6),
    ids = new Uint16Array(area)
  const samples = []
  for (const [id, g] of groups.entries()) {
    const coords = g.corners.map(({ u, v, index }) => {
      const x = g.x + g.scale * (u - g.left),
        y = g.y + g.scale * (v - g.top)
      const a = (uv[2 * index] = x / size),
        b = (uv[2 * index + 1] = y / size)
      mesh.uvs[index].push(a, b)
      return [x - 0.5, y - 0.5]
    })
    for (let j = 0; j < coords.length; j += 3) {
      const a = g.corners[j],
        b = g.corners[j + 1],
        c = g.corners[j + 2]
      triangle(coords[j], coords[j + 1], coords[j + 2], size, (i, s, t, w) => {
        if (!ids[i]) samples.push(i)
        ids[i] = id + 1
        for (let k = 0; k < 3; k++) {
          points[6 * i + k] = a.coords[k] * s + b.coords[k] * t + c.coords[k] * w
          points[6 * i + 3 + k] = a.normal[k]
        }
      })
    }
  }
  const ao = occlusion(mesh, samples, points)
  const maps = Array.from({ length: 3 }, () => Buffer.alloc((1 + size * 3) * size))
  const index = (i) => i * 3 + 1 + Math.floor(i / size)
  const relief = new Float32Array(area)
  for (let j = 0; j < samples.length; j++) {
    const i = samples[j],
      g = groups[ids[i] - 1]
    relief[i] = paint(g, points, i * 6, ao[j], maps, index(i))
  }
  for (const i of samples) {
    const k = index(i),
      id = ids[i]
    const at = (j) => (ids[j] === id ? relief[j] : relief[i])
    let x = at(i - 1) - at(i + 1),
      y = at(i + size) - at(i - size)
    const d = 127 / Math.sqrt(1 + x * x + y * y)
    maps[2][k] = 128 + d * x
    maps[2][k + 1] = 128 + d * y
    maps[2][k + 2] = 128 + d
  }
  // Copy edge colours outwards, including thin triangles and tiny islands.
  for (let pass = 0; pass < pad + 1; pass++) {
    const prev = ids.slice()
    for (let i = 0; i < area; i++)
      if (!prev[i]) {
        const from = prev[i - 1]
          ? i - 1
          : prev[i + 1]
            ? i + 1
            : prev[i - size]
              ? i - size
              : prev[i + size]
                ? i + size
                : -1
        if (from < 0) continue
        ids[i] = prev[from]
        const k = index(i),
          j = index(from)
        for (const m of maps) {
          m[k] = m[j]
          m[k + 1] = m[j + 1]
          m[k + 2] = m[j + 2]
        }
      }
  }
  return { albedo: png(maps[0], size), orm: png(maps[1], size), normal: png(maps[2], size) }
}
