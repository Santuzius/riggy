//! The light that reaches Riggy from what is around it.

/// Amounts of red, green and blue light. A surface as bright as a white screen gives 1 of each; twice the number is twice the light.
pub type Light = [f32; 3];

/// The light from each side, as the user sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SideLight {
    pub left: Light,
    pub right: Light,
    pub above: Light,
    pub below: Light,
}

/// How much light that is for an eye, which sees green best and blue worst.
pub fn brightness([red, green, blue]: Light) -> f32 {
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

impl SideLight {
    /// The same light from everywhere.
    pub fn all_around(light: Light) -> Self {
        Self {
            left: light,
            right: light,
            above: light,
            below: light,
        }
    }

    /// How bright it is on average of all sides.
    pub fn brightness(&self) -> f32 {
        let sides = [self.left, self.right, self.above, self.below];
        sides.map(brightness).iter().sum::<f32>() / 4.0
    }

    /// The same light with its colours this many times as far from grey.
    pub fn vivid(self, times: f32) -> Self {
        let vivid = |light: Light| {
            let grey = light.iter().sum::<f32>() / 3.0;
            light.map(|amount| (grey + (amount - grey) * times).max(0.0))
        };
        Self {
            left: vivid(self.left),
            right: vivid(self.right),
            above: vivid(self.above),
            below: vivid(self.below),
        }
    }
}

/// The light at a place that comes from the six sides of the room: x, y and z there and back, in the order +x, -x, +y, -y, +z, -z.
///
/// Known as an ambient cube. Source: J. Mitchell, G. McTaggart and C. Green, "Shading in Valve's Source Engine", ACM SIGGRAPH 2006 Courses.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightCube(pub [Light; 6]);

impl LightCube {
    /// What a surface gets that faces this direction, given with the length 1.
    pub fn from(&self, direction: [f32; 3]) -> Light {
        let mut light = Light::default();
        for (axis, along) in direction.into_iter().enumerate() {
            let side = self.0[2 * axis + usize::from(along < 0.0)];
            for (sum, amount) in light.iter_mut().zip(side) {
                *sum += amount * along * along;
            }
        }
        light
    }

    /// The light at a place between this one and the other: 0 is here, 1 is there.
    pub fn towards(self, other: Self, part: f32) -> Self {
        Self(std::array::from_fn(|side| {
            std::array::from_fn(|channel| {
                let (here, there) = (self.0[side][channel], other.0[side][channel]);
                here + (there - here) * part
            })
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_white_screen_all_around_is_as_bright_as_one() {
        let white = SideLight::all_around([1.0; 3]);
        assert!((white.brightness() - 1.0).abs() < 1e-6);
        assert!(brightness([0.0, 1.0, 0.0]) > brightness([1.0, 0.0, 0.0]));
        assert_eq!(SideLight::default().brightness(), 0.0);
    }

    #[test]
    fn vivid_light_keeps_grey_and_never_takes_light_away() {
        let light = SideLight {
            left: [0.5; 3],
            right: [0.6, 0.3, 0.0],
            ..SideLight::default()
        };
        let vivid = light.vivid(2.0);
        assert_eq!(vivid.left, light.left);
        assert!((vivid.right[0] - 0.9).abs() < 1e-6);
        assert_eq!(vivid.right[2], 0.0);
    }

    #[test]
    fn a_light_cube_gives_each_side_its_own_light() {
        let cube = LightCube(std::array::from_fn(|side| [side as f32, 0.0, 1.0]));
        assert_eq!(cube.from([1.0, 0.0, 0.0]), [0.0, 0.0, 1.0]);
        assert_eq!(cube.from([0.0, -1.0, 0.0]), [3.0, 0.0, 1.0]);
        let slanted = cube.from([0.6, 0.0, 0.8]);
        assert!((slanted[0] - 0.64 * 4.0).abs() < 1e-6 && (slanted[2] - 1.0).abs() < 1e-6);
        let halfway = cube.towards(LightCube::default(), 0.5);
        assert_eq!(halfway.0[5], [2.5, 0.0, 0.5]);
    }
}
