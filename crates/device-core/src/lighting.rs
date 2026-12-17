use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum Effect {
    #[default]
    Static,
    Spectrum,
    Breathing,
    Starlight,
    Wave,
    Tide,
    Reactive,
    Fire,
    Audio,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Zone {
    pub effect: Effect,
    pub color: u32,
    pub second: Option<u32>,
    pub random: bool,
    pub brightness: u8,
    pub speed: u8,
    pub reverse: bool,
}

impl Default for Zone {
    fn default() -> Self {
        Self {
            effect: Effect::Static,
            color: 0x35d6a0,
            second: None,
            random: false,
            brightness: 100,
            speed: 3,
            reverse: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct Lighting {
    pub zones: [Zone; 12],
}

use anyhow::{Result, ensure};

fn blend(a: u32, b: u32, t: f32) -> [u8; 3] {
    [16, 8, 0].map(|shift| {
        let start = ((a >> shift) & 255) as f32;
        let end = ((b >> shift) & 255) as f32;
        (start + (end - start) * t.clamp(0., 1.)).round() as u8
    })
}

fn rainbow(phase: f32) -> [u8; 3] {
    let colors = [
        0xff3030, 0xffca16, 0x20ef68, 0x10dcff, 0x3555ff, 0xe740dc, 0xff3030,
    ];
    let p = phase.rem_euclid(1.) * 6.;
    let i = (p as usize).min(5);
    blend(colors[i], colors[i + 1], p.fract())
}

fn noise(index: u32) -> f32 {
    let v = index.wrapping_mul(0x9e3779b9);
    (v ^ (v >> 16)).wrapping_mul(0x85ebca6b) as f32 / u32::MAX as f32
}

impl Zone {
    fn pixel(&self, index: usize, seconds: f32, click_age: f32, audio: f32) -> [u8; 3] {
        let speed = self.speed as f32;
        let time = seconds * (0.10 + speed * 0.065);
        let offset = index as f32 / 11. * if self.reverse { 1. } else { -1. };
        let mut level = self.brightness as f32 / 100.;
        let color = match self.effect {
            Effect::Static => blend(self.color, 0, 0.),
            Effect::Spectrum => rainbow(time * 0.4),
            Effect::Wave => rainbow(time + offset),
            Effect::Tide if self.random => {
                let phase = 2. * (time + offset + 1.) + 0.5;
                let cycle = phase.floor() as u32;
                let a = rainbow(noise(cycle));
                let b = rainbow(noise(cycle + 1));
                let t = 0.5 - 0.5 * (phase.fract() * std::f32::consts::PI).cos();
                std::array::from_fn(|i| (a[i] as f32 * (1. - t) + b[i] as f32 * t).round() as u8)
            }
            Effect::Tide => blend(
                self.color,
                self.second.unwrap_or(0x145af2),
                0.5 + 0.5 * ((time + offset) * std::f32::consts::TAU).sin(),
            ),
            Effect::Breathing | Effect::Starlight => {
                let stars = self.effect == Effect::Starlight;
                let cycle = if stars {
                    seconds / (speed * 0.5) + noise(index as u32 + 1)
                } else {
                    time
                };
                let seed = cycle.floor() as u32 + if stars { index as u32 * 101 } else { 0 };
                level *= (cycle.fract() * std::f32::consts::PI).sin().powi(2);
                if stars && noise(seed + 19) < 0.5 {
                    level = 0.
                }
                if self.random {
                    rainbow(noise(seed + 9))
                } else {
                    blend(
                        self.color,
                        self.second.unwrap_or(self.color),
                        (seed % 2) as f32,
                    )
                }
            }
            Effect::Reactive => {
                level *= (1. - click_age / (speed * 0.35)).max(0.);
                blend(self.color, 0, 0.)
            }
            Effect::Fire => {
                let flame = time * 33.;
                let seed = flame as u32 + index as u32 * 409;
                let heat = noise(seed) * (1. - flame.fract()) + noise(seed + 1) * flame.fract();
                level *= 0.5 + 0.5 * heat;
                blend(0xe62604, 0xffd04d, heat * heat)
            }
            Effect::Audio => {
                let power = (audio.sqrt() * speed * 0.55).clamp(0., 1.);
                level *= power;
                blend(0x22edb4, 0xff3a23, power)
            }
        };
        color.map(|v| (v as f32 * level).round() as u8)
    }
}

impl Lighting {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.zones.iter().all(|z| z.brightness <= 100
                && (1..=5).contains(&z.speed)
                && z.color <= 0xffffff
                && z.second.is_none_or(|c| c <= 0xffffff)),
            "无效的灯区参数"
        );
        Ok(())
    }
    pub fn frame(&self, time: f32, click_age: f32, audio: f32) -> [[u8; 3]; 12] {
        std::array::from_fn(|i| self.zones[i].pixel(i, time, click_age, audio))
    }
    pub fn native(&self) -> bool {
        let z = self.zones[0];
        self.zones.iter().all(|zone| *zone == z)
            && matches!(z.effect, Effect::Static | Effect::Spectrum)
            && z.brightness == 100
            && z.speed == 3
    }
    pub fn dynamic(&self) -> bool {
        self.zones.iter().any(|z| z.effect != Effect::Static)
    }
    pub fn uses(&self, effect: Effect) -> bool {
        self.zones.iter().any(|z| z.effect == effect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn random_tide_moves_continuously_and_preserves_the_fixed_pair() {
        let mut zone = Zone {
            effect: Effect::Tide,
            random: true,
            second: Some(0x0000ff),
            ..Default::default()
        };
        let color = |z: &Zone, time| z.pixel(0, time, 0., 0.);
        let half_cycle = 0.5 / (0.10 + 3. * 0.065);
        let boundary = half_cycle / 2.;
        let before = color(&zone, boundary - 0.001);
        let after = color(&zone, boundary + 0.001);
        assert_eq!(before, after);
        assert_ne!(after, color(&zone, boundary + half_cycle));
        zone.random = false;
        assert_eq!(color(&zone, boundary), [0, 0, 255]);
    }

    #[test]
    fn independent_zones() {
        let mut lights = Lighting::default();
        lights.zones[4].effect = Effect::Reactive;
        let a = lights.frame(1., 0., 0.);
        let b = lights.frame(2., 3., 0.);
        assert_eq!(a[4], [53, 214, 160]);
        assert_eq!(b[4], [0; 3]);
        assert_eq!(a[5], b[5]);
        lights.zones[5].brightness = 101;
        assert!(lights.validate().is_err())
    }
}
