floor(0, 0, 180, 60);
lighting_preset("fallback");
sun(0.55, -1, -0.4, 2.4, 2.27, 2.08);
for side in [-1, 1] {
    wall(0, 17 * side, 128, 14, 3.4);
    wall(0, 7 * side, 1.7, 1.4, 8.7);
    raised_wall(0, 7 * side, 3.8, 2, 0.5, 8.65);
    raised_wall(2.3 * side, 0, 0.18, 32, 0.4, 9.6);
}
raised_wall(0, 0, 5, 32, 0.55, 9.05);
for i in 0..6 {
    let x = -15 + i * 6;
    solid("circle", x, -9.2, 0.6, 0.86, 0.35, 0.06);
    scale("solid", i, 1, 3.4, 1);
}
