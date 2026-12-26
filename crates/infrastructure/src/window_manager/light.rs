//! The colours on the screen around the mascot, from KWin's [ScreenShot2](https://invent.kde.org/plasma/kwin/-/blob/master/src/plugins/screenshot/org.kde.KWin.ScreenShot2.xml). It asks the user nothing and shows no sign of a shared screen.

use std::collections::HashMap;
use std::io::Read;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use riggy_domain::light::{Light, SideLight};
use riggy_domain::ports::DesktopLight;
use riggy_domain::screens::Area;
use zbus::blocking::Connection as Bus;
use zbus::blocking::connection::Builder;
use zbus::zvariant::{Fd, OwnedValue, Value};

use super::Outcome;
use super::screens::scale;

const KWIN: &str = "org.kde.KWin";
const PATH: &str = "/org/kde/KWin/ScreenShot2";
const INTERFACE: &str = "org.kde.KWin.ScreenShot2";
/// The first version that leaves out the windows of the program that asks. Otherwise Riggy would shine on itself.
const WITHOUT_CALLER: u32 = 5;

/// How long the light stays the same, and how long to wait after a failure.
const LOOK: Duration = Duration::from_millis(250);
const RETRY: Duration = Duration::from_secs(10);
/// How long KWin may take to answer.
const ANSWER: Duration = Duration::from_secs(2);
/// Only every so many pixels count, in both directions.
const STEP: usize = 4;

pub struct KWinLight {
    /// To the thread that looks.
    areas: Sender<Option<Area>>,
    light: Arc<Mutex<Option<SideLight>>>,
}

impl KWinLight {
    pub fn new() -> Self {
        let (areas, wanted) = channel();
        let light = Arc::new(Mutex::new(None));
        let seen = light.clone();
        std::thread::spawn(move || keep_looking(&wanted, &seen));
        Self { areas, light }
    }
}

impl Default for KWinLight {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopLight for KWinLight {
    fn is_offered(&self) -> bool {
        let one_pixel = Area {
            width: 1,
            height: 1,
            ..Area::default()
        };
        // Some versions refuse programs they do not know, so only a try tells.
        bus().is_ok_and(|bus| {
            version(&bus).is_ok_and(|version| version >= WITHOUT_CALLER)
                && picture(&bus, one_pixel).is_ok()
        })
    }

    fn watch(&self, area: Option<Area>) {
        let _ = self.areas.send(area);
    }

    fn light(&self) -> Option<SideLight> {
        *self.light.lock().unwrap()
    }
}

fn bus() -> zbus::Result<Bus> {
    Builder::session()?.method_timeout(ANSWER).build()
}

/// Ends when nobody wants the light any more.
fn keep_looking(wanted: &Receiver<Option<Area>>, light: &Mutex<Option<SideLight>>) {
    let mut area = None;
    let mut desktop = None;
    let mut complained = false;
    loop {
        if area.is_none() {
            *light.lock().unwrap() = None;
            match wanted.recv() {
                Ok(next) => area = next,
                Err(_) => return,
            }
        }
        loop {
            match wanted.try_recv() {
                Ok(next) => area = next,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        let Some(area) = area else {
            continue;
        };
        if desktop.is_none() {
            desktop = Desktop::new().ok();
        }
        let seen = desktop
            .as_ref()
            .ok_or_else(|| "no session bus".into())
            .and_then(|desktop| desktop.light_around(area));
        match seen {
            Ok(seen) => {
                *light.lock().unwrap() = Some(seen);
                std::thread::sleep(LOOK);
            }
            Err(err) => {
                *light.lock().unwrap() = None;
                if !complained {
                    eprintln!("riggy-view: no light from the desktop: {err}");
                    complained = true;
                }
                std::thread::sleep(RETRY);
            }
        }
    }
}

struct Desktop {
    bus: Bus,
    /// How many pixels X11 programs draw per unit of KWin.
    scale: f64,
}

impl Desktop {
    fn new() -> Outcome<Self> {
        let bus = bus()?;
        if version(&bus)? < WITHOUT_CALLER {
            return Err("this KWin would not leave out Riggy itself".into());
        }
        let scale = x11rb::connect(None).map_or(1.0, |(x11, screen)| {
            use x11rb::connection::Connection as _;
            scale(&x11, x11.setup().roots[screen].root)
        });
        Ok(Self { bus, scale })
    }

    fn light_around(&self, area: Area) -> Outcome<SideLight> {
        let units = |pixels: i32| (f64::from(pixels) / self.scale).round() as i32;
        let area = Area {
            x: units(area.x),
            y: units(area.y),
            width: units(area.width).max(1),
            height: units(area.height).max(1),
        };
        Ok(picture(&self.bus, area)?.light_to_middle())
    }
}

fn version(bus: &Bus) -> Outcome<u32> {
    let properties = "org.freedesktop.DBus.Properties";
    let answer = bus.call_method(
        Some(KWIN),
        PATH,
        Some(properties),
        "Get",
        &(INTERFACE, "Version"),
    )?;
    Ok(answer.body().deserialize::<OwnedValue>()?.try_into()?)
}

/// What the screen shows there, without this program's own windows. Nothing is written to a file.
fn picture(bus: &Bus, area: Area) -> Outcome<Picture> {
    let (mut pixels, writer) = std::io::pipe()?;
    // KWin answers first and then writes, but the pipe is too small to rely on that.
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        pixels.read_to_end(&mut bytes).map(|_| bytes)
    });
    let options = HashMap::from([("hide-caller-windows", Value::from(true))]);
    let answer = bus.call_method(
        Some(KWIN),
        PATH,
        Some(INTERFACE),
        "CaptureArea",
        &(
            area.x,
            area.y,
            area.width.cast_unsigned(),
            area.height.cast_unsigned(),
            options,
            Fd::from(&writer),
        ),
    );
    // The reader waits until nobody can write any more.
    drop(writer);
    let answer = answer?;
    let facts: HashMap<String, OwnedValue> = answer.body().deserialize()?;
    let number = |name: &str| -> Outcome<u32> {
        let value = facts
            .get(name)
            .ok_or("KWin does not describe its picture")?;
        Ok(u32::try_from(value)?)
    };
    let bytes = reader.join().map_err(|_| "the picture got lost")??;
    Picture::new(
        bytes,
        number("width")? as usize,
        number("height")? as usize,
        number("stride")? as usize,
        number("format")?,
    )
}

struct Picture {
    bytes: Vec<u8>,
    width: usize,
    height: usize,
    stride: usize,
    /// Where red, green and blue are in the four bytes of a pixel.
    order: [usize; 3],
}

impl Picture {
    fn new(
        bytes: Vec<u8>,
        width: usize,
        height: usize,
        stride: usize,
        format: u32,
    ) -> Outcome<Self> {
        // The numbers of `QImage::Format`.
        let order = match format {
            4..=6 => [2, 1, 0],
            16..=18 => [0, 1, 2],
            _ => return Err(format!("unknown kind of picture {format}").into()),
        };
        if width == 0 || stride < width * 4 || bytes.len() < stride * height {
            return Err("the picture is not complete".into());
        }
        Ok(Self {
            bytes,
            width,
            height,
            stride,
            order,
        })
    }

    /// The light that reaches the middle from each side. The further away a pixel is on that side, the more it counts there; those behind the middle hardly count. What lies beyond the screen is black.
    fn light_to_middle(&self) -> SideLight {
        let mut sides = [[0.0_f32; 3]; 4];
        let mut weights = [0.0_f32; 4];
        let amounts: [f32; 256] = std::array::from_fn(|value| amount(value as f32 / 255.0));
        for row in (STEP / 2..self.height).step_by(STEP) {
            let up = 1.0 - 2.0 * (row as f32 + 0.5) / self.height as f32;
            let pixels = &self.bytes[row * self.stride..][..self.width * 4];
            for (column, pixel) in pixels
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .skip(STEP / 2)
                .step_by(STEP)
            {
                let across = 2.0 * (column as f32 + 0.5) / self.width as f32 - 1.0;
                let light = self
                    .order
                    .map(|channel| amounts[usize::from(pixel[channel])]);
                let shares = [-across, across, up, -up].map(|share| share.max(0.0));
                for ((side, weight), share) in sides.iter_mut().zip(&mut weights).zip(shares) {
                    *weight += share;
                    for (sum, amount) in side.iter_mut().zip(light) {
                        *sum += amount * share;
                    }
                }
            }
        }
        for (side, weight) in sides.iter_mut().zip(weights) {
            *side = side.map(|sum| sum / weight.max(1e-6));
        }
        let [left, right, above, below]: [Light; 4] = sides;
        SideLight {
            left,
            right,
            above,
            below,
        }
    }
}

/// How much light a screen gives for a channel from 0 to 1 (sRGB).
fn amount(value: f32) -> f32 {
    if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 64 x 64 pixels in the order blue, green, red.
    fn painted(colour: impl Fn(usize, usize) -> [u8; 3]) -> Picture {
        const SIDE: usize = 64;
        let pixels = (0..SIDE * SIDE).flat_map(|number| {
            let [r, g, b] = colour(number % SIDE, number / SIDE);
            [b, g, r, 255]
        });
        Picture::new(pixels.collect(), SIDE, SIDE, SIDE * 4, 6).unwrap()
    }

    #[test]
    fn a_white_desktop_shines_equally_from_all_sides() {
        let light = painted(|_, _| [255; 3]).light_to_middle();
        for side in [light.left, light.right, light.above, light.below] {
            for amount in side {
                assert!((amount - 1.0).abs() < 0.02, "{light:?}");
            }
        }
    }

    #[test]
    fn a_red_window_on_the_left_shines_from_there() {
        let light = painted(|x, _| if x < 32 { [255, 0, 0] } else { [0; 3] }).light_to_middle();
        assert!(light.left[0] > 0.98 && light.left[1] == 0.0);
        assert_eq!(light.right, [0.0; 3]);
        assert!((light.above[0] - 0.5).abs() < 0.05);
        assert!((light.above[0] - light.below[0]).abs() < 0.05);
    }

    #[test]
    fn only_complete_pictures_of_known_kinds_count() {
        assert!(Picture::new(vec![0; 16], 2, 2, 8, 6).is_ok());
        assert!(Picture::new(vec![0; 15], 2, 2, 8, 6).is_err());
        assert!(Picture::new(vec![0; 16], 2, 2, 8, 30).is_err());
    }
}
