// Surface colours for the Three.js mesh. Both exports share the same maps.
import { crc32, deflateSync } from 'node:zlib'
import { skinAt } from './portrait.mjs'
const finishes = {
  skin: [0xbf8463, 177],
  nail: [0xd0987a, 162],
  web: [0x434a32, 226],
  edge: [0x36392b, 223],
  trim: [0x736e4d, 220],
  khaki: [0xb39d77, 217],
  canvas: [0xa68a62, 220],
  leather: [0xad895c, 205],
  sole: [0x816744, 226],
  lace: [0xd1b88d, 210],
  ink: [0x1e201f, 169],
  rubber: [0x30302e, 210],
  slate: [0x353836, 157],
  sage: [0x404439, 182],
  lens: [0x36404b, 70],
  seam: [0x917b5b, 228],
  sand: [0xd7c49d, 213],
  skinDark: [0xab7054, 191],
  flag: [0x953431, 214],
  patch: [0x594635, 218],
  tape: [0x928660, 225],
  dark: [0x29231f, 229],
}
const clamp = (x, a = 0, b = 1) => Math.max(a, Math.min(x, b))
function hash(x, y) {
  let k = Math.imul(x, 151441) + Math.imul(y, 71939)
  k = Math.imul(k ^ (k >>> 16), 0x45d9f3b)
  k = Math.imul(k ^ (k >>> 16), 0x45d9f3b)
  return ((k ^ (k >>> 16)) >>> 0) / 4294967296
}
function noise(x, y) {
  const i = Math.floor(x),
    j = Math.floor(y)
  let a = x - i,
    b = y - j
  a *= a * (3 - 2 * a)
  b *= b * (3 - 2 * b)
  return (
    (1 - b) * ((1 - a) * hash(i, j) + a * hash(i + 1, j)) +
    b * ((1 - a) * hash(i, j + 1) + a * hash(i + 1, j + 1))
  )
}
function camouflage(x, y, wood) {
  // Warp broad overlapping lobes. Narrow red-brown edges break up the
  // sage islands on the DCU. Woodland has four separate print colours.
  const u = x * 0.013 + 0.75 * noise(x * 0.024, y * 0.022) + 0.17 * noise(x * 0.054, y * 0.085)
  const v = y * 0.018 + 0.65 * noise(x * 0.018 + 31, y * 0.022) + 0.15 * noise(x * 0.065, y * 0.07 + 19)
  const a = noise(u, v) + 0.36 * noise(2.2 * u, 2 * v) + 0.09 * noise(u * 6, v * 6)
  const b = noise(u * 1.5 + 120, v * 1.25 + 47) + 0.23 * noise(4 * u, 3 * v)
  if (wood) {
    if (b > 0.87 && a < 0.91) return 0x22251e
    if (a > 0.91) return 0x8b7d54
    if (a < 0.64) return 0x33482c
    return b < 0.49 ? 0x634732 : 0x435738
  }
  if (a > 0.79 && a < 0.92 && b > 0.57) return 0x885739
  return a > 0.82 ? 0xaaa57d : 0xcfbb94
}
function badge(x, y, flag) {
  if (!flag)
    return Math.abs((x + y - 1) * 2.25 - Math.round((x + y - 1) * 2.25)) < 0.22 && Math.abs(x + y - 1) < 0.58
      ? 0x51402d
      : 0xc5ad80
  if (x > 0.57 && y < 7 / 13) {
    const j = Math.floor(y * 17)
    return Math.hypot((((x - 0.57) * 14 + (j % 2) * 0.5 + 1) % 1) - 0.5, ((y * 17) % 1) - 0.5) < 0.24
      ? 0xe0d8b9
      : 0x283852
  }
  return Math.floor(y * 13) % 2 ? 0xe2d6b7 : 0xa13830
}
const u32 = (x) => {
  const b = Buffer.alloc(4)
  b.writeUInt32BE(x)
  return b
}
function chunk(key, bytes) {
  const data = Buffer.concat([Buffer.from(key), bytes])
  return Buffer.concat([u32(bytes.length), data, u32(crc32(data))])
}
export function png(raw, size) {
  const header = Buffer.concat([u32(size), u32(size), Buffer.from([8, 2, 0, 0, 0])])
  return Buffer.concat([
    Buffer.from('89504e470d0a1a0a', 'hex'),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ])
}
// Work in rest-space millimetres. Different cut panels get different print
// offsets. Across the UV seams of one panel the cloth print stays continuous.
const byte = (v) => Math.round(clamp(v, 0, 255))
export function paint(g, p, k, occlusion, [albedo, orm], i) {
  const { mat, part, center, box } = g.piece
  const x = p[k] * 1000,
    y = p[k + 1] * 1000,
    z = p[k + 2] * 1000
  if (part === 'face' || part === 'ear' || part === 'neck')
    return skinAt(x, y, z, part, occlusion, albedo, orm, i)
  const u = x - center.x * 1000,
    v = y - center.y * 1000,
    w = z - center.z * 1000
  const a = x + z * 0.73,
    b = y - z * 0.31
  const grain = hash(Math.round(a * 1.5), Math.round(b * 1.5)) - 0.5
  const stain = noise(a * 0.035, b * 0.041) - 0.5
  const fabric = mat === 'wood' || mat === 'desert'
  let [color, rough] = finishes[mat] ?? [0, 220]
  let value = grain * 8,
    relief = 0
  if (fabric) {
    const seed = hash(Math.round(center.x * 1000), Math.round(center.y * 1000))
    const wood = mat === 'wood'
    color = camouflage(a * (wood ? 0.72 : 0.47) + 535 * seed, b * (wood ? 0.64 : 0.43) + seed * 317, wood)
    const fold = b + 0.23 * a + noise(a * 0.013, b * 0.008) * 37 + noise(a * 0.027, b * 0.028) * 13
    const creases = noise(a * 0.008, fold * 0.051) - 0.5
    const gather = part.startsWith('sleeve') || part.startsWith('trousers')
    const crinkle = (gather ? 1 : 0.44) * (creases + 0.35 * (noise(a * 0.037, fold * 0.107) - 0.5))
    const crease = Math.exp(-(((crinkle + 0.32) * 9) ** 2))
    const thread = Math.floor(a) % 5 === 0 || Math.floor(b) % 5 === 0 ? 1 : 0
    value += crinkle * 39 - crease * 20 + stain * 19 + grain * 9 + thread * 4
    relief = crinkle * 0.76 - 0.13 * crease + 0.045 * thread + 0.072 * grain
    if (y < 420) value -= clamp((420 - y) / 230) * (14 + stain * 18)
  } else if (mat === 'lens') {
    value += 31 * Math.sin(u * 0.04 + v * 0.1) + 50 * bell(v + u * 0.12 - 9, 6)
  } else if (mat === 'flag' || mat === 'patch') {
    color = badge(
      0.5 + w / (mat === 'flag' ? 94 : 65),
      0.5 - (v + Math.sign(x) * u * 0.6) / (mat === 'flag' ? 57 : 65),
      mat === 'flag',
    )
    relief = 0.08 * grain
  } else if (rough >= 200) {
    value += stain * 18 + grain * 10 + Math.sin(b * 2) * 5
    relief = grain * 0.1 + stain * 0.22 + Math.sin(b * 2) * 0.024
  }
  // Recessed perimeter stitches on flaps, webbing and sewn sleeve patches.
  if (
    (fabric || mat === 'web' || mat === 'khaki' || mat === 'flag' || mat === 'patch') &&
    (part === 'pouches' ||
      part.startsWith('cargo') ||
      part === 'otv' ||
      mat === 'web' ||
      mat === 'flag' ||
      mat === 'patch')
  ) {
    const dx = (box.max.x - center.x) * 1000 - Math.abs(u)
    const dy = (box.max.y - center.y) * 1000 - Math.abs(v)
    const dz = (box.max.z - center.z) * 1000 - Math.abs(w)
    const d = g.axis === 0 ? Math.min(dy, dz) : g.axis === 1 ? Math.min(dx, dz) : Math.min(dx, dy)
    const line = bell(d - 5, 1.6)
    const stitch = bell(d - 6, 1.04) * (Math.sin((a + b) * 1.3) > 0.08 ? 1 : 0)
    value += stitch * 46 - line * 24
    relief += stitch * 0.18 - line * 0.12
  }
  // Bending exposes the inside of these folds. Limit how much darkness
  // they inherit from their occluded rest position.
  if (part.startsWith('trousers') || part.startsWith('sleeve')) occlusion = Math.min(occlusion, 0.29)
  if (part.startsWith('hand')) occlusion *= 0.66
  const ambient = clamp(1 - occlusion * 0.82, 0.33, 1)
  for (let j = 0; j < 3; j++) albedo[i + j] = byte((((color >> (16 - 8 * j)) & 255) + value) * ambient)
  orm[i] = byte(255 * (1 - 0.85 * occlusion))
  orm[i + 1] = byte(rough + value * 0.42)
  return relief
}
const bell = (x, r) => Math.exp(-((x / r) ** 2))
