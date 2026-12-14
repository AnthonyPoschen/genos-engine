// Kestrel head and neck, with the helmet following the original head joint.
import { frame } from './forms.mjs'
import { sculptFace } from './portrait.mjs'
const centre = [0, 1660, 40]
export function head() {
  sculptFace()
  const neck = frame((p) => {
    const t = 0.5 + (p.y - 1.565) * 1.8
    return t === 1
      ? [['neck_2', 1]]
      : t === 0
        ? [['neck_1', 1]]
        : [
            ['neck_1', 1 - t],
            ['neck_2', t],
          ]
  }, 'neck')
  neck.shell(
    'skinDark',
    [
      [1460, 75, 79, 34],
      [1503, 65, 64, 36],
      [1552, 54, 57, 33],
      [1589, 55, 58, 29],
      [1626, 56, 58, 31],
    ],
    20,
    0.94,
  )
  helmet()
}
function helmet() {
  const h = frame('head', 'helmet', centre)
  // The back skirt sits below the ears. The front lip kicks out above the brow.
  const brim = ([x, y, z], a) => [x, y + 11 * Math.max(0, Math.cos(a)) ** 2, z]
  h.shell(
    'edge',
    [
      [-13, 102, 125, 0, 33],
      [-6, 105, 134, 0, 33],
    ],
    36,
    0.95,
    brim,
  )
  h.shell(
    'desert',
    [
      [-8, 108, 136, 0, 33],
      [-2, 109, 138, 0, 33],
      [6, 106, 132, -1, 31],
      [19, 101, 120, -3, 29],
    ],
    36,
    0.95,
    brim,
  )
  h.shell(
    'desert',
    [
      [2, 102, 122, -3, 38],
      [21, 104, 124, -5, 28],
      [50, 104, 120, -7, 15],
      [76, 100, 116, -7, 6],
      [99, 91, 104, -8],
      [119, 75, 87, -8],
      [133, 52, 65, -8],
      [141, 28, 37, -8],
      [143, 12, 19, -8],
    ],
    36,
    0.95,
  )
  h.shell(
    'khaki',
    [
      [29, 106, 125, -4, 24],
      [47, 106, 123, -5, 20],
    ],
    32,
    0.95,
  )
  h.shell(
    'rubber',
    [
      [47, 107, 125, -5, 17],
      [76, 105, 121, -6, 10],
    ],
    32,
    0.95,
  )
  for (const s of [-1, 1]) {
    h.box('edge', [s * 34, 10, -122], [28, 27, 9], 2, [0, -s * 15, 0])
    h.box('sand', [s * 34, 11, -128], [16, 15, 4], 1, [0, -s * 15, 0])
    h.cord(
      'seam',
      [
        [s * 34, 135, 26],
        [s * 61, 115, 59],
        [s * 76, 88, 70],
        [s * 87, 61, 61],
      ],
      1.45,
    )
    h.box('ink', [s * 106, 58, 6], [6, 36, 23], 3)
    h.box('slate', [s * 110, 58, 5], [6, 22, 12], 2)
    // Soft web chin strap and buckle.
    h.box('web', [s * 76, -12, 39], [12, 99, 6], 2, [-28, s * 28, -s * 13])
    h.cord(
      'web',
      [
        [s * 85, 14, 30],
        [s * 75, -34, 48],
        [s * 66, -75, 53],
        [s * 44, -105, 73],
        [0, -117, 79],
      ],
      6.5,
    )
    h.box('edge', [s * 69, -50, 54], [19, 23, 14], 2, [-24, s * 20, -s * 16])
    h.box('ink', [s * 73, -50, 60], [14, 13, 8], 1, [-24, s * 20, -s * 16])
  }
  h.shell(
    'web',
    [
      [-121, 25, 16, 73],
      [-118, 36, 22, 76],
      [-112, 33, 19, 75],
    ],
    14,
  )
  // A continuous smoke lens in a soft, notched frame, stowed above the brim.
  const g = h.local([0, 85, 114], [-19, 0, 0])
  function lens(name, k, z, depth) {
    const edge = [
      [0, -5],
      [14, -23],
      [30, -31],
      [67, -29],
      [89, -17],
      [94, 16],
      [83, 28],
      [39, 34],
      [0, 33],
    ]
    const xy = [
      ...edge,
      ...edge
        .slice(1, -1)
        .reverse()
        .map(([x, y]) => [-x, y]),
    ]
    g.panel(
      name,
      xy.map(([x, y]) => [x * k, y * k]),
      z,
      depth,
      2,
      ([x, y, z]) => [x, y, z - 0.0028 * x * x],
    )
  }
  lens('rubber', 1, -16, 21)
  lens('ink', 0.97, 5, 5)
  lens('lens', 0.89, 10, 3)
  for (const s of [-1, 1]) {
    h.box('rubber', [s * 95, 76, 63], [22, 48, 70], 8, [-12, -s * 23, s * 7])
    h.box('slate', [s * 104, 74, 64], [7, 35, 38], 3, [-12, -s * 23, s * 7])
    for (let i = 0; i < 4; i++)
      h.box('ink', [s * (109 - 2 * i), 74, 50 + i * 8], [4, 24, 3], 0.6, [-12, -s * 23, s * 7])
  }
}
