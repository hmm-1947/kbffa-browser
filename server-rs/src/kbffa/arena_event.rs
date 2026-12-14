use rand::seq::SliceRandom;
use std::time::{Duration, Instant};

pub(super) const START_DELAY: Duration = Duration::from_secs(5 * 60);
const EVENT_DURATION: Duration = Duration::from_secs(2 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ArenaEvent {
    JumpBoost,
    SplashArrows,
    SpeedBoost,
    SlowFalling,
    HeavySticks,
    RapidDraw,
    SuperLaunchPlates,
}

impl ArenaEvent {
    const ALL: [Self; 7] = [
        Self::JumpBoost,
        Self::SplashArrows,
        Self::SpeedBoost,
        Self::SlowFalling,
        Self::HeavySticks,
        Self::RapidDraw,
        Self::SuperLaunchPlates,
    ];

    pub(super) fn update(active: &mut Option<Self>, now: Instant, start: Instant) {
        if now >= start && now < start + EVENT_DURATION {
            if active.is_none() {
                *active = Self::ALL.choose(&mut rand::thread_rng()).copied();
            }
        } else {
            *active = None;
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::JumpBoost => "Jump Boost",
            Self::SplashArrows => "Splash Arrows",
            Self::SpeedBoost => "Speed Boost",
            Self::SlowFalling => "Slow Falling",
            Self::HeavySticks => "Heavy Sticks",
            Self::RapidDraw => "Rapid Draw",
            Self::SuperLaunchPlates => "Super Launch Plates",
        }
    }

    pub(crate) fn effect(self) -> Option<(&'static str, i32)> {
        match self {
            Self::JumpBoost => Some(("jump_boost", 1)),
            Self::SpeedBoost => Some(("speed", 1)),
            Self::SlowFalling => Some(("slow_falling", 0)),
            _ => None,
        }
    }
}
