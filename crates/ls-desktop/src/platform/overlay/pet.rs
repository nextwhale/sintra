//! 宠物的软件矢量绘制（与 `windows::pet::art` 同一份 96 单位几何）。
//!
//! 形状、先后次序、颜色都照抄 iced canvas 版本，只是把 `Frame::fill/stroke`
//! 换成 tiny-skia 的光栅化调用；这里是**造型配色**，不是界面 token。

use tiny_skia::{Pixmap, Transform};

use crate::windows::pet::{Pose, Skin};

use super::paint::{mul, rotate_about};
use super::paint::gfx::*;

/* ---------- 袋鼠 ---------- */
const SAND: Rgba = (0xdf, 0xa1, 0x69, 0xff);
const SAND_DARK: Rgba = (0xd3, 0x92, 0x5a, 0xff);
const CREAM: Rgba = (0xf7, 0xcc, 0x9d, 0xff);
const MUZZLE: Rgba = (0xff, 0xf5, 0xe8, 0xff);
const INK: Rgba = (0x40, 0x34, 0x2b, 0xff);
const BLUSH: Rgba = (0xf0, 0x8f, 0x8f, 141);
const EAR_PINK: Rgba = (0xf2, 0xa8, 0xa0, 217);
const NOSE: Rgba = (0x5b, 0x46, 0x36, 0xff);
const POUCH: Rgba = (59, 130, 246, 242);
const WHITE_SOFT: Rgba = (255, 255, 255, 230);

/* ---------- 巨鲸 ---------- */
const WHALE_TOP: Rgba = (0x2b, 0x4a, 0x7d, 0xff);
const WHALE_BOTTOM: Rgba = (0x13, 0x24, 0x44, 0xff);
const WHALE_DEEP: Rgba = (0x1a, 0x30, 0x59, 0xff);
const BELLY_TOP: Rgba = (56, 189, 248, 140);
const BELLY_BOTTOM: Rgba = (34, 211, 238, 26);
const CYAN: Rgba = (34, 211, 238, 115);
const BUBBLE: Rgba = (125, 211, 252, 204);
const BUBBLE_SMALL: Rgba = (165, 243, 252, 166);
const NIGHT: Rgba = (0x10, 0x1d, 0x33, 0xff);
const SNOW: Rgba = (0xf8, 0xfb, 0xff, 0xff);

/* ---------- 飞舟 ---------- */
const WOOD_LIGHT: Rgba = (0xd9, 0xa0, 0x6a, 0xff);
const WOOD_DARK: Rgba = (0xa8, 0x6a, 0x3c, 0xff);
const WOOD_LINE: Rgba = (138, 90, 52, 140);
const WOOD_LINE_SOFT: Rgba = (138, 90, 52, 89);
const WOOD_EDGE: Rgba = (0x6b, 0x45, 0x26, 0xff);
const WING: Rgba = (244, 231, 211, 235);
const CLOUD_LIGHT: Rgba = (203, 213, 225, 128);
const CLOUD_DARK: Rgba = (148, 163, 184, 102);
const MAST: Rgba = (0x8a, 0x5a, 0x34, 0xff);
const FLAG: Rgba = (0x3b, 0x82, 0xf6, 0xff);
const STERN: Rgba = (0xb9, 0x7a, 0x4a, 0xff);
const BROW: Rgba = (107, 69, 38, 204);
const PADDLE_FILL: Rgba = (138, 90, 52, 89);
const PADDLE_STICK: Rgba = (0xf4, 0xe7, 0xd3, 0xff);

/* ---------- 未读红点 ---------- */
const BADGE: Rgba = (0xef, 0x44, 0x44, 0xff);
const BADGE_RING: Rgba = (0x16, 0x19, 0x20, 0xff);

pub fn draw(pixmap: &mut Pixmap, skin: Skin, pose: &Pose, base: Transform) {
    // 整体浮动（纵向平移）与倾斜（绕画布中心旋转）
    let root = mul(
        mul(base, Transform::from_translate(0.0, pose.bob)),
        rotate_about(48.0, 48.0, pose.tilt),
    );

    match skin {
        Skin::Kangaroo => kangaroo(pixmap, pose, root),
        Skin::Whale => whale(pixmap, pose, root),
        Skin::Boat => boat(pixmap, pose, root),
    }
}

/* ---------- 袋鼠 ---------- */

fn kangaroo(pixmap: &mut Pixmap, pose: &Pose, root: Transform) {
    // 尾巴：绕根部摆动
    let tail = mul(root, rotate_about(31.0, 66.0, pose.tail));
    fill(
        pixmap,
        &curved(
            (32.0, 70.0),
            &[
                [20.0, 76.0, 10.0, 68.0, 8.0, 57.0],
                [6.0, 48.0, 11.0, 42.0, 17.0, 44.0],
                [23.0, 46.0, 22.0, 55.0, 29.0, 59.0],
            ],
        ),
        SAND,
        tail,
    );

    // 后脚
    fill(pixmap, &oval(36.0, 84.0, 13.0, 6.0), SAND_DARK, root);
    fill(pixmap, &oval(59.0, 84.0, 13.0, 6.0), SAND_DARK, root);

    // 身体
    fill(
        pixmap,
        &curved(
            (48.0, 38.0),
            &[
                [62.0, 38.0, 70.0, 50.0, 70.0, 62.0],
                [70.0, 76.0, 60.0, 82.0, 48.0, 82.0],
                [36.0, 82.0, 26.0, 76.0, 26.0, 62.0],
                [26.0, 50.0, 34.0, 38.0, 48.0, 38.0],
            ],
        ),
        CREAM,
        root,
    );

    // 育袋（品牌蓝）+ 袋口微光
    fill(
        pixmap,
        &curved(
            (47.0, 58.0),
            &[
                [57.0, 58.0, 63.0, 64.0, 63.0, 71.0],
                [63.0, 78.0, 56.0, 80.0, 47.0, 80.0],
                [38.0, 80.0, 33.0, 77.0, 33.0, 71.0],
                [33.0, 64.0, 39.0, 58.0, 47.0, 58.0],
            ],
        ),
        POUCH,
        root,
    );
    fill(pixmap, &oval(48.0, 66.0, 6.0, 4.0), WHITE_SOFT, root);

    // 前臂（圆头粗线 = 4.5 圆角的胶囊）
    stroke(
        pixmap,
        &line((28.5, 56.5), (28.5, 68.5)),
        9.0,
        SAND,
        mul(root, rotate_about(28.0, 62.0, -0.21)),
    );
    stroke(
        pixmap,
        &line((67.5, 56.5), (67.5, 68.5)),
        9.0,
        SAND,
        mul(root, rotate_about(67.0, 62.0, 0.21)),
    );

    // 耳朵
    let left_ear = mul(root, rotate_about(33.0, 17.0, -0.31 + pose.ear));
    fill(pixmap, &oval(33.0, 17.0, 6.5, 12.0), CREAM, left_ear);
    fill(pixmap, &oval(33.0, 18.0, 3.0, 7.0), EAR_PINK, left_ear);

    let right_ear = mul(root, rotate_about(63.0, 17.0, 0.31 - pose.ear));
    fill(pixmap, &oval(63.0, 17.0, 6.5, 12.0), CREAM, right_ear);
    fill(pixmap, &oval(63.0, 18.0, 3.0, 7.0), EAR_PINK, right_ear);

    // 头、口鼻、鼻头
    fill(pixmap, &circle(48.0, 33.0, 17.0), CREAM, root);
    fill(pixmap, &oval(48.0, 40.0, 10.5, 7.0), MUZZLE, root);
    fill(
        pixmap,
        &triangle((48.0, 35.5), (51.6, 39.0), (44.4, 39.0)),
        NOSE,
        root,
    );

    eye(pixmap, 41.0, 31.0, 2.7, pose.blink, root);
    eye(pixmap, 55.0, 31.0, 2.7, pose.blink, root);

    fill(pixmap, &oval(34.0, 39.0, 3.4, 2.2), BLUSH, root);
    fill(pixmap, &oval(62.0, 39.0, 3.4, 2.2), BLUSH, root);

    if pose.blink > 0.6 {
        // 闭眼时补一条弧线，像真的眯起来
        stroke(
            pixmap,
            &curved((38.4, 31.0), &[[39.6, 32.4, 42.4, 32.4, 43.6, 31.0]]),
            1.4,
            INK,
            root,
        );
        stroke(
            pixmap,
            &curved((52.4, 31.0), &[[53.6, 32.4, 56.4, 32.4, 57.6, 31.0]]),
            1.4,
            INK,
            root,
        );
    }
}

/* ---------- 巨鲸 ---------- */

fn whale(pixmap: &mut Pixmap, pose: &Pose, root: Transform) {
    // 尾鳍
    let tail = mul(root, rotate_about(80.0, 50.0, pose.tail));
    fill(
        pixmap,
        &curved(
            (78.0, 50.0),
            &[
                [87.0, 42.0, 94.0, 39.0, 95.0, 44.0],
                [94.0, 51.0, 88.0, 56.0, 81.0, 57.0],
            ],
        ),
        WHALE_DEEP,
        tail,
    );
    fill(
        pixmap,
        &curved(
            (78.0, 50.0),
            &[
                [87.0, 58.0, 94.0, 61.0, 95.0, 56.0],
                [94.0, 49.0, 88.0, 44.0, 81.0, 43.0],
            ],
        ),
        WHALE_DEEP,
        tail,
    );

    // 身体
    fill_gradient(
        pixmap,
        &curved(
            (12.0, 50.0),
            &[
                [12.0, 33.0, 30.0, 23.0, 50.0, 23.0],
                [69.0, 23.0, 81.0, 34.0, 82.0, 45.0],
                [84.0, 58.0, 70.0, 70.0, 47.0, 70.0],
                [26.0, 70.0, 12.0, 64.0, 12.0, 50.0],
            ],
        ),
        ((48.0, 23.0), (48.0, 70.0)),
        (WHALE_TOP, WHALE_BOTTOM),
        root,
    );

    // 背鳍
    fill(
        pixmap,
        &curved(
            (53.0, 24.0),
            &[
                [57.0, 15.0, 63.0, 13.0, 68.0, 16.0],
                [63.0, 20.0, 59.0, 25.0, 57.0, 28.0],
            ],
        ),
        WHALE_DEEP,
        root,
    );

    // 腹部荧光
    fill_gradient(
        pixmap,
        &curved(
            (18.0, 54.0),
            &[
                [24.0, 65.0, 38.0, 70.0, 48.0, 70.0],
                [64.0, 70.0, 77.0, 61.0, 81.0, 47.0],
                [69.0, 58.0, 34.0, 62.0, 18.0, 54.0],
            ],
        ),
        ((48.0, 47.0), (48.0, 70.0)),
        (BELLY_TOP, BELLY_BOTTOM),
        root,
    );

    // 背部高光
    stroke(
        pixmap,
        &curved((16.0, 44.0), &[[22.0, 31.0, 36.0, 24.0, 49.0, 24.0]]),
        1.6,
        CYAN,
        root,
    );

    // 眼睛（半睁）
    let eye = squash(root, 29.0, 43.0, 1.0 - pose.blink * 0.85);
    fill(pixmap, &oval(29.0, 43.0, 6.4, 7.4), SNOW, eye);
    fill(pixmap, &circle(28.4, 44.0, 3.3), NIGHT, eye);
    fill(pixmap, &circle(27.4, 42.9, 1.1), (255, 255, 255, 255), eye);

    // 眉
    stroke(
        pixmap,
        &curved((22.0, 38.4), &[[26.0, 36.6, 32.0, 36.8, 35.6, 39.0]]),
        2.2,
        (16, 29, 51, 217),
        root,
    );

    // 腮
    fill(pixmap, &oval(22.0, 53.0, 4.0, 2.4), CYAN, root);

    // 气泡：随 puff 上浮
    let rise = pose.puff * 10.0;
    fill(pixmap, &circle(44.0, 17.0 - rise, 2.6), BUBBLE, root);
    fill(pixmap, &circle(50.0, 13.0 - rise * 0.7, 1.9), BUBBLE, root);
    fill(pixmap, &circle(40.0, 11.0 - rise * 0.4, 1.4), BUBBLE_SMALL, root);
}

/* ---------- 飞舟 ---------- */

fn boat(pixmap: &mut Pixmap, pose: &Pose, root: Transform) {
    // 云团
    let drift = pose.puff * 9.0;
    fill(
        pixmap,
        &oval(30.0 + drift, 82.0, 14.0, 4.4),
        CLOUD_LIGHT,
        root,
    );
    fill(
        pixmap,
        &oval(62.0 + drift * 0.6, 86.0, 17.0, 4.8),
        CLOUD_DARK,
        root,
    );

    // 双翼
    fill(
        pixmap,
        &curved(
            (34.0, 44.0),
            &[
                [24.0, 34.0, 16.0, 34.0, 12.0, 40.0],
                [18.0, 46.0, 26.0, 50.0, 34.0, 50.0],
            ],
        ),
        WING,
        mul(root, rotate_about(34.0, 47.0, pose.ear)),
    );
    fill(
        pixmap,
        &curved(
            (62.0, 44.0),
            &[
                [72.0, 34.0, 80.0, 34.0, 84.0, 40.0],
                [78.0, 46.0, 70.0, 50.0, 62.0, 50.0],
            ],
        ),
        WING,
        mul(root, rotate_about(62.0, 47.0, -pose.ear)),
    );

    // 桅杆
    stroke(pixmap, &line((48.0, 20.0), (48.0, 50.0)), 2.4, MAST, root);

    // 旗（品牌蓝）
    fill(
        pixmap,
        &triangle((48.0, 21.0), (64.0, 25.0), (48.0, 30.0)),
        FLAG,
        mul(root, rotate_about(48.0, 25.0, pose.flag)),
    );

    // 船体
    fill_gradient(
        pixmap,
        &{
            let mut builder = tiny_skia::PathBuilder::new();
            builder.move_to(10.0, 58.0);
            builder.cubic_to(22.0, 78.0, 74.0, 78.0, 86.0, 58.0);
            builder.line_to(79.0, 50.0);
            builder.cubic_to(62.0, 57.0, 34.0, 57.0, 17.0, 50.0);
            builder.close();
            builder.finish().expect("船体路径必须非空")
        },
        ((48.0, 50.0), (48.0, 78.0)),
        (WOOD_LIGHT, WOOD_DARK),
        root,
    );

    // 木板线
    stroke(
        pixmap,
        &curved((16.0, 52.0), &[[34.0, 59.0, 62.0, 59.0, 80.0, 52.0]]),
        1.6,
        WOOD_LINE,
        root,
    );
    stroke(
        pixmap,
        &curved((20.0, 62.0), &[[34.0, 70.0, 62.0, 70.0, 76.0, 62.0]]),
        1.4,
        WOOD_LINE_SOFT,
        root,
    );

    // 船尾小鳍
    fill(
        pixmap,
        &curved(
            (86.0, 58.0),
            &[
                [93.0, 53.0, 94.0, 45.0, 90.0, 40.0],
                [88.0, 46.0, 85.0, 50.0, 82.0, 52.0],
            ],
        ),
        STERN,
        root,
    );

    // 船头眼睛
    let face = squash(root, 78.0, 54.0, 1.0 - pose.blink * 0.85);
    fill(pixmap, &oval(74.0, 55.0, 4.2, 4.6), SNOW, face);
    fill(pixmap, &oval(82.0, 53.0, 4.2, 4.6), SNOW, face);
    fill(pixmap, &circle(75.0, 55.6, 2.1), NIGHT, face);
    fill(pixmap, &circle(83.0, 53.6, 2.1), NIGHT, face);
    fill(pixmap, &circle(74.3, 54.7, 0.7), (255, 255, 255, 255), face);
    fill(pixmap, &circle(82.3, 52.7, 0.7), (255, 255, 255, 255), face);

    // 眉
    stroke(
        pixmap,
        &curved((66.0, 47.0), &[[70.0, 44.6, 76.0, 44.2, 80.0, 46.0]]),
        1.8,
        BROW,
        root,
    );

    // 桨轮
    paddle(pixmap, 24.0, 64.0, 9.5, 2.4, pose.wheel, root);
    paddle(pixmap, 70.0, 68.0, 7.5, 2.2, pose.wheel * 1.15, root);
}

fn paddle(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    radius: f32,
    width: f32,
    angle: f32,
    root: Transform,
) {
    let transform = mul(root, rotate_about(cx, cy, angle));

    fill(pixmap, &circle(cx, cy, radius), PADDLE_FILL, transform);
    stroke(pixmap, &circle(cx, cy, radius), 2.0, WOOD_EDGE, transform);
    stroke(
        pixmap,
        &line((cx, cy - radius * 0.9), (cx, cy + radius * 0.9)),
        width,
        PADDLE_STICK,
        transform,
    );
    stroke(
        pixmap,
        &line((cx - radius * 0.9, cy), (cx + radius * 0.9, cy)),
        width,
        PADDLE_STICK,
        transform,
    );
}

/* ---------- 绘制工具 ---------- */

fn triangle(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> tiny_skia::Path {
    let mut builder = tiny_skia::PathBuilder::new();
    builder.move_to(a.0, a.1);
    builder.line_to(b.0, b.1);
    builder.line_to(c.0, c.1);
    builder.close();

    builder.finish().expect("三角形路径必须非空")
}

/// 眼睛：深色瞳孔 + 高光，眨眼时纵向压扁
fn eye(pixmap: &mut Pixmap, cx: f32, cy: f32, radius: f32, blink: f32, root: Transform) {
    let transform = squash(root, cx, cy, 1.0 - blink * 0.85);

    fill(pixmap, &circle(cx, cy, radius), INK, transform);
    fill(
        pixmap,
        &circle(cx + radius * 0.33, cy - radius * 0.33, radius * 0.31),
        (255, 255, 255, 255),
        transform,
    );
}

/// 未读红点：右上角，带一圈深色描边把图标与红点分开
pub fn badge(pixmap: &mut Pixmap, base: Transform) {
    fill(pixmap, &circle(78.0, 20.0, 8.0), BADGE_RING, base);
    fill(pixmap, &circle(78.0, 20.0, 6.5), BADGE, base);
}
