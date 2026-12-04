//! 三款宠物的矢量绘制。
//!
//! 坐标直接沿用 [design/brand-and-pets.html](../../../design/brand-and-pets.html)
//! 的 `viewBox="0 0 96 96"`：把 SVG 的 `d` 逐段翻译成 `Path` 的
//! `move_to / line_to / bezier_curve_to / close`，再用 `Pose` 让各分组单独动。
//!
//! 这里的配色是**造型配色**，不是界面 token（界面色见 `theme.rs`）。

use iced::widget::canvas::{self, path::arc::Elliptical, Frame, Path, Stroke};
use iced::{Color, Point, Radians, Size, Vector};

use super::motion::{Pose, Skin};

/* ---------- 袋鼠 ---------- */
const SAND: Color = Color::from_rgb8(0xdf, 0xa1, 0x69);
const SAND_DARK: Color = Color::from_rgb8(0xd3, 0x92, 0x5a);
const CREAM: Color = Color::from_rgb8(0xf7, 0xcc, 0x9d);
const MUZZLE: Color = Color::from_rgb8(0xff, 0xf5, 0xe8);
const INK: Color = Color::from_rgb8(0x40, 0x34, 0x2b);
const PINK: Color = Color::from_rgb8(0xf2, 0xa8, 0xa0);
const BLUSH: Color = Color::from_rgba8(0xf0, 0x8f, 0x8f, 0.55);

/* ---------- 巨鲸 ---------- */
const WHALE_TOP: Color = Color::from_rgb8(0x2b, 0x4a, 0x7d);
const WHALE_BOTTOM: Color = Color::from_rgb8(0x13, 0x24, 0x44);
const WHALE_DEEP: Color = Color::from_rgb8(0x1a, 0x30, 0x59);
const WHALE_FIN: Color = Color::from_rgb8(0x13, 0x24, 0x44);
const BELLY_TOP: Color = Color::from_rgba8(0x38, 0xbd, 0xf8, 0.55);
const BELLY_BOTTOM: Color = Color::from_rgba8(0x22, 0xd3, 0xee, 0.10);
const CYAN: Color = Color::from_rgba8(0x22, 0xd3, 0xee, 0.45);
const BUBBLE: Color = Color::from_rgba8(0x7d, 0xd3, 0xfc, 0.8);
const BUBBLE_SMALL: Color = Color::from_rgba8(0xa5, 0xf3, 0xfc, 0.65);
const NIGHT: Color = Color::from_rgb8(0x10, 0x1d, 0x33);
const SNOW: Color = Color::from_rgb8(0xf8, 0xfb, 0xff);

/* ---------- 飞舟 ---------- */
const WOOD_LIGHT: Color = Color::from_rgb8(0xd9, 0xa0, 0x6a);
const WOOD_DARK: Color = Color::from_rgb8(0xa8, 0x6a, 0x3c);
const WOOD_LINE: Color = Color::from_rgba8(0x8a, 0x5a, 0x34, 0.55);
const WOOD_LINE_SOFT: Color = Color::from_rgba8(0x8a, 0x5a, 0x34, 0.35);
const WOOD_EDGE: Color = Color::from_rgb8(0x6b, 0x45, 0x26);
const WING: Color = Color::from_rgba8(0xf4, 0xe7, 0xd3, 0.92);
const CLOUD_LIGHT: Color = Color::from_rgba8(0xcb, 0xd5, 0xe1, 0.5);
const CLOUD_DARK: Color = Color::from_rgba8(0x94, 0xa3, 0xb8, 0.4);

/// 未读红点与描边
const BADGE: Color = Color::from_rgb8(0xef, 0x44, 0x44);
const BADGE_RING: Color = Color::from_rgb8(0x16, 0x19, 0x20);

pub fn draw(frame: &mut Frame, skin: Skin, pose: &Pose) {
    // 整体的浮动与倾斜，绕画布中心旋转
    frame.with_save(|frame| {
        frame.translate(Vector::new(48.0, 48.0 + pose.bob));
        frame.rotate(pose.tilt);
        frame.translate(Vector::new(-48.0, -48.0));

        match skin {
            Skin::Kangaroo => kangaroo(frame, pose),
            Skin::Whale => whale(frame, pose),
            Skin::Boat => boat(frame, pose),
        }
    });
}

/* ---------- 袋鼠 ---------- */

fn kangaroo(frame: &mut Frame, pose: &Pose) {
    // 尾巴：绕根部摆动
    rotated(frame, Point::new(31.0, 66.0), pose.tail, |frame| {
        fill(
            frame,
            &Path::new(|b| {
                b.move_to(p(32.0, 70.0));
                b.bezier_curve_to(p(20.0, 76.0), p(10.0, 68.0), p(8.0, 57.0));
                b.bezier_curve_to(p(6.0, 48.0), p(11.0, 42.0), p(17.0, 44.0));
                b.bezier_curve_to(p(23.0, 46.0), p(22.0, 55.0), p(29.0, 59.0));
                b.close();
            }),
            SAND,
        );
    });

    // 后脚
    fill(frame, &ellipse(36.0, 84.0, 13.0, 6.0), SAND_DARK);
    fill(frame, &ellipse(59.0, 84.0, 13.0, 6.0), SAND_DARK);

    // 身体
    fill(
        frame,
        &Path::new(|b| {
            b.move_to(p(48.0, 38.0));
            b.bezier_curve_to(p(62.0, 38.0), p(70.0, 50.0), p(70.0, 62.0));
            b.bezier_curve_to(p(70.0, 76.0), p(60.0, 82.0), p(48.0, 82.0));
            b.bezier_curve_to(p(36.0, 82.0), p(26.0, 76.0), p(26.0, 62.0));
            b.bezier_curve_to(p(26.0, 50.0), p(34.0, 38.0), p(48.0, 38.0));
            b.close();
        }),
        CREAM,
    );

    // 育袋（品牌蓝）+ 袋口微光
    fill(
        frame,
        &Path::new(|b| {
            b.move_to(p(47.0, 58.0));
            b.bezier_curve_to(p(57.0, 58.0), p(63.0, 64.0), p(63.0, 71.0));
            b.bezier_curve_to(p(63.0, 78.0), p(56.0, 80.0), p(47.0, 80.0));
            b.bezier_curve_to(p(38.0, 80.0), p(33.0, 77.0), p(33.0, 71.0));
            b.bezier_curve_to(p(33.0, 64.0), p(39.0, 58.0), p(47.0, 58.0));
            b.close();
        }),
        Color::from_rgba(0.231, 0.510, 0.965, 0.95),
    );
    fill(frame, &ellipse(48.0, 66.0, 6.0, 4.0), Color::from_rgba(1.0, 1.0, 1.0, 0.9));

    // 前臂
    rotated(frame, Point::new(28.0, 62.0), -0.21, |frame| {
        fill(
            frame,
            &Path::rounded_rectangle(p(24.0, 52.0), Size::new(9.0, 21.0), 4.5.into()),
            SAND,
        );
    });
    rotated(frame, Point::new(67.0, 62.0), 0.21, |frame| {
        fill(
            frame,
            &Path::rounded_rectangle(p(63.0, 52.0), Size::new(9.0, 21.0), 4.5.into()),
            SAND,
        );
    });

    // 耳朵（随 pose.ear 抖动）
    rotated(frame, Point::new(33.0, 17.0), -0.31 + pose.ear, |frame| {
        fill(frame, &ellipse(33.0, 17.0, 6.5, 12.0), CREAM);
        fill(
            frame,
            &ellipse(33.0, 18.0, 3.0, 7.0),
            Color::from_rgba(0.949, 0.659, 0.627, 0.85),
        );
    });
    rotated(frame, Point::new(63.0, 17.0), 0.31 - pose.ear, |frame| {
        fill(frame, &ellipse(63.0, 17.0, 6.5, 12.0), CREAM);
        fill(
            frame,
            &ellipse(63.0, 18.0, 3.0, 7.0),
            Color::from_rgba(0.949, 0.659, 0.627, 0.85),
        );
    });

    // 头、口鼻、鼻头
    fill(frame, &Path::circle(p(48.0, 33.0), 17.0), CREAM);
    fill(frame, &ellipse(48.0, 40.0, 10.5, 7.0), MUZZLE);
    fill(
        frame,
        &Path::new(|b| {
            b.move_to(p(48.0, 35.5));
            b.line_to(p(51.6, 39.0));
            b.line_to(p(44.4, 39.0));
            b.close();
        }),
        Color::from_rgb8(0x5b, 0x46, 0x36),
    );

    eye(frame, 41.0, 31.0, 2.7, pose.blink);
    eye(frame, 55.0, 31.0, 2.7, pose.blink);

    fill(frame, &ellipse(34.0, 39.0, 3.4, 2.2), BLUSH);
    fill(frame, &ellipse(62.0, 39.0, 3.4, 2.2), BLUSH);

    if pose_blink_open(pose.blink) {
        // 闭眼时补一条弧线，像真的眯起来
        stroke(
            frame,
            &Path::new(|b| {
                b.move_to(p(38.4, 31.0));
                b.bezier_curve_to(p(39.6, 32.4), p(42.4, 32.4), p(43.6, 31.0));
            }),
            1.4,
            INK,
        );
        stroke(
            frame,
            &Path::new(|b| {
                b.move_to(p(52.4, 31.0));
                b.bezier_curve_to(p(53.6, 32.4), p(56.4, 32.4), p(57.6, 31.0));
            }),
            1.4,
            INK,
        );
    }
}

fn pose_blink_open(blink: f32) -> bool {
    blink > 0.6
}

/* ---------- 巨鲸 ---------- */

fn whale(frame: &mut Frame, pose: &Pose) {
    // 尾鳍
    rotated(frame, Point::new(80.0, 50.0), pose.tail, |frame| {
        fill(
            frame,
            &Path::new(|b| {
                b.move_to(p(78.0, 50.0));
                b.bezier_curve_to(p(87.0, 42.0), p(94.0, 39.0), p(95.0, 44.0));
                b.bezier_curve_to(p(94.0, 51.0), p(88.0, 56.0), p(81.0, 57.0));
                b.close();
            }),
            WHALE_FIN,
        );
        fill(
            frame,
            &Path::new(|b| {
                b.move_to(p(78.0, 50.0));
                b.bezier_curve_to(p(87.0, 58.0), p(94.0, 61.0), p(95.0, 56.0));
                b.bezier_curve_to(p(94.0, 49.0), p(88.0, 44.0), p(81.0, 43.0));
                b.close();
            }),
            WHALE_DEEP,
        );
    });

    // 身体
    let body = Path::new(|b| {
        b.move_to(p(12.0, 50.0));
        b.bezier_curve_to(p(12.0, 33.0), p(30.0, 23.0), p(50.0, 23.0));
        b.bezier_curve_to(p(69.0, 23.0), p(81.0, 34.0), p(82.0, 45.0));
        b.bezier_curve_to(p(84.0, 58.0), p(70.0, 70.0), p(47.0, 70.0));
        b.bezier_curve_to(p(26.0, 70.0), p(12.0, 64.0), p(12.0, 50.0));
        b.close();
    });
    fill(
        frame,
        &body,
        gradient(Point::new(48.0, 23.0), Point::new(48.0, 70.0), WHALE_TOP, WHALE_BOTTOM),
    );

    // 背鳍
    fill(
        frame,
        &Path::new(|b| {
            b.move_to(p(53.0, 24.0));
            b.bezier_curve_to(p(57.0, 15.0), p(63.0, 13.0), p(68.0, 16.0));
            b.bezier_curve_to(p(63.0, 20.0), p(59.0, 25.0), p(57.0, 28.0));
            b.close();
        }),
        WHALE_DEEP,
    );

    // 腹部荧光
    let belly = Path::new(|b| {
        b.move_to(p(18.0, 54.0));
        b.bezier_curve_to(p(24.0, 65.0), p(38.0, 70.0), p(48.0, 70.0));
        b.bezier_curve_to(p(64.0, 70.0), p(77.0, 61.0), p(81.0, 47.0));
        b.bezier_curve_to(p(69.0, 58.0), p(34.0, 62.0), p(18.0, 54.0));
        b.close();
    });
    fill(
        frame,
        &belly,
        gradient(Point::new(48.0, 47.0), Point::new(48.0, 70.0), BELLY_TOP, BELLY_BOTTOM),
    );

    // 背部高光
    stroke(
        frame,
        &Path::new(|b| {
            b.move_to(p(16.0, 44.0));
            b.bezier_curve_to(p(22.0, 31.0), p(36.0, 24.0), p(49.0, 24.0));
        }),
        1.6,
        CYAN,
    );

    // 眼睛（半睁）
    frame.with_save(|frame| {
        frame.translate(Vector::new(29.0, 43.0));
        frame.scale_nonuniform(Vector::new(1.0, 1.0 - pose.blink * 0.85));
        frame.translate(Vector::new(-29.0, -43.0));

        fill(frame, &ellipse(29.0, 43.0, 6.4, 7.4), SNOW);
        fill(frame, &Path::circle(p(28.4, 44.0), 3.3), NIGHT);
        fill(frame, &Path::circle(p(27.4, 42.9), 1.1), Color::WHITE);
    });

    // 眉
    stroke(
        frame,
        &Path::new(|b| {
            b.move_to(p(22.0, 38.4));
            b.bezier_curve_to(p(26.0, 36.6), p(32.0, 36.8), p(35.6, 39.0));
        }),
        2.2,
        Color::from_rgba(0.063, 0.114, 0.2, 0.85),
    );

    // 腮
    fill(frame, &ellipse(22.0, 53.0, 4.0, 2.4), CYAN);

    // 气泡：随 puff 上浮
    let rise = pose.puff * 10.0;
    fill(frame, &Path::circle(p(44.0, 17.0 - rise), 2.6), BUBBLE);
    fill(frame, &Path::circle(p(50.0, 13.0 - rise * 0.7), 1.9), BUBBLE);
    fill(frame, &Path::circle(p(40.0, 11.0 - rise * 0.4), 1.4), BUBBLE_SMALL);
}

/* ---------- 飞舟 ---------- */

fn boat(frame: &mut Frame, pose: &Pose) {
    // 云团
    let drift = pose.puff * 9.0;
    fill(frame, &ellipse(30.0 + drift, 82.0, 14.0, 4.4), CLOUD_LIGHT);
    fill(frame, &ellipse(62.0 + drift * 0.6, 86.0, 17.0, 4.8), CLOUD_DARK);

    // 双翼：随 pose.ear 上下扇动
    rotated(frame, Point::new(34.0, 47.0), pose.ear, |frame| {
        fill(
            frame,
            &Path::new(|b| {
                b.move_to(p(34.0, 44.0));
                b.bezier_curve_to(p(24.0, 34.0), p(16.0, 34.0), p(12.0, 40.0));
                b.bezier_curve_to(p(18.0, 46.0), p(26.0, 50.0), p(34.0, 50.0));
                b.close();
            }),
            WING,
        );
    });
    rotated(frame, Point::new(62.0, 47.0), -pose.ear, |frame| {
        fill(
            frame,
            &Path::new(|b| {
                b.move_to(p(62.0, 44.0));
                b.bezier_curve_to(p(72.0, 34.0), p(80.0, 34.0), p(84.0, 40.0));
                b.bezier_curve_to(p(78.0, 46.0), p(70.0, 50.0), p(62.0, 50.0));
                b.close();
            }),
            WING,
        );
    });

    // 桅杆
    stroke(
        frame,
        &Path::line(p(48.0, 20.0), p(48.0, 50.0)),
        2.4,
        Color::from_rgb8(0x8a, 0x5a, 0x34),
    );

    // 旗（品牌蓝，随 pose.flag 摆）
    rotated(frame, Point::new(48.0, 25.0), pose.flag, |frame| {
        fill(
            frame,
            &Path::new(|b| {
                b.move_to(p(48.0, 21.0));
                b.line_to(p(64.0, 25.0));
                b.line_to(p(48.0, 30.0));
                b.close();
            }),
            Color::from_rgb8(0x3b, 0x82, 0xf6),
        );
    });

    // 船体
    let hull = Path::new(|b| {
        b.move_to(p(10.0, 58.0));
        b.bezier_curve_to(p(22.0, 78.0), p(74.0, 78.0), p(86.0, 58.0));
        b.line_to(p(79.0, 50.0));
        b.bezier_curve_to(p(62.0, 57.0), p(34.0, 57.0), p(17.0, 50.0));
        b.close();
    });
    fill(
        frame,
        &hull,
        gradient(Point::new(48.0, 50.0), Point::new(48.0, 78.0), WOOD_LIGHT, WOOD_DARK),
    );

    // 木板线
    stroke(
        frame,
        &Path::new(|b| {
            b.move_to(p(16.0, 52.0));
            b.bezier_curve_to(p(34.0, 59.0), p(62.0, 59.0), p(80.0, 52.0));
        }),
        1.6,
        WOOD_LINE,
    );
    stroke(
        frame,
        &Path::new(|b| {
            b.move_to(p(20.0, 62.0));
            b.bezier_curve_to(p(34.0, 70.0), p(62.0, 70.0), p(76.0, 62.0));
        }),
        1.4,
        WOOD_LINE_SOFT,
    );

    // 船尾小鳍
    fill(
        frame,
        &Path::new(|b| {
            b.move_to(p(86.0, 58.0));
            b.bezier_curve_to(p(93.0, 53.0), p(94.0, 45.0), p(90.0, 40.0));
            b.bezier_curve_to(p(88.0, 46.0), p(85.0, 50.0), p(82.0, 52.0));
            b.close();
        }),
        Color::from_rgb8(0xb9, 0x7a, 0x4a),
    );

    // 船头眼睛
    frame.with_save(|frame| {
        frame.translate(Vector::new(78.0, 54.0));
        frame.scale_nonuniform(Vector::new(1.0, 1.0 - pose.blink * 0.85));
        frame.translate(Vector::new(-78.0, -54.0));

        fill(frame, &ellipse(74.0, 55.0, 4.2, 4.6), SNOW);
        fill(frame, &ellipse(82.0, 53.0, 4.2, 4.6), SNOW);
        fill(frame, &Path::circle(p(75.0, 55.6), 2.1), NIGHT);
        fill(frame, &Path::circle(p(83.0, 53.6), 2.1), NIGHT);
        fill(frame, &Path::circle(p(74.3, 54.7), 0.7), Color::WHITE);
        fill(frame, &Path::circle(p(82.3, 52.7), 0.7), Color::WHITE);
    });

    // 眉
    stroke(
        frame,
        &Path::new(|b| {
            b.move_to(p(66.0, 47.0));
            b.bezier_curve_to(p(70.0, 44.6), p(76.0, 44.2), p(80.0, 46.0));
        }),
        1.8,
        Color::from_rgba(0.42, 0.271, 0.149, 0.8),
    );

    // 桨轮
    paddle(frame, 24.0, 64.0, 9.5, 2.4, pose.wheel);
    paddle(frame, 70.0, 68.0, 7.5, 2.2, pose.wheel * 1.15);
}

fn paddle(frame: &mut Frame, cx: f32, cy: f32, radius: f32, width: f32, angle: f32) {
    rotated(frame, Point::new(cx, cy), angle, |frame| {
        fill(
            frame,
            &Path::circle(p(cx, cy), radius),
            Color::from_rgba(0.541, 0.353, 0.204, 0.35),
        );
        stroke(frame, &Path::circle(p(cx, cy), radius), 2.0, WOOD_EDGE);
        stroke(
            frame,
            &Path::line(
                p(cx, cy - radius * 0.9),
                p(cx, cy + radius * 0.9),
            ),
            width,
            Color::from_rgb8(0xf4, 0xe7, 0xd3),
        );
        stroke(
            frame,
            &Path::line(
                p(cx - radius * 0.9, cy),
                p(cx + radius * 0.9, cy),
            ),
            width,
            Color::from_rgb8(0xf4, 0xe7, 0xd3),
        );
    });
}

/* ---------- 绘制工具 ---------- */

fn p(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

fn fill(frame: &mut Frame, path: &Path, color: impl Into<canvas::Fill>) {
    frame.fill(path, color.into());
}

fn gradient(
    start: Point,
    end: Point,
    from: Color,
    to: Color,
) -> canvas::Fill {
    canvas::gradient::Linear::new(start, end)
        .add_stop(0.0, from)
        .add_stop(1.0, to)
        .into()
}

fn stroke(frame: &mut Frame, path: &Path, width: f32, color: Color) {
    frame.stroke(
        path,
        Stroke {
            style: canvas::Style::Solid(color),
            width,
            line_cap: canvas::LineCap::Round,
            line_join: canvas::LineJoin::Round,
            ..Stroke::default()
        },
    );
}

fn rotated(frame: &mut Frame, center: Point, angle: f32, f: impl FnOnce(&mut Frame)) {
    frame.with_save(|frame| {
        frame.translate(Vector::new(center.x, center.y));
        frame.rotate(angle);
        frame.translate(Vector::new(-center.x, -center.y));
        f(frame);
    });
}

fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Path {
    Path::new(|b| {
        b.ellipse(Elliptical {
            center: p(cx, cy),
            radii: Vector::new(rx, ry),
            rotation: Radians(0.0),
            start_angle: Radians(0.0),
            end_angle: Radians(std::f32::consts::TAU),
        });
        b.close();
    })
}

/// 眼睛：深色瞳孔 + 高光，眨眼时纵向压扁
fn eye(frame: &mut Frame, cx: f32, cy: f32, radius: f32, blink: f32) {
    frame.with_save(|frame| {
        frame.translate(Vector::new(cx, cy));
        frame.scale_nonuniform(Vector::new(1.0, 1.0 - blink * 0.85));
        frame.translate(Vector::new(-cx, -cy));

        fill(frame, &Path::circle(p(cx, cy), radius), INK);
        fill(
            frame,
            &Path::circle(p(cx + radius * 0.33, cy - radius * 0.33), radius * 0.31),
            Color::WHITE,
        );
    });
}

/// 未读红点：右上角，带一圈深色描边把图标与红点分开
pub fn unread_badge(frame: &mut Frame) {
    fill(frame, &Path::circle(p(78.0, 20.0), 8.0), BADGE_RING);
    fill(frame, &Path::circle(p(78.0, 20.0), 6.5), BADGE);
}
