// Motion authored in Three.js. Nothing here reads a Genos clip.
// Metres, seconds, +Z forward. X is the character's left.
import * as T from 'three'
import { readFileSync } from 'node:fs'

export const rig = JSON.parse(readFileSync('assets/rigs/humanoid.skeleton'))
const rest = Object.fromEntries(rig.bones.map((b) => [b.name, new T.Vector3(...b.position)]))
const { sin, cos, PI, sqrt, max, min } = Math
const TAU = 2 * PI,
  D = PI / 180
const vec = (x, y, z) => new T.Vector3(x, y, z)
const turn = (x = 0, y = 0, z = 0) => new T.Quaternion().setFromEuler(new T.Euler(x * D, y * D, z * D, 'ZYX'))
const angles = (q) =>
  new T.Euler()
    .setFromQuaternion(q, 'ZYX')
    .toArray()
    .slice(0, 3)
    .map((a) => +(a / D).toFixed(5))
const inverse = (q) => q.clone().invert()
const local = (parent, q) => inverse(parent).multiply(q)
const smooth = (t, a, b) => T.MathUtils.smoothstep(t, a, b)
const ramp = (t, a, b, c, d) => smooth(t, a, b) * (1 - smooth(t, c, d))
const mix = T.MathUtils.lerp
const sides = [
  [1, 'l'],
  [-1, 'r'],
]
const d1 = rest.thigh_l.distanceTo(rest.shin_l),
  d2 = rest.shin_l.distanceTo(rest.foot_l)
const up = vec(0, 1, 0)

// Each stride begins with left contact. A walk overlaps supports, a run
// has a flight. Travel speed specifies the treadmill speed in the editor.
export const motions = [
  ['idle', 3.6],
  ['walk_f', 1, 0, 1.2, 0.6],
  ['walk_b', 1, 0, -0.83, 0.61],
  ['walk_l', 0.8, 0.46, 0, 0.59],
  ['walk_r', 0.8, -0.46, 0, 0.59],
  ['walk_fl', 1, 0.35, 0.94, 0.59],
  ['walk_fr', 1, -0.35, 0.94, 0.59],
  ['run_f', 0.7, 0, 2.98, 0.33],
  ['sprint', 0.6, 0, 4.17, 0.28],
  ['crouch_idle', 3.0],
  ['crouch_walk_f', 1.4, 0, 0.78, 0.64],
  ['turn_l_90', 1.2],
  ['turn_r_90', 1.2],
  ['jump', 1.7],
  ['look_around', 4],
  ['wave', 2.4],
  ['bow', 2.2],
]

// A flat foot rests on the sole. Roll onto its heel and toe without
// translating the contact point. The ankle moves as a result.
function foot(x, z, lift, pitch, yaw) {
  const ankle = vec(0, 0.079, 0)
  const pivot = vec(0, 0, pitch > 0 ? 0.202 : -0.074)
  const aim = turn(0, yaw)
  ankle.sub(pivot).applyQuaternion(turn(pitch)).add(pivot).applyQuaternion(aim)
  return { at: ankle.add(vec(x, lift, z)), rotation: aim.multiply(turn(pitch)) }
}

// Solve the knee in the plane of the target and the outward knee pole.
// The rest frame already has a slight bend, so rotate the actual segments.
function solveLeg(q, hip, goal, id, s, heading) {
  const a = 'thigh_' + id,
    b = 'shin_' + id,
    c = 'foot_' + id
  const axis = goal.at.clone().sub(hip)
  const length = axis.length()
  axis.normalize()
  const pole = vec(0.145 * s, 0, 1).applyQuaternion(turn(0, heading))
  pole.addScaledVector(axis, -axis.dot(pole)).normalize()
  const along = (d1 * d1 - d2 * d2 + length * length) / (2 * length)
  const knee = hip
    .clone()
    .addScaledVector(axis, along)
    .addScaledVector(pole, sqrt(max(0, d1 * d1 - along * along)))
  const align = (base, delta, target) =>
    new T.Quaternion()
      .setFromUnitVectors(delta.normalize().applyQuaternion(base), target.normalize())
      .multiply(base)
  const thigh = align(turn(0, heading), rest[b].clone().sub(rest[a]), knee.clone().sub(hip))
  const shin = align(thigh.clone(), rest[c].clone().sub(rest[b]), goal.at.clone().sub(knee))
  q[a] = local(q.pelvis, thigh)
  q[b] = local(thigh, shin)
  q[c] = local(shin, goal.rotation)
}

function target(m, t, s) {
  const [name, duration, vx, vz, stance] = m
  if (!stance) {
    if (name.startsWith('turn')) {
      const dir = name === 'turn_l_90' ? 1 : -1
      const f = s * dir === 1 ? smooth(t, 0.07, 0.46) : smooth(t, 0.53, 0.93)
      const v = vec(0.125 * s, 0, 0.008 + 0.028 * s).applyAxisAngle(up, dir * PI * 0.5 * f)
      return foot(v.x, v.z, 0.065 * sin(PI * f), 0, dir * 90 * f + s * (7 - 5 * ramp(t, 0.05, 0.27, 0.76, 0.95)))
    }
    const pitch = name === 'jump' ? 10 * ramp(t * duration, 0.46, 0.6, 1, 1.16) : 0
    return foot(0.125 * s, 0.008 + 0.028 * s, 0, pitch, 7 * s)
  }
  const phase = (t + (s < 0 ? 0.5 : 0)) % 1
  const swing = max(0, (phase - stance) / (1 - stance))
  const travel = stance * 0.5 - phase + smooth(swing, 0, 1)
  const run = stance < 0.5,
    forward = vz > 0,
    side = vx !== 0
  const lift = (run ? 0.145 : side ? 0.075 : 0.061) * sin(PI * swing) ** 2
  const rock = run ? 29 : 19
  let pitch = 0
  if (forward) {
    if (phase < stance) pitch = -9 * (1 - smooth(phase, 0, 0.075)) + rock * smooth(phase, stance * 0.66, stance)
    else pitch = rock + (run ? 30 : 12) * ramp(swing, 0, 0.24, 0.24, 0.62) - (rock + 9) * smooth(swing, 0.27, 0.86)
  }
  return foot(
    (side ? 0.191 : 0.106) * s + vx * duration * travel,
    0.005 + vz * duration * travel - (run ? 0.047 : forward ? 0.019 : 0),
    lift,
    pitch,
    4 * s,
  )
}

export function pose(m, t) {
  const [name, duration, vx = 0, vz = 0, stance] = m
  const run = stance < 0.5,
    crouch = name.startsWith('crouch'),
    jump = name === 'jump'
  const sprint = name === 'sprint',
    side = vx !== 0,
    moving = !!stance
  const p = t * TAU,
    sec = t * duration
  const wave = name === 'wave' ? ramp(t, 0, 0.26, 0.74, 1) : 0
  const bow = name === 'bow' ? ramp(t, 0, 0.4, 0.54, 1) : 0
  const glance = name === 'look_around' ? sin(p) ** 3 : 0
  const dir = name === 'turn_l_90' ? 1 : name === 'turn_r_90' ? -1 : 0
  const heading = dir * 90 * smooth(t, 0.11, 0.91)
  const look = dir * 12 * ramp(t, 0, 0.21, 0.57, 0.89)
  const cycle = cos(p - 0.22) * (vz < 0 ? -1 : 1)
  const swing = moving ? cycle : 0
  const breath = moving ? 0 : sin(p)
  const bob = cos(2 * (p - TAU * (run ? 0.16 : 0.047)))
  const hipYaw = heading - (run ? 9 : 6) * swing
  const roll = moving ? (run ? 2 : 3) * sin(p) : 1.2 * breath
  const q = { pelvis: turn(0, hipYaw, roll) }
  const sway = moving ? (run ? 0.011 : 0.027) * sin(p - 0.28) : 0.013 * breath
  let y = moving ? (run ? -0.118 - 0.042 * bob : -0.057 - 0.019 * bob) : -0.026
  if (crouch) y -= 0.165
  let z = crouch ? -0.102 : 0
  // The takeoff and landing meet the velocity of the parabolic flight.
  const load = (u, d) => u * u * (3 - 2 * u) + u * (1 - u) ** 2 * ((1.962 * d) / 0.188)
  const loading = !jump
    ? 0
    : sec < 0.4
      ? smooth(sec, 0.1, 0.4)
      : sec < 0.6
        ? load((0.6 - sec) / 0.2, 0.2)
        : sec < 1
          ? 0
          : sec < 1.18
            ? load((sec - 1) / 0.18, 0.18)
            : 1 - smooth(sec, 1.18, 1.58)
  const flight = jump && sec > 0.6 && sec < 1
  const rise = flight ? 4.905 * (sec - 0.6) * (1 - sec) : 0
  const tuck = flight ? sin((PI * (sec - 0.6)) / 0.4) ** 2 : 0
  if (jump) {
    y += rise - 0.188 * loading - 0.034 * tuck + 0.016 * ramp(sec, 0.1, 0.4, 1.18, 1.58)
    z -= 0.091 * loading
  }
  const offset = vec(sway - 0.035 * dir * sin(p), y, z).applyAxisAngle(up, heading * D)
  const legs = sides.map(([s, id]) => {
    const hip = rest['thigh_' + id].clone().sub(rest.pelvis).applyQuaternion(q.pelvis).add(rest.pelvis)
    const goal = target(m, t, s)
    goal.at.y += rise + 0.052 * tuck
    goal.at.z -= 0.125 * tuck
    if (tuck) goal.rotation.multiply(turn(22 * tuck))
    // Lower the pelvis before the knee can overextend.
    const dx = hip.x + offset.x - goal.at.x,
      dz = hip.z + offset.z - goal.at.z
    const top = goal.at.y + sqrt((d1 + d2 - 0.006) ** 2 - dx * dx - dz * dz) - hip.y
    offset.y = min(offset.y, top)
    return { hip, goal, id, s }
  })
  for (const { hip, goal, id, s } of legs) solveLeg(q, hip.add(offset), goal, id, s, heading + 4 * s)
  const lean = (sprint ? 16 : run ? 11 : crouch ? 17 : moving ? 5 : 2) + loading * 22 + bow * 26
  const twist = (run ? 19 : 12) * swing + glance * 13 + look * 0.55
  q.spine_1 = turn(0.26 * lean, 0.18 * twist, -roll * 0.35)
  q.spine_2 = turn(0.32 * lean, 0.29 * twist, -roll * 0.3)
  q.chest = turn(0.42 * lean + breath * 0.75, 0.53 * twist - wave * 5, -roll * 0.58 - wave * 2)
  const headPitch = -0.78 * lean + bow * 31 + glance * 5 + breath * 0.8
  const gaze = glance * 39 + look - 0.42 * twist + breath * 3
  q.neck_1 = turn(0.4 * headPitch, 0.32 * gaze, roll * 0.12)
  q.neck_2 = turn(0.25 * headPitch, 0.26 * gaze, 0)
  q.head = turn(0.35 * headPitch, 0.42 * gaze + wave * 6, -wave * 4 + breath)
  for (const [s, id] of sides) {
    const w = s > 0 ? wave : 0
    const beat = sin(3 * p)
    const drive = jump ? ramp(sec, 0.36, 0.67, 0.83, 1.12) : 0
    const upper =
      (run ? 17 : 5) + (run ? 37 : side ? 8 : 17) * s * swing + breath * 1.8 - lean + loading * 35 - 54 * drive
    const bend = (run ? 61 : 20) - (run ? 15 : 6) * s * swing + breath * 1.5 + 23 * drive
    q['clavicle_' + id] = turn(0, swing * 2, s * (w * 6 + drive * 4))
    const shoulder = turn(upper, 0, 0).multiply(turn(0, -4 * s, -27 * s))
    q['upper_arm_' + id] = shoulder.slerp(turn(-20, -14, 36), w)
    // Flex the elbow in the fore-aft plane despite the slanted A pose.
    const elbow = turn(0, 0, 33 * s)
      .multiply(turn(-bend, 0, 0))
      .multiply(turn(0, 0, -33 * s))
    q['forearm_' + id] = elbow.slerp(turn(-25, 7, 105 + 12 * beat), w)
    q['hand_' + id] = turn(-4 + 4 * s * swing, 4 * s, -4 * s).slerp(turn(-5, 14, 5 + 13 * beat), w)
    for (const digit of ['index', 'middle', 'ring', 'pinky', 'thumb']) {
      const curl = (run ? 26 : 14) + s * (moving ? 4 * sin(p + 0.4) : 2 * breath)
      for (let j = 1; j <= 3; j++) {
        const flex = digit === 'thumb' ? 4 : curl * [0, 0.9, 1.08, 0.55][j]
        q[digit + '_' + j + '_' + id] = turn(0, 0, s * mix(-flex, 6, w))
      }
    }
  }
  return { q, offset }
}

function generate(m) {
  const [name, duration] = m
  const tracks = new Map(),
    n = Math.round(duration * (m[4] < 0.5 || name === 'jump' ? 120 : 60))
  for (let i = 0; i <= n; i++) {
    const { q, offset } = pose(m, i / n)
    for (const [bone, rotation] of Object.entries(q)) {
      const key = { time: +((i * duration) / n).toFixed(6), rotation: angles(rotation) }
      if (bone === 'pelvis') key.offset = offset.toArray().map((x) => +x.toFixed(7))
      if (!tracks.has(bone)) tracks.set(bone, [])
      tracks.get(bone).push(key)
    }
  }
  return { name, duration, tracks: [...tracks].map(([bone, keys]) => ({ bone, keys })) }
}
export const clips = motions.map(generate)
