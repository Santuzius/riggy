//! The colours of everything that is there to be read: the bubble, the settings and the monitors. They are in `godot/themes/`, one file per scheme, which differ in nothing but colours.

use godot::classes::Theme;
use godot::prelude::*;
use riggy_domain::screens::Scheme;

pub fn theme(scheme: Scheme) -> Gd<Theme> {
    load(match scheme {
        Scheme::Dark => "res://themes/dark.tres",
        Scheme::Light => "res://themes/light.tres",
    })
}

#[cfg(test)]
mod tests {
    /// The file without its colours and without the pictures that have colours of their own.
    fn layout(theme: &str) -> Vec<&str> {
        let is_layout = |line: &&str| !line.contains("Color") && !line.starts_with("[ext_resource");
        theme.lines().filter(is_layout).collect()
    }

    /// The names of the items that have a colour.
    fn coloured(theme: &str) -> Vec<&str> {
        let colours = theme.lines().filter(|line| line.contains("Color("));
        colours
            .filter_map(|line| line.split(" = ").next())
            .collect()
    }

    #[test]
    fn the_themes_differ_only_in_their_colours() {
        let dark = include_str!("../../../godot/themes/dark.tres");
        let light = include_str!("../../../godot/themes/light.tres");
        assert_eq!(layout(dark), layout(light));
        assert_eq!(coloured(dark), coloured(light));
    }
}
