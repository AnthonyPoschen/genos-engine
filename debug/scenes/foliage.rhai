floor(0, 0, 36, 36);
lighting_preset("fallback");
sun(-0.45, -1, -0.36, 2.7, 2.48, 2.24);
for side in [-1,1] {
    wall(17 * side, 14, 0.2, 7, 0.45);
}
for x in [-3,0,3] {
    solid("circle", x, 7.0, 0.14, 0.42, 0.24, 0.085);
}
