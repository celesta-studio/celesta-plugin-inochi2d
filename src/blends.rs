//! Inochi2D's blend modes as Celesta's mesh blends, as the Inochi2D 0.8.7
//! runtime draws them: a Part through `KHR_blend_equation_advanced` (on a
//! GPU that has it) or its legacy fixed-function states, a Composite always
//! through the legacy states (`inSetBlendMode(blendingMode, true)`).

use celesta_plugin::{MeshAlphaBlend, MeshBlend, MeshColorBlend};

fn over(color: MeshColorBlend) -> MeshBlend {
    MeshBlend::Blend {
        color,
        alpha: MeshAlphaBlend::Over,
    }
}

fn alpha(alpha: MeshAlphaBlend) -> MeshBlend {
    MeshBlend::Blend {
        color: MeshColorBlend::Normal,
        alpha,
    }
}

/// A Part's blend mode (its JSON `blend_mode`), or none when Celesta has no
/// formula for it.
pub(crate) fn part_blend(mode: &str) -> Option<MeshBlend> {
    use MeshColorBlend as C;
    Some(match mode {
        "Normal" => MeshBlend::NORMAL,
        // `GL_MULTIPLY_KHR` and the rest of the extension's modes are the
        // W3C formulas.
        "Multiply" => over(C::Multiply),
        "Screen" => over(C::Screen),
        "Overlay" => over(C::Overlay),
        "Darken" => over(C::Darken),
        "Lighten" => over(C::Lighten),
        "ColorDodge" => over(C::ColorDodge),
        "ColorBurn" => over(C::ColorBurn),
        "HardLight" => over(C::HardLight),
        "SoftLight" => over(C::SoftLight),
        "Difference" => over(C::Difference),
        "Exclusion" => over(C::Exclusion),
        // Legacy states, each exactly a formula: `ONE, ONE_MINUS_SRC_COLOR`;
        // `ONE, ONE` with alpha over; `DST_ALPHA, ONE_MINUS_SRC_ALPHA`;
        // `ZERO, ONE_MINUS_SRC_ALPHA`.
        "LinearDodge" => over(C::Screen),
        "AddGlow" => over(C::AddGlow),
        "ClipToLower" => alpha(MeshAlphaBlend::Atop),
        "SliceFromLower" => alpha(MeshAlphaBlend::Out),
        _ => return None,
    })
}

/// A Composite's blend mode, always drawn by 0.8.7's legacy states, and
/// whether that is only the nearest formula (to warn of).
pub(crate) fn composite_blend(mode: &str) -> (MeshBlend, bool) {
    use MeshColorBlend as C;
    match mode {
        "Normal" => (MeshBlend::NORMAL, false),
        "Multiply" => (MeshBlend::Multiplicative, false),
        "Screen" | "LinearDodge" => (over(C::Screen), false),
        "AddGlow" => (over(C::AddGlow), false),
        "ClipToLower" => (alpha(MeshAlphaBlend::Atop), false),
        "SliceFromLower" => (alpha(MeshAlphaBlend::Out), false),
        // No legacy state: 0.8.7 draws them normally.
        "Overlay" | "Darken" | "ColorBurn" | "HardLight" | "SoftLight" | "Difference" => {
            (MeshBlend::NORMAL, false)
        }
        // `GL_MAX`, `DST_COLOR, ONE`, and exclusion with alpha `ONE, ONE`.
        "Lighten" => (over(C::Lighten), true),
        "ColorDodge" => (over(C::ColorDodge), true),
        "Exclusion" => (over(C::Exclusion), true),
        _ => (MeshBlend::NORMAL, true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use celesta_plugin::{MeshAlphaBlend as A, MeshBlend, MeshColorBlend as C};

    fn blend(color: C, alpha: A) -> MeshBlend {
        MeshBlend::Blend { color, alpha }
    }

    #[test]
    fn part_blends_follow_the_extension_path() {
        let rows = [
            ("Normal", MeshBlend::NORMAL),
            ("Multiply", blend(C::Multiply, A::Over)),
            ("Screen", blend(C::Screen, A::Over)),
            ("Overlay", blend(C::Overlay, A::Over)),
            ("Darken", blend(C::Darken, A::Over)),
            ("Lighten", blend(C::Lighten, A::Over)),
            ("ColorDodge", blend(C::ColorDodge, A::Over)),
            ("ColorBurn", blend(C::ColorBurn, A::Over)),
            ("HardLight", blend(C::HardLight, A::Over)),
            ("SoftLight", blend(C::SoftLight, A::Over)),
            ("Difference", blend(C::Difference, A::Over)),
            ("Exclusion", blend(C::Exclusion, A::Over)),
            ("LinearDodge", blend(C::Screen, A::Over)),
            ("AddGlow", blend(C::AddGlow, A::Over)),
            ("ClipToLower", blend(C::Normal, A::Atop)),
            ("SliceFromLower", blend(C::Normal, A::Out)),
        ];
        for (mode, expected) in rows {
            assert_eq!(part_blend(mode), Some(expected), "{mode}");
        }
        for mode in ["Subtract", "Inverse", "DestinationIn", "Nonsense"] {
            assert_eq!(part_blend(mode), None, "{mode}");
        }
    }

    #[test]
    fn composite_blends_follow_the_legacy_path() {
        let exact = [
            ("Normal", MeshBlend::NORMAL),
            ("Multiply", MeshBlend::Multiplicative),
            ("Screen", blend(C::Screen, A::Over)),
            ("LinearDodge", blend(C::Screen, A::Over)),
            ("AddGlow", blend(C::AddGlow, A::Over)),
            ("ClipToLower", blend(C::Normal, A::Atop)),
            ("SliceFromLower", blend(C::Normal, A::Out)),
            // 0.8.7 has no legacy state for these and draws them normally.
            ("Overlay", MeshBlend::NORMAL),
            ("Darken", MeshBlend::NORMAL),
            ("ColorBurn", MeshBlend::NORMAL),
            ("HardLight", MeshBlend::NORMAL),
            ("SoftLight", MeshBlend::NORMAL),
            ("Difference", MeshBlend::NORMAL),
        ];
        for (mode, expected) in exact {
            assert_eq!(composite_blend(mode), (expected, false), "{mode}");
        }
        let nearest = [
            ("Lighten", blend(C::Lighten, A::Over)),
            ("ColorDodge", blend(C::ColorDodge, A::Over)),
            ("Exclusion", blend(C::Exclusion, A::Over)),
            ("Subtract", MeshBlend::NORMAL),
            ("Inverse", MeshBlend::NORMAL),
            ("DestinationIn", MeshBlend::NORMAL),
        ];
        for (mode, expected) in nearest {
            assert_eq!(composite_blend(mode), (expected, true), "{mode}");
        }
    }
}
