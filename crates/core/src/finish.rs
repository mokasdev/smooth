//! What the glass is like for each material: how much of what is behind it can be seen, how blurred, and how it is coloured.
//! *Liquid Glass* has a lens of its own and takes only the colours from here.
use crate::color::{Color, Palette};
use crate::config::{Look, Material};

/// The blur that Windows itself makes, and where the slider is at first. Below it the blurred picture gives way to the sharp one,
/// above it more blur is added.
pub const USUAL: f32 = 50.0;

/// Shares of the way down, each with a colour.
pub type Stops = Vec<(f32, Color)>;

#[derive(Clone, Debug, PartialEq)]
pub struct Finish {
    /// How solid the blurred picture of what is behind is. At 0 there is none, and everything can be seen as it is.
    pub behind: f32,
    /// More blur on top of that of Windows, in units of the interface.
    pub sigma: f32,
    pub saturation: f32,
    pub tint: Stops,
    pub rim: Stops,
}

/// `plain`: nothing shines through, so there is nothing to be clear or matt.
pub fn finish(look: &Look, pal: &Palette, plain: bool) -> Finish {
    let ends = |(a, b): (Color, Color)| vec![(0.0, a), (1.0, b)];
    let usual = Finish { behind: 1.0, sigma: 0.0, saturation: if pal.dark { 1.55 } else { 1.35 }, tint: ends(pal.tint), rim: ends(pal.rim) };
    if plain || look.material == Material::Glass {
        return usual;
    }
    let share = look.blur / 100.0;
    let more = (look.blur - USUAL).max(0.0) / (100.0 - USUAL) * 24.0;
    let there = (look.blur / USUAL).min(1.0);
    let by = |c: Color, k: f32| c.alpha((c.a * k).min(1.0));
    let ((top, bottom), (light, dim)) = (pal.tint, pal.rim);
    match look.material {
        Material::Blur | Material::Glass => Finish { behind: there, sigma: more, ..usual },
        // A clear pane: the blur stays faint, and the light catches on the upper edge.
        Material::Crystal => {
            let (shine, lift) = if pal.dark { (0.07, 0.04) } else { (0.16, 0.08) };
            let (upper, lower) = (by(top, 0.58), by(bottom, 0.72));
            Finish {
                behind: share * 0.7,
                sigma: 0.0,
                saturation: if pal.dark { 1.12 } else { 1.08 },
                tint: vec![(0.0, upper.mix(Color::WHITE, shine).alpha(upper.a + lift)), (0.18, upper), (1.0, lower)],
                rim: vec![(0.0, by(light, 2.2)), (0.2, by(light, 1.2)), (0.8, by(dim, 2.0)), (1.0, by(light, 1.4))],
            }
        }
        // Ground glass: a pale veil, little colour and no bright edge.
        Material::Frosted => {
            let (veil, [a, b], more_body) = if pal.dark { (Color { r: 0.78, g: 0.80, b: 0.84, a: 1.0 }, [0.11, 0.08], 0.05) } else { (Color::WHITE, [0.24, 0.18], 0.06) };
            let matt = |c: Color, k: f32| c.mix(veil, k).alpha((c.a + more_body).min(0.97));
            Finish {
                behind: there,
                sigma: 14.0 * there + more,
                saturation: if pal.dark { 0.82 } else { 0.86 },
                tint: vec![(0.0, matt(top, a)), (1.0, matt(bottom, b))],
                rim: vec![(0.0, by(light, 0.8)), (1.0, dim)],
            }
        }
    }
}

/// How to make the glass from the wallpaper: by how much the picture is smaller, and how many of its pixels the blur reaches.
/// At 0 it is the wallpaper itself.
pub fn picture(look: &Look) -> (u32, usize) {
    let blur = match look.material {
        Material::Glass => USUAL,
        Material::Blur => look.blur,
        Material::Crystal => look.blur * 0.7,
        Material::Frosted => (look.blur * 1.4).min(140.0),
    };
    // In pixels of the screen.
    let reach = blur / USUAL * 72.0;
    match blur {
        b if b <= 0.0 => (1, 0),
        b if b == USUAL => (8, 9),
        // Made much smaller it would be blurred more than that already.
        _ if reach < 16.0 => (2, (reach / 2.0).round().max(1.0) as usize),
        _ => (4, (reach / 4.0).round() as usize),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::rgb;

    const ALL: [Material; 3] = [Material::Blur, Material::Crystal, Material::Frosted];
    fn look(material: Material, blur: f32) -> Look {
        Look { material, blur, ..Default::default() }
    }
    fn pal(dark: bool) -> Palette {
        Palette::new(dark, rgb(0x7aa2f7), 0.62)
    }

    #[test]
    fn the_look_from_before_is_the_usual_one() {
        for dark in [true, false] {
            let (p, f) = (pal(dark), finish(&Look::default(), &pal(dark), false));
            assert_eq!((f.behind, f.sigma, f.saturation), (1.0, 0.0, if dark { 1.55 } else { 1.35 }));
            assert_eq!((f.tint, f.rim), (vec![(0.0, p.tint.0), (1.0, p.tint.1)], vec![(0.0, p.rim.0), (1.0, p.rim.1)]));
        }
        assert_eq!(picture(&Look::default()), (8, 9));
        assert_eq!(picture(&look(Material::Glass, 0.0)), (8, 9), "it has a slider of its own");
    }
    #[test]
    fn no_blur_is_none_at_all() {
        for m in ALL {
            let f = finish(&look(m, 0.0), &pal(true), false);
            assert_eq!((f.behind, f.sigma, picture(&look(m, 0.0))), (0.0, 0.0, (1, 0)), "{m:?}");
        }
    }
    #[test]
    fn the_slider_only_ever_adds_blur() {
        for m in ALL {
            let all: Vec<_> = (0..=20).map(|i| look(m, i as f32 * 5.0)).map(|l| (finish(&l, &pal(true), false), picture(&l))).collect();
            for two in all.windows(2) {
                let ((f, (k, r)), (g, (l, s))) = (&two[0], &two[1]);
                assert!(g.behind >= f.behind && g.sigma >= f.sigma && (g.behind, g.sigma) != (f.behind, f.sigma), "{m:?}");
                assert!(*l as usize * s > *k as usize * r, "{m:?}: {k} {r}, {l} {s}");
            }
        }
    }
    #[test]
    fn crystal_is_the_clearest_and_frosted_the_mattest() {
        for dark in [true, false] {
            let [classic, crystal, frosted] = ALL.map(|m| finish(&look(m, USUAL), &pal(dark), false));
            assert!(crystal.behind < classic.behind && crystal.tint[1].1.a < classic.tint[0].1.a && crystal.rim[0].1.a > classic.rim[0].1.a);
            assert!(frosted.sigma > classic.sigma && frosted.saturation < 1.0 && frosted.tint[0].1.a > classic.tint[0].1.a);
        }
    }
    #[test]
    fn plain_glass_is_the_same_whatever_it_is_made_of() {
        for m in ALL {
            assert_eq!(finish(&look(m, 0.0), &pal(true), true), finish(&Look::default(), &pal(true), false));
        }
    }
    #[test]
    fn no_border_stays_none() {
        let p = Palette { rim: (Color::WHITE.alpha(0.0), Color::WHITE.alpha(0.0)), ..pal(true) };
        assert!(ALL.iter().all(|m| finish(&look(*m, USUAL), &p, false).rim.iter().all(|s| s.1.a == 0.0)));
    }
}
