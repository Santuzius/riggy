//! Where the Riggies stand while they greet the user: casually at both sides of the setup window, which leaves space for them if it fills the screen.

use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::greeting::{Greeting, Scene};
use riggy_domain::messages::Request;
use riggy_domain::screens::{Area, Screen};
use riggy_domain::settings::{MascotPlace, Place};

/// Their size as a share of the screen, if that is smaller than their first one.
const SHARE: (f32, f32) = (0.2, 0.36);
/// How much of its window a Riggy fills; only the empty edge may be over the setup or outside of the screen.
const SEEN: f32 = 0.8;
/// How much of the window stays for the setup itself.
const CONTENT: i32 = 560;
/// The middles of one and of two Riggies at a side, as shares of the height, first on the right and then on the left. Above each is space for its bubble, which covers nothing that the user has to read.
const HEIGHTS: [(f32, [f32; 2]); 2] = [(0.5, [0.39, 0.83]), (0.8, [0.27, 0.74])];
/// Where they stand in the free space beside the window, from it to the edge of the screen.
const DEPTHS: [f32; 4] = [0.35, 0.6, 0.7, 0.25];
/// How far they turn to the window, in degrees.
const TURN: f32 = 14.0;

/// Where they stand, and how much space the setup leaves for them on the left and on the right.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arrangement {
    pub scene: Scene,
    pub margins: (i32, i32),
}

/// The places of these Riggies beside the window; none without a screen.
pub fn arrangement(
    riggies: &[AgentProgram],
    window: Area,
    screens: &[Screen],
) -> Option<Arrangement> {
    let shared = |screen: &&Screen| {
        let shared = screen.area.shared_with(window);
        i64::from(shared.width) * i64::from(shared.height)
    };
    let screen = screens.iter().max_by_key(shared)?;
    let free = screen.free;
    let size = (free.width as f32 * SHARE.0)
        .min(free.height as f32 * SHARE.1)
        .min(MascotPlace::FIRST_SIZE as f32) as i32;
    let seen = (size as f32 * SEEN) as i32;
    let sides = [
        (free.right() - window.right()).max(0),
        (window.x - free.x).max(0),
    ];
    // What the window lacks beside it, if somebody stands there.
    let mut margins = [0, 1].map(|side| match riggies.get(side) {
        Some(_) => (seen - sides[side]).max(0),
        None => 0,
    });
    let most = (window.width - CONTENT).max(0);
    let whole = margins[0] + margins[1];
    if whole > most {
        margins = margins.map(|margin| margin * most / whole);
    }
    let scene = riggies.iter().enumerate().map(|(number, &agent)| {
        let side = number % 2;
        let at_side = riggies.iter().skip(side).step_by(2).count();
        let (alone, both) = HEIGHTS[side];
        let height = match at_side {
            1 => alone,
            _ => both[number / 2 % 2],
        };
        let beside = sides[side];
        let depth = DEPTHS[number % DEPTHS.len()] * (beside - seen).max(0) as f32;
        let from_edge = beside.max(seen) - depth as i32 - seen / 2;
        let from_right = match side {
            0 => from_edge,
            _ => free.width - from_edge,
        };
        let lowest = free.height - size / 2;
        let y = ((free.height as f32 * height) as i32).min(lowest);
        let place = MascotPlace {
            size: size as u32,
            turn: if side == 0 { -TURN } else { TURN },
            tilt: 0.0,
            places: vec![Place {
                screen: screen.name.clone(),
                from_right,
                from_bottom: free.height - y,
            }],
        };
        (agent, place)
    });
    let scene = scene.collect();
    Some(Arrangement {
        scene,
        margins: (margins[1], margins[0]),
    })
}

/// What the core has to do so that the Riggies greet as wanted, after what it was asked for last.
pub fn requests(
    before: Option<&(Scene, Greeting)>,
    wanted: Option<&(Scene, Greeting)>,
) -> Vec<Request> {
    let Some((scene, greeting)) = wanted else {
        return before.map(|_| Request::EndGreeting).into_iter().collect();
    };
    let have_come = before.is_some_and(|(present, _)| present == scene);
    let has_said = have_come && before.is_some_and(|(_, said)| said == greeting);
    let come = (!have_come).then(|| Request::Greet(scene.clone()));
    let welcome = (!has_said && *greeting == Greeting::Welcome).then_some(Request::Welcome);
    come.into_iter().chain(welcome).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(width: i32, height: i32) -> Screen {
        let area = Area {
            x: 0,
            y: 0,
            width,
            height,
        };
        let free = Area {
            height: height - 44,
            ..area
        };
        Screen {
            name: "one".into(),
            area,
            free,
        }
    }

    fn areas(arrangement: &Arrangement, free: Area) -> Vec<Area> {
        let places = arrangement.scene.values();
        places
            .map(|place| {
                let Place {
                    from_right,
                    from_bottom,
                    ..
                } = place.places[0];
                let middle = (free.right() - from_right, free.bottom() - from_bottom);
                Area::around(middle, (place.size as f32 * SEEN) as i32)
            })
            .collect()
    }

    /// Nobody covers the setup or another one, and everyone is wholly on the screen.
    #[test]
    fn everyone_has_space_beside_the_setup() {
        let windows = |screen: &Screen| {
            let free = screen.free;
            let (width, height) = (1040.min(free.width), 700.min(free.height));
            let centred = Area {
                x: (free.width - width) / 2,
                y: (free.height - height) / 2,
                width,
                height,
            };
            let at_the_left = Area { x: 0, ..centred };
            [centred, at_the_left, free]
        };
        for screen in [screen(1366, 768), screen(1920, 1080), screen(3840, 1600)] {
            for window in windows(&screen) {
                for count in 1..=4 {
                    let riggies = &AgentProgram::ALL[..count];
                    let screens = std::slice::from_ref(&screen);
                    let found = arrangement(riggies, window, screens).unwrap();
                    let (left, right) = found.margins;
                    let content = Area {
                        x: window.x + left,
                        width: window.width - left - right,
                        ..window
                    };
                    let areas = areas(&found, screen.free);
                    for (number, area) in areas.iter().enumerate() {
                        assert_eq!(screen.free.shared_with(*area), *area);
                        let others = areas[..number].iter().chain([&content]);
                        for other in others {
                            let shared = area.shared_with(*other);
                            assert_eq!(shared.width.min(shared.height), 0, "{window:?} {found:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn riggies_come_once_and_leave_once() {
        let scene = Scene::from([(AgentProgram::Codex, MascotPlace::default())]);
        let hello = (scene.clone(), Greeting::Hello);
        let welcome = (scene.clone(), Greeting::Welcome);
        assert_eq!(requests(None, None), []);
        assert_eq!(
            requests(None, Some(&hello)),
            [Request::Greet(scene.clone())]
        );
        assert_eq!(requests(Some(&hello), Some(&hello)), []);
        assert_eq!(requests(Some(&hello), Some(&welcome)), [Request::Welcome]);
        assert_eq!(
            requests(None, Some(&welcome)),
            [Request::Greet(scene), Request::Welcome]
        );
        assert_eq!(requests(Some(&welcome), None), [Request::EndGreeting]);
    }
}
