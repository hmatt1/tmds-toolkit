//! Model files by use (`docs/formats/cars.md` §1), and the parts of each look in draw order (§2.7).

use super::CarError;
use crate::nsbmd::bind::game_load_context;
use crate::pieces::Environment;

/// Skins per car.
pub const SKINS: u8 = 16;

/// The materials of `lod0`'s display stand (§3.2): the dome and the floor disc. To show the car alone, skip their
/// shapes **and** the triangles wholly below the disc (`podiumshadow`): the car is modelled there a second time,
/// mirrored, as its reflection.
pub const STAND_MATERIALS: [&str; 2] = ["white", "podiumshadow"];

/// A wheel, in the game's order (§2.3). **Left is +X.**
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WheelId {
    FrontLeft,
    FrontRight,
    RearLeft,
    RearRight,
}

impl WheelId {
    pub const ALL: [WheelId; 4] = [
        WheelId::FrontLeft,
        WheelId::FrontRight,
        WheelId::RearLeft,
        WheelId::RearRight,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn is_left(self) -> bool {
        matches!(self, WheelId::FrontLeft | WheelId::RearLeft)
    }

    /// Front wheels steer.
    pub fn is_front(self) -> bool {
        matches!(self, WheelId::FrontLeft | WheelId::FrontRight)
    }

    /// The hub's file name.
    pub fn short_name(self) -> &'static str {
        ["fl", "fr", "rl", "rr"][self.index()]
    }

    pub fn name(self) -> &'static str {
        ["front left", "front right", "rear left", "rear right"][self.index()]
    }
}

/// One drawn part of a car. [`super::CarParts::matrix`] gives its matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    Body,
    Wheel(WheelId),
    /// Stadium only.
    Hub(WheelId),
    /// A closed volume for shadow polygons, not a decal (§2.5).
    Shadow,
}

impl Part {
    pub fn name(self) -> String {
        match self {
            Part::Body => "body".into(),
            Part::Wheel(w) => format!("{} wheel", w.name()),
            Part::Hub(w) => format!("{} hub", w.name()),
            Part::Shadow => "shadow".into(),
        }
    }
}

/// The four ways the game shows a car.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Look {
    /// `lod0`: high detail with wheels and a display stand. The model stands on its own disc: identity matrix.
    SkinSelect,
    /// `lod0shop`: the same car without the stand; identity matrix. Some of its textures are missing, as in the
    /// game (§3.3).
    Shop,
    /// Level 0: `lod1` with turning wheels, hubs and shadow (the player's car, the replay of the last race).
    RaceNear,
    /// Level 2: `lod3` with built-in wheels, and the shadow (every other car, medal ghosts included). The level
    /// does not depend on distance (§2.8).
    RaceFar,
}

impl Look {
    pub const ALL: [Look; 4] = [Look::SkinSelect, Look::Shop, Look::RaceNear, Look::RaceFar];

    pub fn label(self) -> &'static str {
        match self {
            Look::SkinSelect => "skin select",
            Look::Shop => "shop",
            Look::RaceNear => "your car in a race",
            Look::RaceFar => "other cars in a race",
        }
    }

    /// The body's file name.
    pub fn body_file(self) -> &'static str {
        match self {
            Look::SkinSelect => "lod0",
            Look::Shop => "lod0shop",
            Look::RaceNear => "lod1",
            Look::RaceFar => "lod3",
        }
    }
}

/// A part of a look with its model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartModel {
    pub part: Part,
    /// As the game writes it, e.g. `Cars/Stadium/3/lod1` ([`crate::pieces::model_file`] gives the VFS path).
    pub model: String,
    /// The visual's `drawOrder` (§2.7): the order of translucent polygons.
    pub draw_order: u8,
    /// The models whose textures this one can borrow, in load order ([`game_load_context`]). Empty when it has its
    /// own.
    pub texture_context: Vec<String>,
}

fn check(skin: u8) -> Result<(), CarError> {
    if skin < SKINS {
        Ok(())
    } else {
        Err(CarError::Skin(skin))
    }
}

/// The body model of a look: `Cars/<Car>/<skin>/<file>`.
pub fn skin_model(car: Environment, skin: u8, look: Look) -> Result<String, CarError> {
    check(skin)?;
    Ok(format!("Cars/{}/{skin}/{}", car.name(), look.body_file()))
}

/// `lwheel` or `rwheel`, shared by all skins. The right wheel is its own model, not a mirrored left one.
pub fn wheel_model(car: Environment, wheel: WheelId) -> String {
    let file = if wheel.is_left() { "lwheel" } else { "rwheel" };
    format!("Cars/{}/{file}", car.name())
}

/// The hub of a wheel; `None` for Desert and Rally, which have none.
pub fn hub_model(car: Environment, skin: u8, wheel: WheelId) -> Result<Option<String>, CarError> {
    check(skin)?;
    Ok((car == Environment::Stadium)
        .then(|| format!("Cars/{}/{skin}/{}", car.name(), wheel.short_name())))
}

pub fn shadow_model(car: Environment) -> String {
    format!("Cars/{}/shadow", car.name())
}

/// The parts of a look **in the game's draw order** (§2.7; ties in creation order).
pub fn look_parts(car: Environment, skin: u8, look: Look) -> Result<Vec<PartModel>, CarError> {
    let part = |part: Part, model: String, draw_order: u8| PartModel {
        part,
        texture_context: game_load_context(&model),
        model,
        draw_order,
    };
    let body = skin_model(car, skin, look)?;
    Ok(match look {
        Look::SkinSelect | Look::Shop => vec![part(Part::Body, body, 14)],
        Look::RaceFar => vec![
            part(Part::Body, body, 21),
            part(Part::Shadow, shadow_model(car), 24),
        ],
        Look::RaceNear => {
            let mut v = vec![part(Part::Body, body, 14)];
            for w in WheelId::ALL {
                let left = w.is_left();
                v.push(part(
                    Part::Wheel(w),
                    wheel_model(car, w),
                    if left { 16 } else { 18 },
                ));
                if let Some(hub) = hub_model(car, skin, w)? {
                    v.push(part(Part::Hub(w), hub, if left { 19 } else { 20 }));
                }
            }
            v.push(part(Part::Shadow, shadow_model(car), 16));
            // Creation order above; the layer's sort is stable.
            v.sort_by_key(|p| p.draw_order);
            v
        }
    })
}

/// The models the game asks for, in order. A race loads both levels whatever it shows (`PlayerCar::PlayerCar`);
/// the shop first loads two models only for their textures (`ShopSkinListScreen::loadSkinModel`).
pub fn load_order(car: Environment, skin: u8, look: Look) -> Result<Vec<String>, CarError> {
    let lod1 = skin_model(car, skin, Look::RaceNear)?;
    Ok(match look {
        Look::SkinSelect => vec![skin_model(car, skin, look)?],
        Look::Shop => vec![
            lod1,
            wheel_model(car, WheelId::FrontLeft),
            skin_model(car, skin, look)?,
        ],
        Look::RaceNear | Look::RaceFar => {
            let mut v = vec![lod1, skin_model(car, skin, Look::RaceFar)?];
            for w in WheelId::ALL {
                if w.is_front() {
                    v.push(wheel_model(car, w));
                }
                v.extend(hub_model(car, skin, w)?);
            }
            v.push(shadow_model(car));
            v
        }
    })
}

/// Every car model in the ROM: 265, by car, then skin, then the files all skins share.
pub fn all_models() -> Vec<String> {
    let mut v = Vec::with_capacity(265);
    for car in Environment::ALL {
        for skin in 0..SKINS {
            v.extend(
                Look::ALL
                    .iter()
                    .flat_map(|&l| skin_model(car, skin, l).ok()),
            );
            v.extend(
                WheelId::ALL
                    .iter()
                    .flat_map(|&w| hub_model(car, skin, w).ok().flatten()),
            );
        }
        v.push(wheel_model(car, WheelId::FrontLeft));
        v.push(wheel_model(car, WheelId::FrontRight));
        v.push(shadow_model(car));
    }
    v
}

/// The models no code loads: `lod0shop` of the free skins, because the shop's preview is always `item + 6` (§1.2).
pub fn never_loaded() -> Vec<String> {
    Environment::ALL
        .into_iter()
        .flat_map(|car| {
            (0..super::FREE_SKINS).flat_map(move |s| skin_model(car, s, Look::Shop).ok())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts() {
        let all = all_models();
        assert_eq!(all.len(), 265);
        let of = |c: &str| all.iter().filter(|m| m.contains(c)).count();
        assert_eq!([of("Stadium"), of("Desert"), of("Rally")], [131, 67, 67]);
        let set: std::collections::BTreeSet<_> = all.iter().collect();
        assert_eq!(set.len(), 265);
        let never = never_loaded();
        assert_eq!(never.len(), 18);
        // Everything else is loaded by some look.
        let mut loaded = std::collections::BTreeSet::new();
        for car in Environment::ALL {
            for s in 0..SKINS {
                for l in Look::ALL {
                    if l == Look::Shop && s < super::super::FREE_SKINS {
                        continue;
                    }
                    loaded.extend(load_order(car, s, l).unwrap());
                }
            }
        }
        assert_eq!(loaded.len(), 265 - 18);
        assert!(never.iter().all(|m| !loaded.contains(m)));
    }

    #[test]
    fn race_parts_are_in_draw_order() {
        let p = look_parts(Environment::Stadium, 3, Look::RaceNear).unwrap();
        let got: Vec<(&str, u8)> = p.iter().map(|p| (p.model.as_str(), p.draw_order)).collect();
        assert_eq!(
            got,
            [
                ("Cars/Stadium/3/lod1", 14),
                ("Cars/Stadium/lwheel", 16),
                ("Cars/Stadium/lwheel", 16),
                ("Cars/Stadium/shadow", 16),
                ("Cars/Stadium/rwheel", 18),
                ("Cars/Stadium/rwheel", 18),
                ("Cars/Stadium/3/fl", 19),
                ("Cars/Stadium/3/rl", 19),
                ("Cars/Stadium/3/fr", 20),
                ("Cars/Stadium/3/rr", 20),
            ]
        );
        assert_eq!(p[0].texture_context, Vec::<String>::new());
        assert_eq!(p[6].texture_context[0], "cars/stadium/3/lod1");
    }

    /// Code constants: `PlayerCar::PlayerCar` (`ov002_player_car.cpp:476-597`).
    #[test]
    fn other_cars_and_the_race_load_order() {
        let far: Vec<(String, u8)> = look_parts(Environment::Rally, 0, Look::RaceFar)
            .unwrap()
            .into_iter()
            .map(|p| (p.model, p.draw_order))
            .collect();
        assert_eq!(
            far,
            [
                ("Cars/Rally/0/lod3".to_owned(), 21),
                ("Cars/Rally/shadow".to_owned(), 24)
            ]
        );
        for look in [Look::RaceNear, Look::RaceFar] {
            assert_eq!(
                load_order(Environment::Stadium, 3, look).unwrap(),
                [
                    "Cars/Stadium/3/lod1",
                    "Cars/Stadium/3/lod3",
                    "Cars/Stadium/lwheel",
                    "Cars/Stadium/3/fl",
                    "Cars/Stadium/rwheel",
                    "Cars/Stadium/3/fr",
                    "Cars/Stadium/3/rl",
                    "Cars/Stadium/3/rr",
                    "Cars/Stadium/shadow",
                ]
            );
            assert_eq!(
                load_order(Environment::Rally, 15, look).unwrap(),
                [
                    "Cars/Rally/15/lod1",
                    "Cars/Rally/15/lod3",
                    "Cars/Rally/lwheel",
                    "Cars/Rally/rwheel",
                    "Cars/Rally/shadow",
                ]
            );
        }
        assert_eq!(
            load_order(Environment::Rally, 2, Look::SkinSelect).unwrap(),
            ["Cars/Rally/2/lod0"]
        );
        assert_eq!(
            load_order(Environment::Desert, 9, Look::Shop).unwrap(),
            [
                "Cars/Desert/9/lod1",
                "Cars/Desert/lwheel",
                "Cars/Desert/9/lod0shop"
            ]
        );
    }

    #[test]
    fn skins_are_bounded() {
        for look in Look::ALL {
            assert_eq!(
                look_parts(Environment::Rally, 16, look),
                Err(CarError::Skin(16))
            );
            assert!(load_order(Environment::Rally, 255, look).is_err());
        }
        assert!(hub_model(Environment::Rally, 16, WheelId::RearLeft).is_err());
    }
}
