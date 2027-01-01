use crate::{
    math::{add, gauss, mix, mul, smooth, sub, Point},
    rig::Digits,
};
pub fn finish(
    [horizontal, y, z]: Point,
    [t, dorsal, across, thumb]: [f64; 4],
    gloved: bool,
    digits: &Digits,
) -> (Point, f64, f64) {
    let x = horizontal.abs();
    let back = smooth((dorsal + 0.22) / 0.54);
    let pad = smooth((t - 0.04) / 0.07);
    let mid = t - (0.4 - 0.1 * thumb) + 0.026 * across.powi(2);
    let end = t - (0.70 - 0.09 * thumb) + 0.016 * across.powi(2);
    let crease = mid.abs().min(end.abs());
    let fold = (gauss(crease / 0.015) + 0.55 * gauss((crease - 0.044) / 0.009))
        * pad
        * (1. - across.powi(2)).clamp(0., 1.);
    let mut heads = 0.;
    let mut creases = 0.;
    for finger in digits.fingers.values() {
        let along = (z - finger[2]) / (9. * finger[4]);
        let above = y - finger[1];
        heads += gauss((above - 3.) / 9.) * gauss(along);
        creases += gauss((above + 12. - 3.5 * along * along) / 1.25) * gauss(along * along);
    }
    heads *= smooth((x - 308.) / 10.);
    if gloved {
        let seam = (dorsal - 0.14).abs();
        let channel = gauss(seam / 0.11) * pad;
        let ridge = gauss((seam - 0.18) / 0.1) * pad;
        let stitch = ridge * f64::from((150. * t).sin() > -0.48);
        let stress = 8. * back * pad * (gauss(crease / 0.076) + smooth((t - 0.75) / 0.21));
        let insert = (1. - smooth((dorsal + 0.22) / 0.38)) * pad;
        let value = stress + 7. * insert - 17. * channel + 12. * stitch - 12. * fold + 15. * heads;
        return (
            add([50., 44., 41.], [value; 3]),
            152. + 22. * insert,
            0.25 * ridge + 0.17 * stitch - 0.37 * channel - 0.35 * fold,
        );
    }
    let lateral = across / (0.71 + 0.07 * thumb);
    let longitudinal = (t - 0.868 + 0.018 * thumb) / (0.091 + 0.019 * thumb);
    let radius = (lateral.powi(4) + (longitudinal - 0.12 * lateral * lateral).powi(4)).powf(0.25);
    let nail = (1. - smooth((radius - 0.90) / 0.22)) * smooth((dorsal - 0.34) / 0.26);
    let rim = gauss((radius - 1.12) / 0.14) * back;
    let edge = smooth((longitudinal - 0.73 + 0.18 * lateral * lateral) / 0.17);
    let moon = gauss((longitudinal + 0.92) / 0.29) * gauss(lateral / 0.54);
    let colour = add(
        [187., 128., 110.],
        [34. * edge + 15. * moon + 8. * (2. * lateral).cos(); 3],
    );
    let warm = pad * (gauss(crease / 0.084) + smooth((t - 0.73) / 0.21));
    let knuckle = pad * back * gauss(crease / 0.092);
    let palm = (1. - smooth((x - 296.) / 14.)) * (1. - pad) * (1. - smooth((y - 880.) / 32.))
        + pad * (1. - back);
    let mut skin = add(
        add([172., 116., 89.], mul([8., -2., 1.], warm)),
        mul([14., 13., 13.], palm),
    );
    let arc = z - (102. - 0.37 * (y - 848.) + 0.013 * (y - 879.).powi(2));
    let line = gauss(arc / 1.35) * gauss(((y - 870.) / 26.).powi(2)) * palm * (1. - pad)
        + palm
            * (creases
                + gauss((y - 848. - 0.005 * (z - 98.).powi(2)) / 1.5)
                    * gauss(((z - 78.) / 32.).powi(2)));
    skin = add(skin, mul([9., -10., -10.], heads));
    let dorsum = (1. - pad) * smooth((x - 307.) / 8.) * gauss(((y - 852.) / 36.).powi(2));
    let fan = (z - 84.) / ((912. - y) / 82.).clamp(0.42, 1.);
    let tendon = digits
        .fingers
        .values()
        .map(|f| gauss((fan - (f[2] - 84.)) / 4.))
        .sum::<f64>()
        * dorsum;
    let vessel = gauss((fan - 5. * (y * 0.087).sin() - 0.32 * (y - 862.)) / 2.4) * dorsum;
    skin = add(
        skin,
        sub(mul([13., 11., 9.], tendon), mul([13., 5., 2.], vessel)),
    );
    skin = add(
        skin,
        [7. * knuckle - 19. * fold - 17. * rim - 18. * line; 3],
    );
    (
        mix(skin, colour, nail),
        174. - 53. * nail,
        0.26 * nail - 0.18 * rim - 0.26 * fold - 0.18 * line + 0.31 * tendon + 0.20 * vessel,
    )
}
