// Both the opaque display pass and late water draw amplify the light
// reaching the eye, after atmospheric attenuation and before exposure.
vec3 intensify(vec3 radiance, float stops) {
    float signal = max(0.0, dot(radiance, vec3(0.2126, 0.7152, 0.0722))) * exp2(stops);
    return vec3(0.12, 1.0, 0.27) * signal / (1.0 + signal);
}
