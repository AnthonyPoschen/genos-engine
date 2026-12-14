import * as T from 'three'
import { rig, clips } from './gait.mjs'
export { rig, clips }
export function skinned(geometry) {
  const joints = new Map()
  for (const b of rig.bones) {
    const joint = new T.Bone()
    joint.name = b.name
    joint.position.fromArray(b.position)
    if (b.parent) {
      const parent = joints.get(b.parent)
      parent.add(joint)
      joint.position.sub(parent.getWorldPosition(new T.Vector3()))
    }
    joints.set(b.name, joint)
  }
  const skin = new T.SkinnedMesh(geometry, new T.MeshStandardMaterial({ metalness: 1, roughness: 1 }))
  skin.name = 'Kestrel'
  skin.add(joints.get('root'))
  skin.updateMatrixWorld(true)
  skin.bind(new T.Skeleton([...joints.values()]))
  const animations = clips.map((c) => {
    const keys = []
    for (const t of c.tracks) {
      const times = t.keys.map((k) => k.time)
      const xyzw = t.keys.flatMap((k) =>
        new T.Quaternion().setFromEuler(new T.Euler(...k.rotation.map(T.MathUtils.degToRad), 'ZYX')).toArray(),
      )
      keys.push(new T.QuaternionKeyframeTrack(t.bone + '.quaternion', times, xyzw))
      if (t.keys.some((k) => k.offset)) {
        const p = joints.get(t.bone).position
        const xyz = t.keys.flatMap((k) => new T.Vector3(...(k.offset || [0, 0, 0])).add(p).toArray())
        keys.push(new T.VectorKeyframeTrack(t.bone + '.position', times, xyz))
      }
    }
    return new T.AnimationClip(c.name, c.duration, keys)
  })
  return { skin, animations }
}
