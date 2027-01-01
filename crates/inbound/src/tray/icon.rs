//! The pictures of a tray icon, drawn from `assets/icons/`: a ring in the colour of the agent's hologram, thick while speech is on, around a dot, filled while a view is open.
//!
//! The SVGs carry KDE's `current-color-scheme` classes. Pixmaps instead of theme icon names keep the colour of the ring, which KDE would otherwise recolour; so each state is drawn twice, with a dark and a light text colour, and [`Icons::pick`] hands out the one that contrasts with the panel.

use ksni::Icon;
use resvg::{tiny_skia, usvg};
use riggy_domain::look::Rgb;

const SIZES: [u32; 6] = [16, 22, 24, 32, 48, 64];
/// The text colour in the SVGs, used on light panels.
const DARK_TEXT: &str = "#232629";
/// The colour of the ring in the SVGs, that of Riggy's hologram by default.
const RING: &str = "#f67400";
/// Breeze Dark's text colour, used on dark panels.
const LIGHT_TEXT: &str = "#fcfcfc";

/// Ring opacity while speaking, from the dimmest to the usual icon.
const OPACITIES: [f32; 4] = [0.2, 0.45, 0.7, 1.0];
pub const FULL: usize = OPACITIES.len() - 1;

pub fn brightness(level: f32) -> usize {
    (level.clamp(0.0, 1.0) * FULL as f32).round() as usize
}

/// What the icon shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrayState {
    pub speech: bool,
    pub view: bool,
}

impl TrayState {
    fn svg(self) -> &'static str {
        match (self.speech, self.view) {
            (true, true) => include_str!("../../../../assets/icons/tray-tts-avatar.svg"),
            (true, false) => include_str!("../../../../assets/icons/tray-tts.svg"),
            (false, true) => include_str!("../../../../assets/icons/tray-avatar.svg"),
            (false, false) => include_str!("../../../../assets/icons/tray-off.svg"),
        }
    }

    const ALL: [Self; 4] = [
        Self {
            speech: true,
            view: true,
        },
        Self {
            speech: true,
            view: false,
        },
        Self {
            speech: false,
            view: true,
        },
        Self {
            speech: false,
            view: false,
        },
    ];
}

/// The colour of the ring on a light panel, where white would not be seen.
fn on_light(ring: Rgb) -> Rgb {
    let channels = ring.channels();
    let darkest = channels.into_iter().fold(1.0, f32::min);
    // Only colours close to white are light in all channels.
    if darkest > 0.7 {
        Rgb::of(channels.map(|channel| 0.55 * channel))
    } else {
        ring
    }
}

/// Every state in both colour variants, each at every size in [`SIZES`].
pub struct Icons {
    pub ring: Rgb,
    variants: Vec<Variant>,
}

struct Variant {
    state: TrayState,
    /// One set for every ring opacity when the tray shows the voice.
    on_light: Vec<Vec<Icon>>,
    on_dark: Vec<Vec<Icon>>,
}

impl Icons {
    /// With the ring in this colour.
    pub fn drawn(ring: Rgb) -> Self {
        let (colour, on_light) = (ring.to_string(), on_light(ring).to_string());
        let variants = TrayState::ALL
            .into_iter()
            .map(|state| {
                let svg = state.svg();
                let draw = |svg: &str, colour: &str| {
                    let svg = svg.replace(RING, colour);
                    let opacities = if state.speech && !state.view {
                        &OPACITIES[..]
                    } else {
                        &OPACITIES[FULL..]
                    };
                    opacities
                        .iter()
                        .map(|opacity| {
                            let svg = svg.replace(
                                r#"class="ColorScheme-NeutralText""#,
                                &format!(r#"opacity="{opacity}" class="ColorScheme-NeutralText""#),
                            );
                            rasterise(&with_plain_colours(&svg))
                        })
                        .collect()
                };
                Variant {
                    state,
                    on_light: draw(svg, &on_light),
                    on_dark: draw(&svg.replace(DARK_TEXT, LIGHT_TEXT), &colour),
                }
            })
            .collect();
        Self { ring, variants }
    }

    /// The icon of `state` that contrasts with a dark or light panel.
    pub fn pick(&self, state: TrayState, dark_panel: bool, brightness: usize) -> Vec<Icon> {
        let variant = self
            .variants
            .iter()
            .find(|variant| variant.state == state)
            .expect("every state is drawn");
        let frames = if dark_panel {
            &variant.on_dark
        } else {
            &variant.on_light
        };
        let frame = if state.speech && !state.view {
            brightness
        } else {
            frames.len() - 1
        };
        frames[frame].clone()
    }
}

/// The SVG with each `class="NAME" fill="currentColor"` filled in the colour its `.NAME{color:…}` rule in the `<style>` block sets, which resvg does not resolve.
fn with_plain_colours(svg: &str) -> String {
    let style = svg
        .split_once("<style")
        .and_then(|(_, rest)| rest.split_once("</style>"))
        .map_or("", |(style, _)| style);
    let mut svg = svg.to_owned();
    for rule in style.split('.').skip(1) {
        let Some((class, body)) = rule.split_once('{') else {
            continue;
        };
        let Some(colour) = body.split_once("color:").map(|(_, value)| {
            value
                .trim_end_matches(['}', ' '])
                .split(['}', ';'])
                .next()
                .unwrap_or_default()
                .trim()
        }) else {
            continue;
        };
        svg = svg.replace(
            &format!(r#"class="{class}" fill="currentColor""#),
            &format!(r#"fill="{colour}""#),
        );
    }
    svg
}

fn rasterise(svg: &str) -> Vec<Icon> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default(), &usvg::Resolvers::default())
        .expect("the tray icons are valid SVG");
    SIZES
        .iter()
        .filter_map(|&size| {
            let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
            let scale = size as f32 / tree.size().width();
            resvg::render(
                &tree,
                tiny_skia::Transform::from_scale(scale, scale),
                &mut pixmap.as_mut(),
            );
            Some(Icon {
                width: size as i32,
                height: size as i32,
                data: argb(pixmap.data()),
            })
        })
        .collect()
}

/// tiny-skia's premultiplied RGBA as the StatusNotifierItem pixmap format: ARGB, not premultiplied, in network byte order.
fn argb(rgba: &[u8]) -> Vec<u8> {
    let (pixels, _) = rgba.as_chunks::<4>();
    pixels
        .iter()
        .flat_map(|&[r, g, b, a]| {
            let straight = |c: u8| {
                if a == 0 {
                    0
                } else {
                    ((c as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8
                }
            };
            [a, straight(r), straight(g), straight(b)]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use riggy_domain::agent_programs::AgentProgram;
    use riggy_domain::look::AgentColours;

    use super::*;

    fn usual() -> Rgb {
        AgentColours::usual(AgentProgram::HOST).0
    }

    #[test]
    fn every_state_has_visible_pixels_at_every_size_in_both_variants() {
        let icons = Icons::drawn(usual());
        for state in TrayState::ALL {
            for set in [
                icons.pick(state, false, FULL),
                icons.pick(state, true, FULL),
            ] {
                assert_eq!(set.len(), SIZES.len());
                for icon in set {
                    assert_eq!(icon.data.len(), (icon.width * icon.height * 4) as usize);
                    // A one-unit ring drawn at 16 px covers no pixel fully.
                    assert!(
                        icon.data
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .any(|pixel| pixel[0] > 100),
                        "{state:?} at {} px is blank",
                        icon.width
                    );
                }
            }
        }
    }

    #[test]
    fn the_dark_panel_variant_is_light() {
        let icons = Icons::drawn(usual());
        let state = TrayState {
            speech: false,
            view: false,
        };
        let centre = |set: Vec<Icon>| {
            let icon = &set[5];
            let pixel = ((icon.height / 2 - 10) * icon.width + icon.width / 2) as usize;
            icon.data.as_chunks::<4>().0[pixel][1]
        };
        assert!(centre(icons.pick(state, true, FULL)) > 200);
        assert!(centre(icons.pick(state, false, FULL)) < 60);
    }

    #[test]
    fn the_ring_has_the_colour_of_the_hologram() {
        assert!(RING.eq_ignore_ascii_case(&usual().to_string()));
        let state = TrayState {
            speech: true,
            view: false,
        };
        // The middle of the left side of the ring.
        let [_, colour @ ..] = {
            let icon = &Icons::drawn(Rgb(0x3080C0)).pick(state, true, FULL)[5];
            let pixel = (icon.width * icon.height / 2 + icon.width * 3 / 20) as usize;
            icon.data.as_chunks::<4>().0[pixel]
        };
        assert_eq!(colour, [0x30, 0x80, 0xC0]);
    }

    #[test]
    fn a_white_ring_is_seen_on_a_light_panel() {
        assert_eq!(on_light(Rgb(0xFFFFFF)), Rgb(0x8C8C8C));
        assert_eq!(on_light(Rgb(0xF67400)), Rgb(0xF67400));
        assert_eq!(on_light(Rgb(0x717EFD)), Rgb(0x717EFD));
    }

    #[test]
    fn speech_dims_only_the_ring_of_an_icon_without_an_open_view() {
        let icons = Icons::drawn(Rgb(0x9C71F2));
        let state = TrayState {
            speech: true,
            view: false,
        };
        let dim = icons.pick(state, true, brightness(0.0));
        let bright = icons.pick(state, true, brightness(1.0));
        let pixels =
            |icons: &[Icon], x: usize, y: usize| icons[5].data.as_chunks::<4>().0[y * 64 + x];
        assert!(pixels(&dim, 9, 32)[0] < pixels(&bright, 9, 32)[0] / 2);
        assert_eq!(pixels(&dim, 22, 32), pixels(&bright, 22, 32));
        assert!(pixels(&bright, 22, 32)[0] > 100);
        let shown = TrayState {
            view: true,
            ..state
        };
        assert_eq!(
            icons.pick(shown, true, 0)[5].data,
            icons.pick(shown, true, FULL)[5].data
        );
    }

    #[test]
    fn style_colours_replace_current_color() {
        let svg = r#"<svg><style>.ColorScheme-Text{color:#232629}.ColorScheme-NeutralText{color:#f67400}</style><path class="ColorScheme-Text" fill="currentColor"/><circle class="ColorScheme-NeutralText" fill="currentColor"/></svg>"#;
        let plain = with_plain_colours(svg);
        assert!(
            plain.contains(r##"<path fill="#232629"/>"##)
                && plain.contains(r##"<circle fill="#f67400"/>"##),
            "{plain}"
        );
    }

    #[test]
    fn argb_undoes_premultiplication() {
        assert_eq!(argb(&[64, 0, 32, 128]), [128, 128, 0, 64]);
        assert_eq!(argb(&[0, 0, 0, 0]), [0, 0, 0, 0]);
    }
}
