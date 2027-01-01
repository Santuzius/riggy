//! Carries the mascot's window along its flight in a thread of its own. If the window only moved with each new picture, a Riggy that is large or drawn on a busy graphics chip would jerk.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use godot::prelude::*;
use riggy_domain::ports::WindowManager;
use riggy_domain::screens::Area;

use super::flight::Flight;
use super::handling::whole;

/// How long the window rests between two moves: about half a picture of a usual screen, so that each of them shows another place.
const PAUSE: Duration = Duration::from_millis(7);

/// What the flight depends on, as of the last picture.
#[derive(Clone, Copy, Debug)]
pub struct Course {
    /// Where the mouse is, and whether its button still holds Riggy.
    pub mouse: Vector2,
    pub pressed: bool,
    /// How fast Riggy follows it, see [`Flight::follow`].
    pub rate: f32,
    /// The window and its size. None if there is none to move.
    pub window: Option<(u32, i32)>,
}

#[derive(Default)]
struct State {
    /// Riggy follows the mouse or is still on its way.
    flight: Option<Flight>,
    /// None while the flight has to wait.
    course: Option<Course>,
    ended: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    news: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

pub struct Carrier {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Carrier {
    pub fn new(manager: Arc<dyn WindowManager>) -> Self {
        let shared = Arc::<Shared>::default();
        let own = shared.clone();
        let thread = std::thread::spawn(move || carry(&own, manager.as_ref()));
        Self {
            shared,
            thread: Some(thread),
        }
    }

    /// The flight as it is at this moment.
    pub fn flight(&self) -> Option<Flight> {
        self.shared.state().flight
    }

    pub fn flies(&self) -> bool {
        self.flight().is_some()
    }

    /// Changes the flight, if there is one.
    pub fn change(&self, change: impl FnOnce(&mut Flight)) {
        if let Some(flight) = &mut self.shared.state().flight {
            change(flight);
        }
    }

    /// Changes the flight, or a new one that begins there.
    pub fn change_or_start(&self, middle: Vector2, change: impl FnOnce(&mut Flight)) {
        let flight = &mut self.shared.state().flight;
        change(flight.get_or_insert_with(|| Flight::from(middle)));
    }

    pub fn start(&self, flight: Flight) {
        self.shared.state().flight = Some(flight);
    }

    /// Goes on flying like this, or waits.
    pub fn steer(&self, course: Option<Course>) {
        self.shared.state().course = course;
        self.shared.news.notify_one();
    }

    /// The flight is over. The next one does not begin with the course of this one.
    pub fn land(&self) {
        let mut state = self.shared.state();
        (state.flight, state.course) = (None, None);
    }
}

impl Drop for Carrier {
    fn drop(&mut self) {
        self.shared.state().ended = true;
        self.shared.news.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn carry(shared: &Shared, manager: &dyn WindowManager) {
    let mut state = shared.state();
    let mut before = Instant::now();
    let mut placed = None;
    while !state.ended {
        let State { flight, course, .. } = &mut *state;
        let (Some(flight), Some(course)) = (flight, course) else {
            state = shared.news.wait(state).unwrap();
            (before, placed) = (Instant::now(), None);
            continue;
        };
        let delta = before.elapsed().as_secs_f32();
        before = Instant::now();
        flight.follow(course.mouse, course.pressed, course.rate, delta);
        let middle = whole(flight.middle());
        if let Some((window, size)) = course.window
            && placed.replace(middle) != Some(middle)
        {
            manager.place(window, Area::around(middle, size));
        }
        drop(state);
        std::thread::sleep(PAUSE);
        state = shared.state();
    }
}

#[cfg(test)]
mod tests {
    use riggy_domain::screens::Surroundings;

    use super::*;

    /// Where the window has been put.
    #[derive(Default)]
    struct Places(Mutex<Vec<Area>>);

    impl WindowManager for Places {
        fn keep_as_mascot(&self, _: u32) {}
        fn keep_as_bubble(&self, _: u32) {}
        fn raise(&self, _: u32) {}

        fn place(&self, _: u32, area: Area) {
            self.0.lock().unwrap().push(area);
        }

        fn bring_forward(&self, _: u32) {}

        fn surroundings(&self) -> Surroundings {
            Surroundings::default()
        }
    }

    #[test]
    fn the_window_goes_on_without_new_pictures() {
        let places = Arc::new(Places::default());
        let carrier = Carrier::new(places.clone());
        carrier.change_or_start(Vector2::ZERO, |flight| flight.hold(Vector2::ZERO));
        carrier.steer(Some(Course {
            mouse: Vector2::new(300.0, 0.0),
            pressed: false,
            rate: 40.0,
            window: Some((1, 100)),
        }));
        let started = Instant::now();
        while !carrier.flight().unwrap().has_arrived() {
            assert!(started.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        carrier.land();
        assert!(!carrier.flies());
        let places = places.0.lock().unwrap();
        assert_eq!(places.last(), Some(&Area::around((300, 0), 100)));
        assert!(places.len() > 5);
    }
}
