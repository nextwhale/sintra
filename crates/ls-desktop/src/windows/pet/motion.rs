//! 宠物动作：形象、情绪与逐帧姿态计算（纯函数，方便单测）。

use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skin {
    Kangaroo,
    Whale,
    Boat,
}

impl Skin {
    pub const ALL: [Skin; 3] = [Skin::Kangaroo, Skin::Whale, Skin::Boat];

    /// 写进 `settings.json` 的 `pet_skin`
    pub fn key(self) -> &'static str {
        match self {
            Skin::Kangaroo => "kangaroo",
            Skin::Whale => "whale",
            Skin::Boat => "boat",
        }
    }

    pub fn from_key(key: &str) -> Skin {
        match key {
            "whale" => Skin::Whale,
            "boat" => Skin::Boat,
            _ => Skin::Kangaroo,
        }
    }
}

/// 待机 / 拖动 / 刚收到 / 有未读
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Idle,
    Drag,
    Receive,
    Unread,
}

/// 一帧里需要动的所有分块
#[derive(Debug, Clone, Copy)]
pub struct Pose {
    /// 整体纵向偏移，±4
    pub bob: f32,
    /// 整体旋转，弧度
    pub tilt: f32,
    /// 0=睁眼 1=闭眼
    pub blink: f32,
    /// 耳朵（或翅膀）摆动，±0.16 rad
    pub ear: f32,
    /// 尾巴摆动，±0.2 rad
    pub tail: f32,
    /// 桨轮角度，0..2π
    pub wheel: f32,
    /// 旗面摆角，±0.12
    pub flag: f32,
    /// 气泡 / 云团进度，0..1
    pub puff: f32,
}

/// 按形象、情绪与时间算出这一帧的姿态。
pub fn pose(skin: Skin, mood: Mood, t: f32) -> Pose {
    let swing = match mood {
        Mood::Receive => 1.8,
        Mood::Unread => 1.5,
        Mood::Idle | Mood::Drag => 1.0,
    };

    let lift = match skin {
        Skin::Kangaroo => 1.0,
        Skin::Whale => 1.3,
        Skin::Boat => 1.15,
    };

    let bob = (t * 2.6).sin() * 3.0 * swing * lift;

    let tilt = match mood {
        Mood::Drag => -bob * 0.06,
        _ => (t * 1.1).sin() * 0.02,
    };

    let wheel_speed = if mood == Mood::Receive { 14.0 } else { 6.0 };

    Pose {
        bob,
        tilt,
        blink: blink(t),
        ear: (t * 3.1).sin() * 0.16 * swing,
        tail: (t * 2.2).sin() * 0.20 * swing,
        wheel: (t * wheel_speed) % TAU,
        flag: (t * 5.0).sin() * 0.12,
        puff: (t * 0.6) % 1.0,
    }
}

/// 4.4 秒眨眼一次，最后 3% 时间闭眼（带一点斜率，不至于硬切）
fn blink(t: f32) -> f32 {
    const PERIOD: f32 = 4.4;
    const CLOSED: f32 = 0.97;

    let cycle = t % PERIOD;
    let start = PERIOD * CLOSED;

    if cycle < start {
        0.0
    } else {
        ((cycle - start) / (PERIOD - start)).min(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pose_is_deterministic_and_bounded() {
        let first = pose(Skin::Whale, Mood::Idle, 1.234);
        let second = pose(Skin::Whale, Mood::Idle, 1.234);
        assert_eq!(first.bob, second.bob);
        assert!(first.bob.abs() <= 6.0);
        assert!((0.0..TAU).contains(&first.wheel));
        assert!((0.0..=1.0).contains(&first.blink));
    }

    #[test]
    fn skin_keys_roundtrip() {
        for skin in Skin::ALL {
            assert_eq!(Skin::from_key(skin.key()), skin);
        }
        assert_eq!(Skin::from_key("unknown"), Skin::Kangaroo);
    }

    #[test]
    fn blink_blinks_once_per_period() {
        assert_eq!(blink(0.0), 0.0);
        assert_eq!(blink(4.0), 0.0);
        assert!(blink(4.39) > 0.9);
    }
}
