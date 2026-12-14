// The two views in portrait.png are registered in pixels. One shared frame
// drives both the surface and its texture, including when the head turns.
import { execFileSync } from 'node:child_process'
import { frame } from './forms.mjs'
import { MathUtils } from 'three'

const scale = 3.8,
  centre = 379,
  pupil = 428,
  origin = 926,
  eyeHeight = 1664
const sq = (x) => x * x
const bell = (x, w) => Math.exp(-sq(x / w))
const { smoothstep, lerp, clamp } = MathUtils

// Row, half breadth, rear contour, face plane, projection of the nose,
// bridge width. The last two columns are relative to the plane of the cheeks.
const trace = [
  [18, 32, 999, 1197],
  [26, 72, 956, 1240],
  [55, 146, 890, 1303],
  [95, 201, 825, 1354],
  [152, 250, 780, 1386],
  [203, 275, 742, 1399],
  [275, 286, 716, 1416],
  [320, 287, 710, 1441],
  [363, 280, 713, 1454],
  [386, 274, 716, 1445, 6, 56],
  [405, 269, 718, 1419, 24, 45],
  [422, 268, 722, 1406, 35, 42],
  [440, 267, 728, 1401, 45, 41],
  [468, 268, 736, 1403, 62, 40],
  [495, 267, 748, 1408, 74, 41],
  [522, 262, 761, 1411, 88, 44],
  [543, 255, 776, 1415, 98, 46],
  [557, 252, 800, 1419, 100, 48],
  [567, 249, 829, 1421, 97, 48],
  [578, 248, 861, 1424, 89, 45],
  [585, 247, 904, 1426, 78, 39],
  [594, 246, 954, 1428, 58, 30],
  [601, 245, 1005, 1431, 37, 24],
  [608, 245, 1024, 1431, 27, 22],
  [619, 245, 1029, 1435, 24, 23],
  [642, 244, 1032, 1447, 16, 26],
  [653, 243.5, 1033.6, 1453, 11, 28],
  [667, 242.8, 1035.7, 1466],
  [678, 242, 1037.5, 1462],
  [688, 241.2, 1039.2, 1451],
  [692, 240.85, 1039.9, 1440],
  [698, 240.3, 1041, 1451],
  [710, 239, 1043.3, 1457],
  [724, 237, 1046.3, 1460],
  [739, 234, 1050, 1453],
  [751, 228, 1056, 1444],
  [772, 217, 1069, 1439],
  [797, 196, 1100, 1450],
  [820, 171, 1148, 1453],
  [843, 138, 1194, 1447],
  [860, 111, 1231, 1431],
  [873, 80, 1262, 1411],
  [881, 48, 1309, 1386],
  [884, 23, 1328, 1369],
]
function slice(y) {
  const i = Math.max(
    1,
    trace.findIndex((r) => r[0] >= y),
  )
  const a = trace[i - 1],
    b = trace[i],
    dy = b[0] - a[0],
    t = (y - a[0]) / dy
  const at = (row, k) => row[k] ?? (k === 5 ? 44 : 0)
  return [1, 2, 3, 4, 5].map((k) => {
    const p = trace[Math.max(0, i - 2)],
      q = trace[Math.min(trace.length - 1, i + 1)]
    const u = at(a, k),
      v = at(b, k)
    const m = (dy * (v - at(p, k))) / (b[0] - p[0]),
      n = (dy * (at(q, k) - u)) / (q[0] - a[0])
    return lerp(u, v, t * t * (3 - 2 * t)) + t * (1 - t) * ((1 - t) * m - t * n)
  })
}
function eyelid(a, y) {
  const x = a - 116
  const t = x / 57
  const arch = Math.max(0, 1 - t * t)
  const top = 438 - 26 * arch + 0.7 * t,
    base = 438 + 7 * arch + 0.5 * t
  const ball = bell(x, 51) * bell(y - 428, 27)
  const margin = smoothstep(1 - Math.abs(t), 0, 0.22)
  const surface =
    13 * ball + margin * (6 * bell(y - top, 4) + 3.8 * bell(y - base, 5) - 4.7 * bell(y - top + 9, 5))
  return surface
}
function depth(x, y, cos, section) {
  const [, rear, plane, nose, bridge] = section
  // Keep the short profile changes at the lips out of the jaw and temples.
  // Move the widest point gradually forward below the ears.
  const mouthMask = smoothstep(y, 613, 659) * (1 - smoothstep(y, 747, 783))
  const cheek = lerp(plane, 1440, mouthMask)
  const jawWidthAt = lerp(1076, 1236, smoothstep(y, 461, 700))
  const mid = lerp(
    lerp(rear, cheek, 0.505),
    jawWidthAt,
    smoothstep(y, 423, 505) * (1 - smoothstep(y, 747, 800)),
  )
  if (cos <= 0) return lerp(mid, rear, -cos)
  const a = Math.abs(x)
  const spot = (cx, cy, w, h) => bell(a - cx, w) * bell(y - cy, h)
  const front = lerp(mid, cheek, cos ** 0.86)
  // Orbital recess, brow ridge, zygomatic arch, then the buccal hollow.
  const socket =
    -36 * spot(116, 431, 81, 37) +
    21 * spot(110, 379, 101, 27) -
    18 * spot(219, 414, 40, 64) +
    18 * spot(159, 506, 80, 59) -
    15 * spot(186, 621, 55, 61) +
    eyelid(a, y)
  // The wings separate from the projecting tip at the nostril crease.
  const nasal =
    nose * bell(a, bridge) +
    34 * spot(54, 569, 24, 30) -
    12 * spot(70, 578, 10, 27) -
    18 * spot(35, 585, 14, 8) +
    9 * spot(0, 589, 17, 16)
  const fold = lerp(65, 112, smoothstep(y, 565, 701))
  const mouthLine = 691 + 7 * bell(a - 98, 22) - 3 * bell(a - 35, 15)
  const lip = bell(a, 87) * (1 - smoothstep(a, 104, 149))
  const mouth =
    5 * spot(16, 633, 9, 23) -
    5 * spot(0, 636, 10, 18) -
    8 * spot(fold, 633, 12, 60) -
    17 * spot(96, 691, 18, 17) +
    lip * (5 * spot(30, 671, 24, 14) - 7 * bell(y - mouthLine, 4) + 6 * bell(y - mouthLine - 23, 14)) +
    11 * spot(114, 797, 58, 50) +
    18 * spot(188, 723, 37, 67)
  return front + cos * (socket + nasal + mouth + (plane - cheek) * lip)
}
export function sculptFace() {
  const h = frame('head', 'face')
  const rows = []
  for (let i = 1; i < trace.length; i++) {
    const y0 = trace[i - 1][0],
      y1 = trace[i][0]
    const step =
      (y1 > 380 && y1 < 470) || (y1 > 532 && y1 < 614) || (y1 > 643 && y1 < 743) ? 4 : y1 < 340 ? 22 : 10
    const n = Math.ceil((y1 - y0) / step)
    for (let j = 0; j < n; j++) rows.push(lerp(y0, y1, j / n))
  }
  rows.push(trace.at(-1)[0])
  rows.reverse()
  const sections = rows.map((y) => {
    const section = slice(y)
    // The profile needs closely spaced rings around the nostrils. At the
    // sides, average the outline over 8 mm so tracing noise does not
    // introduce parallel grooves below the cheekbone.
    if (y > 355 && y < 705) {
      const breadth = [-16, -8, 0, 8, 16].reduce((sum, offset) => sum + slice(y + offset)[0], 0) / 5
      const weight = smoothstep(y, 355, 425) * (1 - smoothstep(y, 619, 705))
      section[0] = lerp(section[0], breadth, weight)
    }
    return section
  })
  h.shell(
    'face',
    rows.map((y) => [eyeHeight + (pupil - y) / scale, 1, 1]),
    144,
    1,
    ([, height], angle, j) => {
      const t = angle - 0.62 * Math.sin(angle),
        cos = Math.cos(t)
      const x = sections[j][0] * Math.sin(t)
      return [x / scale, height, (depth(x, rows[j], cos, sections[j]) - origin) / scale]
    },
  )
  for (const sign of [-1, 1]) {
    const ear = frame('head', 'ear', [sign * 68, 1641, 15])
    // Pin the front of each ear to the cheek. The helix flares out at the top.
    ear.shell(
      'ear',
      [
        [-34, 5, 7, 4],
        [-30, 10, 12, 3],
        [-20, 13, 15, 1],
        [-6, 16, 19, -1],
        [8, 17, 21, -3],
        [19, 16, 19, -4],
        [26, 12, 14, -4],
        [28, 7, 8, -4],
      ],
      24,
      0.91,
      ([x, y, z]) => [sign * (y * 0.13 - z * 0.11) + x * (1 - 0.53 * bell(y - 1, 13) * bell(z, 13)), y, z],
    )
  }
}

// ImageMagick is used only to decode the lossless source pixels.
let pixels
export function loadPortrait() {
  pixels = execFileSync('magick', ['assets/source/kestrel/portrait.png', '-depth', '8', 'rgb:-'], {
    maxBuffer: 5_000_000,
  })
  if (pixels.length !== 1536 * 1024 * 3) throw Error('Expected the 1536 × 1024 matched Kestrel portrait')
}
function sample(x, y, c) {
  x = clamp(x, 0, 1534)
  y = clamp(y, 0, 1022)
  const i = (Math.floor(y) * 1536 + Math.floor(x)) * 3 + c,
    tx = x % 1,
    ty = y % 1
  return lerp(lerp(pixels[i], pixels[i + 3], tx), lerp(pixels[i + 4608], pixels[i + 4611], tx), ty)
}
export function skinAt(x, height, z, part, ao, albedo, orm, i) {
  const y = pupil + (eyeHeight - height) * scale
  const a = Math.abs(x) * scale
  const side = origin + z * scale
  // Use the matching profile on the temples, jaw corners and back of the head.
  const mix = part === 'face' ? 1 - smoothstep(side, 1130, 1288) : 1
  const fx = centre + scale * x
  let sx = clamp(side, 816, 1366), sy = y
  if (part === 'ear') {
    sx = 984 + (z - 15) * 3.42
    sy = 510 + (1641 - height) * 3.59
  } else if (part === 'neck') {
    // Stay below the earlobe and behind the beard on the source profile.
    sx = clamp(899 + 2.03 * z, 818, 1118)
    sy = clamp(657 + (1626 - height) * 2.42, 650, 932)
  }
  const eye = bell(a - 116, 46) * bell(y - 429, 16)
  const lip = bell(a, 74) * bell(y - 694, 26)
  const gain = (1.005 - 0.24 * ao) * (0.93 + 0.07 * smoothstep(y, 319, 426))
  for (let c = 0; c < 3; c++) {
    const colour = lerp(sample(fx, y, c), sample(sx, sy, c), mix)
    albedo[i + c] = clamp(Math.round((colour * [0.985, 1.025, 1.04][c] + 3) * gain), 0, 255)
  }
  orm[i] = 255 - 80 * ao
  orm[i + 1] = 185 - 111 * eye - 32 * lip
  const tone = albedo[i + 1]
  const grain = (tone % 11) / 11 - 0.5
  return 0.043 * grain * (1 - eye)
}
