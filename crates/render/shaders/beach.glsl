// At run-up the shore_wave phase stops advancing across the slope.
// Estimate exposure since the last crest without storing a shoreline mask.
float beach_moisture(vec2 p, float elevation, float fleck) {
    float height = elevation - scene.beach_sea.y;
    float scale = 0.28 * scene.beach_sea.z;
    if (height < -0.3) return 1.;
    if (height > 1.25*scale + 0.035 || scale == 0.) return 1.-smoothstep(-0.04,0.03,height);
    float phase = (scene.beach_sea.y-0.64)*10.
        + 0.55*sin(dot(p,vec2(0.081,0.046))) + 0.33*sin(dot(p,vec2(-0.025,0.143)))
        - scene.beach_sea.w*1.32;
    float wash = scale*(sin(phase)-0.29*sin(2.*phase+0.8));
    float wet = smoothstep(-0.035,0.012,wash-height);
    float reach = smoothstep(-0.035,0.025,1.22*scale-height);
    float age = mod(1.97-phase,6.2831853)/1.32;
    // Low sand stays covered longer. Dry the top edge first.
    float covered = 2.8*(1.-smoothstep(-0.77,1.22,height/scale));
    float damp = exp2(-max(age-covered,0.)*(0.42+0.14*fleck));
    return max(wet,reach*damp);
}

void beach_material(vec3 world, vec2 local, vec3 geometric, vec3 dx, vec3 dy,
                    inout vec3 color, inout vec3 normal, inout float roughness) {
    float upper = scene.beach_sand.w;
    float h = world.y-scene.beach_sea.x;
    if (upper <= 0. || h < -6. || h > 1.4*upper || geometric.y < 0.87 ||
        any(lessThan(world.xz,scene.beach_bounds.xy)) ||
        any(greaterThan(world.xz,scene.beach_bounds.zw))) return;
    // Broad sheltered flats collect pale sand. Leave the steeper faces exposed.
    vec2 p = world.xz;
    float bank = cloud_noise(p*0.019);
    float drift = cloud_noise(p*0.17+bank*1.8);
    float top = upper*(0.66+0.54*bank+0.18*drift);
    float cover = smoothstep(0.87,0.99,geometric.y)*(1.-smoothstep(0.55*top,top,h))
        * smoothstep(-6.,-2.,h);
    if (cover <= 0.) return;
    float footprint = max(length(dx),length(dy));
    float moisture = beach_moisture(p,world.y,drift);
    vec3 sand = scene.beach_sand.rgb * (0.76+0.18*bank+0.16*drift);
    vec2 tilt = vec2(0.);
    if (footprint < 0.24) {
        // Wind combs, small darker grains and occasional pale shell fragments.
        float fade = 1.-smoothstep(0.04,0.24,footprint);
        float ripple = dot(local,vec2(489.,856.)*(6.2831853/256.))+drift*10.+2.*sin(local.x*(57.*6.2831853/256.)+bank);
        float relief = fade*(1.-0.85*moisture)*smoothstep(0.28,0.75,bank);
        sand *= 1.+0.055*relief*sin(ripple);
        tilt += vec2(0.027,0.047)*relief*cos(ripple);
        float detail = 1.-smoothstep(0.009,0.065,footprint);
        vec2 grain = vec2(cloud_hash(mod(floor(local*57.),14592.)),cloud_hash(mod(floor(local*119.),30464.)))-0.5;
        float chips = cloud_noise(p*13.5);
        sand *= 1.+detail*(0.24*grain.x+0.15*grain.y+0.23*smoothstep(0.78,0.96,chips))
            + fade*0.075*(chips-0.5);
        tilt += grain*(0.11*detail);
    }
    sand *= mix(vec3(1.),vec3(0.42,0.385,0.34),moisture);
    color = mix(color,sand,cover*0.94);
    normal = normalize(mix(normal,geometric+vec3(tilt.x,0.,tilt.y),cover*0.86));
    roughness = mix(roughness,mix(0.84,0.26,moisture),cover);
}
