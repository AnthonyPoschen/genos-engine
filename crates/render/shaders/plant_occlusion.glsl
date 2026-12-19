// The two projections use disjoint pixels. Testing even pixels outside the
// projection's mask can only keep extra instances. Never infer coverage
// from the root, centre or a subset of the intersecting depth tiles.
layout(std430, binding=4) readonly buffer Pyramid { float depths[]; };

bool depth_occluded(vec4 x, vec4 y, vec4 z, vec4 w, vec4 center, vec3 extent,
                    vec3 cameraEye, float relativeZ, uvec2 pixels) {
    // Match scene_project, including the eye-relative projection on terrain.
    if (relativeZ!=0.) center=vec4(center.xyz-cameraEye,0.);
    float d=dot(w,center);
    float radius=dot(abs(w.xyz),extent);
    float nearest=d-radius;
    const float minDistance = 0.05;
    if (!(nearest>minDistance)) return false;
    // z/w = 1 + (z-w)/w. Bound the small difference before dividing so
    // distance variation across the box cannot inflate its nearest depth.
    vec4 delta=z-w;
    const float depthMargin = 0.000002;
    float error=depthMargin*(1.+dot(abs(w),abs(center))/nearest);
    float depth=1.+min(0.,dot(delta,center)+relativeZ-dot(abs(delta.xyz),extent))/nearest-error;
    if (!(depth>0.)) return false;

    vec2 c=vec2(dot(x,center),dot(y,center));
    vec2 r=vec2(dot(abs(x.xyz),extent),dot(abs(y.xyz),extent));
    vec2 lo=min((c-r)/nearest,(c-r)/(d+radius));
    vec2 hi=max((c+r)/nearest,(c+r)/(d+radius));
    vec2 size=vec2(pixels);
    const float halfRange = 0.5;
    vec2 lower=(lo*halfRange+halfRange)*size-1.;
    vec2 upper=(hi*halfRange+halfRange)*size+1.;
    if (any(lessThan(upper,vec2(0))) || any(greaterThanEqual(lower,size))) return false;
    uvec2 first=uvec2(clamp(lower,vec2(0),size-1.))/4;
    uvec2 last=uvec2(clamp(upper,vec2(0),size-1.))/4;
    uvec2 a=first/4, b=last/4;
    // Very large projections are cheap to keep and expensive to scan.
    if (any(greaterThan(b-a,uvec2(12)))) return false;
    for (uint j=a.y;j<=b.y;++j) {
        for (uint i=a.x;i<=b.x;++i) {
            uint tile=(j*((pixels.x+15)/16)+i)*17;
            if (depths[tile+16]<depth) continue;
            uvec2 origin=uvec2(i,j)*4;
            uvec2 start=max(first,origin)-origin, end=min(last-origin,uvec2(3));
            if (all(equal(start,uvec2(0))) && all(equal(end,uvec2(3)))) return false;
            for (uint v=start.y;v<=end.y;++v)
                for (uint u=start.x;u<=end.x;++u)
                    if (!(depths[tile+4*v+u]<depth)) return false;
        }
    }
    return true;
}

#ifndef SKIN_OCCLUSION
bool occluded(uint m, vec4 center, vec3 extent) {
    return depth_occluded(row(m),row(m+1),row(m+2),row(m+3),center,extent,
                          eye,param(45),uvec2(width,height));
}
#endif
