//! The skin-select and skin-shop screens as data (`docs/formats/cars.md` §3): camera, turntable, lights, background.

use crate::pieces::Environment;
use crate::tracks::CameraPose;
use crate::tracks::fx::{self, Mtx43};

/// How far the camera moves round the car per frame (fx32 raw radians): one turn in about 10.5 s.
pub const TURNTABLE_STEP: i32 = 41;
/// The camera height both screens settle at, before [`EYE_BASE`] (fx32 raw u).
const TARGET_HEIGHT: i32 = 0x800;
/// Added to the height for the eye's y (fx32 raw u).
const EYE_BASE: i32 = 0x1333;

/// The screens that show a car on a turntable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CarScreen {
    /// `VehicleSelectScreen`, with [`super::Look::SkinSelect`].
    SkinSelect,
    /// `ShopSkinListScreen`, with [`super::Look::Shop`].
    Shop,
}

/// A screen's constants. The car stands at the origin with an identity matrix; the **camera** circles it. fx32 raw;
/// colours 1.0 = full, as the game passes them ([`crate::tracks::color5`] gives the 5-bit value).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenSetup {
    /// Distance from the vertical axis to the eye (u).
    pub distance: i32,
    /// The camera looks at (0, this, 0) (u).
    pub look_at_y: i32,
    /// Vertical field of view (degrees).
    pub fov: i32,
    /// u.
    pub near_clip: i32,
    /// u.
    pub far_clip: i32,
    /// Width ÷ height.
    pub aspect: i32,
    /// Clear colour r, g, b and alpha. With alpha 0 the background shows instead of it.
    pub clear_color: [i32; 4],
    /// The 2D background behind the car, if it can be seen.
    pub background: Option<&'static str>,
    /// Shown on the lower screen.
    pub on_lower_screen: bool,
    /// Material colour slot 0, which all car materials take at load.
    pub ambient: [i32; 3],
    pub diffuse: [i32; 3],
    pub specular: [i32; 3],
    /// Lights 0 and 1 ([`screen_lights`]).
    pub light_mask: u8,
}

/// The constants of a screen; the shop's camera depends on the car.
pub fn screen_setup(screen: CarScreen, car: Environment) -> ScreenSetup {
    let one = fx::ONE;
    let (distance, look_at_y) = match (screen, car) {
        (CarScreen::SkinSelect, _) => (0x519A, 0x733),
        (CarScreen::Shop, Environment::Stadium) => (0x5000, 0x1733),
        (CarScreen::Shop, Environment::Desert) => (0x6CCD, 0x2800),
        (CarScreen::Shop, Environment::Rally) => (0x6000, 0x2000),
    };
    let shop = screen == CarScreen::Shop;
    ScreenSetup {
        distance,
        look_at_y,
        fov: 55 << 12,
        near_clip: 0x19A,
        far_clip: 0x22_6000,
        // FX_Div(16.0, 12.0).
        aspect: 0x1555,
        clear_color: [one, one, one, if shop { 0 } else { one }],
        background: shop.then_some("FrontEnd/Screen/BlankTopBG_1Bit"),
        on_lower_screen: !shop,
        ambient: [0x148; 3],
        diffuse: [0x852; 3],
        specular: [one; 3],
        light_mask: 3,
    }
}

/// The turntable's state. It starts at zero when a screen opens and carries on when the car or skin changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Turntable {
    /// fx32 raw radians, 0..0x6488. At 0 the camera is on the car's left (+X); it moves towards the car's back.
    pub angle: i32,
    /// `cameraHeight` (fx32 raw u): rises from 0 to 0x800 in the first frames.
    pub height: i32,
}

impl Turntable {
    /// The state after `frames` updates of a newly opened screen.
    pub fn at_frame(frames: u32) -> Self {
        let mut t = Self::default();
        // The height has settled long before 64 frames.
        for _ in 0..frames.min(64) {
            t.advance();
        }
        let angle = u64::from(frames) * TURNTABLE_STEP as u64 % fx::TWO_PI as u64;
        t.angle = angle as i32;
        t
    }

    /// One frame. The game draws with the state **before** this ([`Turntable::camera`] first).
    pub fn advance(&mut self) {
        self.angle = self.angle.wrapping_add(TURNTABLE_STEP);
        if self.angle >= fx::TWO_PI {
            self.angle -= fx::TWO_PI;
        }
        if self.angle < 0 {
            self.angle = self.angle.wrapping_add(fx::TWO_PI);
        }
        self.height = self
            .height
            .wrapping_add(fx::mul(TARGET_HEIGHT.wrapping_sub(self.height), 0xF33));
    }

    /// The camera. Its matrix is a **world** matrix whose row 0 points to the camera's left, not a view matrix.
    /// `None` only for states the screens never reach.
    pub fn camera(&self, setup: &ScreenSetup) -> Option<CameraPose> {
        let (s, c) = fx::sin_cos_folded(self.angle)?;
        let mut eye = Mtx43::rot_y(s, c).mul_vec43([setup.distance, 0, 0]);
        eye[1] = self.height.wrapping_add(EYE_BASE);
        let target = [0, setup.look_at_y, 0];
        let up = [0, fx::ONE, 0];
        Some(CameraPose {
            eye,
            target,
            up,
            matrix: fx::look_at(eye, target, up)?,
            fov: setup.fov,
        })
    }
}

/// A light of the car screens, fx32 raw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenLight {
    /// The unit vector the light travels along (world space).
    pub direction: [i32; 3],
    /// r, g, b; 1.0 = full.
    pub color: [i32; 3],
}

/// Lights 0 and 1, set every frame from the camera's **world** matrix ([`CameraPose::matrix`], row 2 = forward).
/// Light 1 swaps x and z, as the game does.
pub fn screen_lights(camera: &Mtx43) -> Option<[ScreenLight; 2]> {
    let f = fx::normalize([camera.m[2][0], 0, camera.m[2][2]])?;
    Some([
        ScreenLight {
            direction: fx::normalize([f[0], -0x1665, f[2]])?,
            color: [0xFD7, 0xFAE, 0xFAE],
        },
        ScreenLight {
            direction: fx::normalize([f[2], -0x2CCC, f[0]])?,
            color: [0x59A; 3],
        },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_camera_starts_left_and_goes_behind() {
        let setup = screen_setup(CarScreen::SkinSelect, Environment::Rally);
        assert_eq!(fx::div(0x10_0000, 0xC_0000), Some(setup.aspect));
        let first = Turntable::default().camera(&setup).unwrap();
        assert_eq!(first.eye, [0x519A, EYE_BASE, 0]);
        // Row 2 looks at the car, i.e. towards −X.
        assert!(first.matrix.m[2][0] < -3900, "{first:?}");
        let quarter = Turntable {
            angle: 0x1922,
            height: TARGET_HEIGHT,
        };
        let eye = quarter.camera(&setup).unwrap().eye;
        assert!(eye[2] < -0x5000 && eye[0].abs() < 0x40, "{eye:?}");
    }

    /// Code constants: `VehicleSelectScreen::updateCarView` (`vehicle_select.cpp:138-144, 339-378`),
    /// `skinViewCameras` (`shop_skin_viewer.cpp:70-74`), both screens' `enter`, `Application::setLayers`.
    #[test]
    fn screen_constants() {
        use Environment::{Desert, Rally, Stadium};
        for (screen, car, distance, look_at_y) in [
            (CarScreen::SkinSelect, Stadium, 0x519A, 0x733),
            (CarScreen::SkinSelect, Desert, 0x519A, 0x733),
            (CarScreen::SkinSelect, Rally, 0x519A, 0x733),
            (CarScreen::Shop, Stadium, 0x5000, 0x1733),
            (CarScreen::Shop, Desert, 0x6CCD, 0x2800),
            (CarScreen::Shop, Rally, 0x6000, 0x2000),
        ] {
            let shop = screen == CarScreen::Shop;
            assert_eq!(
                screen_setup(screen, car),
                ScreenSetup {
                    distance,
                    look_at_y,
                    fov: 0x37000,
                    near_clip: 0x19A,
                    far_clip: 0x226000,
                    aspect: 0x1555,
                    clear_color: [0x1000, 0x1000, 0x1000, if shop { 0 } else { 0x1000 }],
                    background: if shop {
                        Some("FrontEnd/Screen/BlankTopBG_1Bit")
                    } else {
                        None
                    },
                    on_lower_screen: !shop,
                    ambient: [0x148, 0x148, 0x148],
                    diffuse: [0x852, 0x852, 0x852],
                    specular: [0x1000, 0x1000, 0x1000],
                    light_mask: 3,
                },
                "{screen:?} {car:?}"
            );
        }
        // The camera looks along −X at first: the lights are normalize(−1.0, −0x1665, 0) and, with x and z
        // swapped, normalize(0, −0x2CCC, −1.0).
        let setup = screen_setup(CarScreen::Shop, Stadium);
        let camera = Turntable::default().camera(&setup).unwrap();
        assert_eq!(
            screen_lights(&camera.matrix).unwrap(),
            [
                ScreenLight {
                    direction: [-2381, -3333, 0],
                    color: [0xFD7, 0xFAE, 0xFAE],
                },
                ScreenLight {
                    direction: [0, -3857, -1378],
                    color: [0x59A, 0x59A, 0x59A],
                },
            ]
        );
    }

    #[test]
    fn at_frame_equals_stepping() {
        let mut t = Turntable::default();
        for n in 0..2000 {
            assert_eq!(Turntable::at_frame(n), t, "{n}");
            if n >= 3 {
                assert_eq!(t.height, TARGET_HEIGHT);
            }
            t.advance();
        }
        Turntable::at_frame(u32::MAX);
    }

    #[test]
    fn lights_follow_the_camera() {
        let setup = screen_setup(CarScreen::Shop, Environment::Desert);
        let cam = Turntable::default().camera(&setup).unwrap();
        let [a, b] = screen_lights(&cam.matrix).unwrap();
        assert!(a.direction[0] < 0 && a.direction[1] < 0 && a.direction[2] == 0);
        assert!(b.direction[0] == 0 && b.direction[2] < 0);
        assert_eq!(fx::mag(b.direction), fx::ONE);
    }

    #[test]
    fn odd_states_do_not_panic() {
        let mut setup = screen_setup(CarScreen::Shop, Environment::Desert);
        for v in [i32::MIN, -1, 0, i32::MAX] {
            setup.distance = v;
            for angle in [i32::MIN, -1, i32::MAX] {
                let mut t = Turntable { angle, height: v };
                if let Some(c) = t.camera(&setup) {
                    screen_lights(&c.matrix);
                }
                t.advance();
            }
        }
    }
}
