// April 2003, U.S. Army. A complete field outfit on Kestrel's original rest rig.
import { frame, limb } from './forms.mjs'
import { head } from './head.mjs'

function blend(a, b, t) {
  if (t <= 0) return [[a, 1]]
  if (t >= 1) return [[b, 1]]
  const w = t
  return [
    [a, 1 - w],
    [b, w],
  ]
}

// Alternating diagonal folds break at the elbows, cuffs, knees and boot tops.
function cloth(s) {
  return ([x, y, z], angle, j) => {
    const ripple = 1 + 0.041 * Math.sin(5 * angle + j * 0.76) + 0.029 * Math.cos(3 * angle - j * 0.65)
    return [x * ripple, y + s * 6 * Math.sin(angle + 1.15 * j) + 3 * Math.cos(3 * angle + 0.9 * j), z * ripple]
  }
}
function trousers(side, s) {
  const thigh = 'thigh_' + side,
    shin = 'shin_' + side
  const leg = frame(({ y }) => blend(shin, thigh, (y - 0.336) * 1.55), 'trousers_' + side, [s * 103, 0, 0])
  leg.shell(
    'desert',
    [
      [177, 58, 59, 2],
      [193, 65, 66, 1],
      [211, 75, 74, -3, 1],
      [230, 82, 79, -6, -2],
      [249, 69, 69, -5, -4],
      [269, 76, 79, -4, 2],
      [294, 73, 75, -8, -7],
      [355, 78, 81, -4, 10],
      [390, 75, 76, 3, 4],
      [411, 79, 82, 5, -8],
      [432, 72, 76, 12, -8],
      [451, 81, 77, 15, 8],
      [479, 76, 78, 19, 1],
      [516, 64, 62, 17],
    ],
    20,
    0.92,
    cloth(s),
  )
  // The upper and lower trouser panels overlap under the knee reinforcement.
  const top = frame(
    ({ y }) => (y > 0.79 ? blend(thigh, 'pelvis', (y - 0.79) * 1.12) : blend(thigh, shin, (0.638 - y) * 1.55)),
    'trousers_' + side,
    [s * 103, 0, 0],
  )
  top.shell(
    'desert',
    [
      [458, 57, 61, 18],
      [485, 73, 77, 18],
      [510, 76, 82, 18, -5],
      [535, 79, 86, 18, -14],
      [554, 72, 80, 17, -10],
      [580, 85, 92, 18, 4],
      [622, 86, 96, 16, 6],
      [682, 86, 103, 8],
      [762, 94, 112, 4],
      [846, 96, 114, 0],
      [912, 95, 116, 0, 0, -s * 16],
      [961, 78, 90, 0, 0, -s * 25],
    ],
    20,
    0.92,
    cloth(s),
  )
  const pocket = frame(thigh, 'cargo_' + side, [s * 185, 700, 7], [0, s * 79, -3 * s])
  pocket.box('desert', [0, 0, 0], [148, 158, 39], 13)
  for (const x of [-48, 0, 48]) pocket.box('desert', [x, -8, 18], [42, 125, 13], 5)
  pocket.box('khaki', [0, 42, 19], [147, 55, 17], 6, [-9, 0, 0])
  pocket.box('desert', [0, 46, 21], [150, 53, 19], 6, [-9, 0, 0])
  // Stitched knee reinforcement between the two folds.
  const knee = frame(({ y }) => blend(shin, thigh, 0.5 + (y - 0.49) * 1.25), 'trousers_' + side, [s * 103, 0, 0])
  knee.shell(
    'desert',
    [
      [433, 61, 64, 16],
      [457, 74, 79, 17],
      [480, 77, 84, 20],
      [502, 78, 84, 19],
      [535, 71, 80, 20, -5],
      [549, 56, 66, 17],
    ],
    16,
    0.9,
  )
  boots(side, s)
}
function boots(side, s) {
  const b = frame('foot_' + side, 'boot_' + side, [100 * s, 0, 0])
  // The contact span stays at the heel and toe pivots of the existing animation.
  const foot = ([x, y, z]) => [x * (1 + 0.085 * Math.sin((z - 65) * 0.021)), y, z]
  b.shell(
    'sole',
    [
      [1, 61, 139, 64],
      [12, 66, 144, 64],
      [28, 67, 145, 64],
      [34, 65, 144, 64],
    ],
    24,
    0.56,
    foot,
  )
  b.shell(
    'canvas',
    [
      [29, 66, 145, 64],
      [38, 66, 146, 64],
      [42, 65, 144, 64],
    ],
    24,
    0.56,
    foot,
  )
  b.shell(
    'leather',
    [
      [37, 64, 144, 64],
      [52, 65, 144, 64],
      [68, 64, 139, 61, -4],
      [85, 61, 125, 52, -9],
      [100, 58, 102, 30, -15],
      [127, 56, 77, 5, -18],
      [158, 56, 68, -3],
      [183, 55, 64, -3],
      [216, 53, 59, -4],
    ],
    24,
    0.68,
    foot,
  )
  b.shell(
    'canvas',
    [
      [119, 56, 68, -6],
      [154, 59, 69, -5],
      [201, 58, 64, -5],
      [222, 55, 61, -5],
    ],
    18,
    0.8,
  )
  b.box('leather', [0, 100, -60], [85, 122, 29], 12, [-2, 0, 0])
  for (const sign of [-1, 1]) {
    b.box('leather', [sign * 51, 140, 25], [12, 130, 29], 5, [-8, sign * 19, 0])
    b.box('leather', [sign * 49, 142, -29], [11, 114, 27], 4, [14, -sign * 19, 0])
  }
  // Laces follow the instep and cross the tongue between opposing eyelets.
  const rows = [
    [85, 134],
    [94, 114],
    [106, 93],
    [121, 81],
    [139, 72],
    [158, 67],
    [178, 64],
    [195, 62],
  ]
  b.shell(
    'canvas',
    [
      [73, 31, 16, 130, -4],
      [86, 35, 20, 113, -4],
      [110, 35, 22, 70],
      [128, 35, 21, 57],
      [160, 36, 22, 44],
      [204, 37, 22, 40],
    ],
    14,
    0.66,
  )
  for (const sign of [-1, 1]) {
    const edge = rows.map(([y, z]) => [sign * 32, y - 3, z - 9])
    b.cord('leather', edge, 8, 15)
    for (let j = 0; j < rows.length; j++) {
      const [x, y, z] = edge[j]
      b.drum('sole', [x, y + 3, z + 6], 6, 6, [65, sign * 19, 0], 10)
      if (!j) continue
      const [, a, c] = edge[j - 1]
      b.cord(
        'lace',
        [
          [x, y + 3, z + 7],
          [sign * 17, y + 3, z + 11],
          [0, (y + a) * 0.5 + 6, (z + c) * 0.5 + 15 + sign * 1.8],
          [-sign * 17, a + 5, c + 10],
          [-x, a + 3, c + 6],
        ],
        2.65,
        6,
      )
    }
  }
  for (let j = 0; j < 10; j++) {
    const z = -53 + j * 26
    const width = (61 + 4 * Math.sin((z - 65) * 0.021)) * (j === 0 || j === 9 ? 0.91 : 1)
    b.box('sole', [0, 9, z], [width * 1.89, 16, 20], 1)
    for (const sign of [-1, 1]) b.box('sole', [sign * width, 13, z], [13, 21, 16], 2, [0, sign * 10, 0])
  }
}
function sleeves(bones, side, s) {
  const upper = bones['upper_arm_' + side],
    fore = bones['forearm_' + side]
  const axis = upper.tail.map(
    (v, i) => (v - upper.position[i]) / Math.hypot(...upper.tail.map((p, j) => p - upper.position[j])),
  )
  const elbow = (p) =>
    p
      .clone()
      .sub({ x: fore.position[0], y: fore.position[1], z: fore.position[2] })
      .dot({ x: axis[0], y: axis[1], z: axis[2] })
  const arm = limb(
    { ...upper, name: (p) => blend(upper.name, fore.name, (elbow(p) + 0.116) * 1.62) },
    'sleeve_' + side,
  )
  arm.shell(
    'desert',
    [
      [-331, 47, 48, 0],
      [-315, 60, 57],
      [-294, 64, 65],
      [-271, 66, 60, 0, 10],
      [-250, 62, 61, 0, 6],
      [-232, 73, 72, 0, -6],
      [-211, 68, 68, 0, 5],
      [-173, 76, 76],
      [-115, 75, 73],
      [-52, 79, 80],
      [-3, 73, 74],
      [23, 62, 63],
      [40, 44, 48],
      [51, 26, 28],
    ],
    18,
    0.94,
    cloth(s),
  )
  const joint = limb({ ...fore, name: () => blend(upper.name, fore.name, 0.5) }, 'sleeve_' + side)
  joint.oval('desert', [0, 0, 0], [63, 63, 64])
  const f = limb(
    { ...fore, name: (p) => blend(fore.name, upper.name, (0.122 - elbow(p)) * 1.62) },
    'sleeve_' + side,
  )
  f.shell(
    'desert',
    [
      [-249, 39, 43],
      [-220, 45, 45],
      [-201, 55, 52, -2, 8],
      [-179, 49, 53, 1, 5],
      [-141, 61, 59, 0, -8],
      [-116, 56, 57, 0, 8],
      [-91, 64, 66, 0, 7],
      [-68, 63, 63, 0, -6],
      [-47, 68, 64, 0, -5],
      [-24, 60, 62, 2, 2],
      [0, 64, 63],
      [31, 51, 54],
    ],
    16,
    0.91,
    cloth(-s),
  )
  f.shell(
    'desert',
    [
      [-251, 43, 45],
      [-245, 45, 47],
      [-213, 48, 50],
      [-209, 46, 48],
    ],
    16,
    0.9,
  )
  f.box('khaki', [s * 43, -231, 0], [8, 30, 53], 4)
  f.drum('seam', [s * 48, -231, 8], 6, 4, [0, 0, 90], 8)
  const patch = limb(upper).local([s * 69, -94, 0], [0, s * 90, 0])
  const w = s < 0 ? 94 : 65,
    h = s < 0 ? 57 : 65
  patch.box('khaki', [0, 0, -6], [w + 6, h + 6, 18], 5)
  patch.box(s < 0 ? 'flag' : 'patch', [0, 0, 4], [w, h, 5], 1)
  hands(bones, side, s)
}
function hands(bones, side, s) {
  const part = 'hand_' + side
  const hand = limb(bones[part], part)
  hand.shell(
    'skin',
    [
      [-108, 10, 34, -6],
      [-98, 17, 44, -7],
      [-84, 21, 49, -6],
      [-71, 20, 49, -6],
      [-54, 22, 46, -4],
      [-24, 22, 37],
      [-5, 21, 32],
      [9, 22, 32],
    ],
    18,
    0.9,
  )
  for (const digit of ['index', 'middle', 'ring', 'pinky']) {
    const knuckle = bones[digit + '_1_' + side].position.map((x) => x * 1000)
    const wrist = bones[part].position.map((x) => x * 1000)
    const palm = frame(part, part)
    const start = knuckle.map((x, i) => x * 0.86 + wrist[i] * 0.14)
    palm.oval('skin', start, [15, 23, 15], [0, 0, s * 29])
  }
  hand.oval('skin', [-s * 10, -40, 23], [21, 40, 22], [0, s * 12, 0])
  for (const digit of ['thumb', 'index', 'middle', 'ring', 'pinky']) {
    for (let j = 1; j <= 3; j++) {
      const b = bones[digit + '_' + j + '_' + side],
        finger = limb(b, part)
      const len = 1000 * Math.hypot(...b.tail.map((v, i) => v - b.position[i]))
      const r = (digit === 'thumb' ? 13 : digit === 'pinky' ? 9.3 : 11.5) - j * 0.72
      finger.shell(
        'skin',
        [
          [-len - r * 0.7, r * 0.53, r * 0.52],
          [-len - r * 0.47, r * 0.78, r * 0.8],
          [-len, r * 0.96, r * 0.97],
          [-len * 0.48, r * 0.94, r * 0.93],
          [-2, r * 1.05, r],
          [2, r * 1.04, r],
          [r * 0.72, r * 0.72, r * 0.74],
        ],
        10,
        0.95,
      )
      if (j === 3) finger.oval('nail', [s * r * 0.89, -len * 0.69, 0], [1.05, len * 0.4, r * 0.61], [], 8)
    }
  }
}
function uniform() {
  const hips = frame('pelvis', 'trousers')
  hips.shell(
    'desert',
    [
      [849, 129, 90, 0],
      [875, 161, 119, 0],
      [904, 176, 124, -4],
      [953, 174, 122, -4],
      [1030, 156, 107, 3],
    ],
    22,
    0.89,
    cloth(1),
  )
  const coat = frame(({ y }) => blend('pelvis', 'spine_1', (y - 0.93) * 0.88), 'blouse')
  coat.shell(
    'desert',
    [
      [892, 188, 144, 0],
      [913, 191, 141, -4],
      [991, 181, 127, -1, 6],
      [1038, 166, 118, 0],
      [1071, 168, 122, 0],
      [1098, 155, 112, 0],
      [1180, 146, 112, 0],
    ],
    24,
    0.82,
    cloth(1),
  )
  const shirt = frame('chest', 'blouse')
  shirt.shell(
    'desert',
    [
      [1130, 148, 118, 0],
      [1297, 172, 124, 15],
      [1378, 193, 124, 24],
      [1444, 215, 103, 49],
      [1478, 194, 92, 49],
      [1509, 119, 83, 45],
      [1525, 71, 67, 42],
    ],
    24,
    0.82,
    cloth(1),
  )
  for (const s of [-1, 1]) {
    const p = frame('pelvis', 'blouse', [s * 100, 986, 116], [0, s * 24, -s * 5])
    p.box('desert', [0, 0, 0], [135, 138, 27], 8)
    p.box('khaki', [0, 31, 14], [131, 50, 10], 3)
    p.box('desert', [0, 36, 15], [134, 49, 13], 4)
    shirt.box('desert', [s * 68, 1493, 98], [84, 54, 36], 9, [14, s * 33, -s * 27])
  }
}
function vest() {
  const chest = frame('chest', 'otv')
  const body = frame('chest', 'otv')
  body.shell(
    'wood',
    [
      [1083, 163, 129, 5],
      [1098, 181, 138, 2],
      [1152, 184, 143, 3],
      [1233, 182, 148, 6],
      [1326, 179, 150, 12],
      [1391, 174, 142, 23],
      [1435, 149, 129, 31],
      [1472, 137, 111, 37],
      [1490, 103, 85, 42],
    ],
    24,
    0.61,
  )
  // The centre closure and horizontal olive webbing follow the front and back panels.
  for (const s of [-1, 1]) {
    body.box('edge', [s * 14, 1263, 158], [28, 287, 14], 4, [4, 0, 0])
    body.box('wood', [s * 14, 1264, 163], [26, 289, 15], 4, [4, 0, 0])
    const strap = chest.local([s * 126, 1426, 117], [25, s * 11, s * 3])
    strap.box('wood', [0, 0, 0], [74, 146, 58], 13)
    strap.box('web', [0, 21, 22], [69, 64, 28], 8)
    strap.box('edge', [0, 4, 35], [60, 17, 7], 3)
    strap.box('web', [0, 18, 37], [30, 38, 7], 2)
    strap.box('rubber', [0, 28, 41], [41, 26, 6], 2)
    strap.box('web', [0, 28, 45], [28, 15, 4], 1)
    strap.box('edge', [0, 27, 47], [26, 3, 2], 0)
    chest.box('wood', [s * 133, 1461, 32], [72, 65, 221], 18, [4, s * 4, -s * 4])
    chest.box('web', [s * 122, 1418, -67], [62, 160, 45], 9, [-26, -s * 6, 0])
    for (const y of [1126, 1178, 1230, 1331, 1383]) {
      const z = 154 + (y - 1200) * 0.067
      body.box('web', [s * 65, y, z], [107, 23, 8], 2, [0, s * 5, 0])
      body.box('web', [s * 139, y, z - 26], [57, 22, 8], 2, [0, s * 34, 0])
      for (const x of [36, 74, 108]) body.box('edge', [s * x, y, z + 4 - (x - 65) * 0.086], [3, 20, 4], 0)
    }
    for (const y of [1139, 1190, 1241]) {
      body.box('web', [s * 181, y, 0], [10, 25, 162], 3)
      body.box('web', [s * 146, y, -109], [86, 25, 10], 2, [0, -s * 41, 0])
    }
  }
  // Shoulder yoke and stand-up collar.
  chest.shell(
    'wood',
    [
      [1437, 110, 106, 37, -19],
      [1477, 113, 106, 43, -21],
      [1528, 96, 88, 38, -22],
      [1535, 82, 81, 37, -20],
    ],
    24,
    0.89,
  )
  chest.shell(
    'edge',
    [
      [1529, 95, 90, 38, -22],
      [1536, 94, 89, 38, -22],
      [1539, 85, 80, 38, -22],
    ],
    24,
    0.89,
  )
  chest.box('wood', [0, 1460, 159], [124, 94, 33], 14, [-14, 0, 0])
  chest.box('web', [0, 1453, 178], [107, 25, 5], 2, [-14, 0, 0])
  chest.box('edge', [0, 1450, 181], [98, 6, 3], 0.9, [-14, 0, 0])
  for (const s of [-1, 1]) chest.drum('slate', [s * 44, 1454, 182], 5, 4, [76, 0, 0])
  for (let y = 1300; y <= 1380; y += 40) chest.drum('edge', [0, y, 175 + (y - 1300) * 0.07], 7, 5, [94, 0, 0])
  body.shell(
    'web',
    [
      [1083, 169, 133, 4],
      [1090, 181, 142, 3],
      [1101, 183, 143, 3],
    ],
    24,
    0.61,
  )
  // Stagger the pouches and their flaps around the waist.
  for (const s of [-1, 1]) {
    const low = frame('chest', 'pouches')
    for (let i = 0; i < 2; i++) {
      const p = low.local(
        [s * (41 + i * 80), 1186 + (s > 0 ? 4 : -7) + i * 10, 178 - i * 18],
        [4, s * (i ? 21 : 3), -2 * s],
      )
      p.shell(
        'wood',
        [
          [-78, 29, 20, -2],
          [-74, 36, 28, -2],
          [-58, 39, 34],
          [-34, 37, 31],
          [-16, 39, 32],
          [15, 38, 31],
          [49, 39, 33],
          [69, 36, 31],
          [76, 29, 24],
        ],
        16,
        0.42,
      )
      for (const side of [-1, 1])
        p.cord(
          'edge',
          [
            [side * 34, -62, 21],
            [side * 36, -24, 27],
            [side * 35, 25, 25],
            [side * 34, 64, 25],
          ],
          1.9,
          6,
        )
      p.box('edge', [0, 13, 27], [75, 87, 18], 6)
      p.box('wood', [0, 18, 30], [76, 87, 17], 6, [-4, 0, 0])
      p.box('web', [0, 54, 32], [68, 7, 10], 1)
      p.box('edge', [0, -19, 41], [42, 6, 3], 1)
      p.box('trim', [0, -32, 43], [13, 29, 4], 1)
      p.drum('slate', [0, -31, 46], 4, 2, [90, 0, 0], 10)
      p.box('web', [0, -24, 40], [23, 43, 5], 1)
      p.drum('ink', [0, -31, 44], 6, 3, [90, 0, 0], 10)
      p.box('web', [0, -57, 30], [67, 12, 5], 1)
    }
    const side = low.local([s * 166, 1141, -74], [-2, s * 118, 0])
    side.box('wood', [0, 0, 0], [112, 146, 69], 18)
    side.box('web', [0, 29, 24], [109, 69, 34], 9)
    side.box('edge', [0, 2, 41], [23, 54, 5], 2)
    side.box('rubber', [0, -12, 46], [31, 18, 8], 3)
  }
  chest.box('wood', [0, 1317, -142], [218, 328, 80], 24)
  chest.box('web', [0, 1356, -175], [189, 179, 35], 14)
  for (let j = 0; j < 3; j++) chest.box('edge', [0, 1322 - 51 * j, -185], [197, 19, 12], 3)
  for (const s of [-1, 1]) chest.box('web', [s * 83, 1315, -181], [24, 289, 18], 6)
  chest.cord(
    'edge',
    [
      [77, 1445, -160],
      [107, 1496, -55],
      [121, 1499, 69],
      [134, 1430, 161],
      [120, 1358, 177],
      [83, 1332, 178],
    ],
    7,
    18,
  )
  chest.box('ink', [80, 1329, 179], [36, 16, 14], 3, [0, 0, 16])
}

// Kestrel's original decorative silhouette, carried on the back.
function prop() {
  const p = frame('chest', 'slung_rifle', [0, 1318, -222], [0, 0, -47])
  p.panel(
    'ink',
    [
      [-39, -422],
      [40, -422],
      [34, -360],
      [16, -308],
      [20, -226],
      [75, -195],
      [72, -164],
      [27, -176],
      [29, -99],
      [108, -82],
      [122, -31],
      [32, -41],
      [26, 168],
      [12, 190],
      [11, 379],
      [-10, 379],
      [-13, 192],
      [-30, 159],
      [-31, 12],
      [-60, 0],
      [-63, -150],
      [-34, -158],
      [-31, -292],
    ],
    -19,
    38,
    4,
  )
  p.box('slate', [0, 78, 0], [67, 186, 54], 7)
  p.box('sage', [0, -100, 0], [77, 149, 56], 8)
  p.box('rubber', [0, -395, 0], [90, 72, 56], 7)
  p.box('ink', [0, 146, 0], [69, 21, 55], 3)
  p.box('slate', [0, 355, 0], [34, 88, 36], 4)
  for (let j = 0; j < 4; j++) p.box('ink', [0, 19 + 30 * j, -28], [55, 10, 4], 1)
}
export function suit(rig) {
  const bones = Object.fromEntries(rig.bones.map((b) => [b.name, b]))
  head()
  uniform()
  for (const s of [1, -1]) {
    const side = s > 0 ? 'l' : 'r'
    sleeves(bones, side, s)
    trousers(side, s)
  }
  vest()
  prop()
}
