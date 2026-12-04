//! 桌面宠物窗口：透明、无边框、置顶、不进任务栏。
//!
//! 造型与动画拆在两个子模块里：
//! * `motion`：形象、情绪与逐帧姿态（纯计算）
//! * `art`：三款矢量绘制
//! 本文件只负责窗口设置、canvas 程序与鼠标交互。

mod art;
mod motion;

pub use motion::{Mood, Pose, Skin};
/// Windows 分层窗口也用同一份姿态计算
pub(crate) use motion::pose;

use iced::widget::{canvas, container, mouse_area, Stack};
use iced::{
    window, Alignment, Element, Length, Padding, Point, Rectangle, Size, Theme,
};

use crate::app::Message;
use crate::model::Device;
use crate::theme;
use crate::widgets;

pub const SIZE: f32 = 96.0;
pub const RING_SIZE: f32 = 340.0;
/// 无窗口 alpha 时的圆角半径（宠物与环形窗口共用）
pub const CARD_RADIUS: f32 = 24.0;

/// `transparent = false` 时窗口退化成实心方块（Linux 无合成器）
pub fn settings(position: Option<Point>, transparent: bool) -> window::Settings {
    window::Settings {
        size: Size::new(SIZE, SIZE),
        transparent,
        decorations: false,
        resizable: false,
        level: window::Level::AlwaysOnTop,
        position: position.map(window::Position::Specific).unwrap_or_default(),
        #[cfg(target_os = "windows")]
        platform_specific: window::settings::PlatformSpecific {
            skip_taskbar: true,
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn view<'a>(skin: Skin, mood: Mood, phase: f32, opaque: bool) -> Element<'a, Message> {
    body(skin, mood, phase, Length::Fill, opaque)
}

/// 环形展开后的窗口内容：中心是宠物本体，周围一圈联系人头像。
pub fn ring_view<'a>(
    peers: &'a [Device],
    skin: Skin,
    mood: Mood,
    phase: f32,
    opaque: bool,
) -> Element<'a, Message> {
    let center = RING_SIZE / 2.0;
    let radius = 96.0;
    let count = peers.len().max(1) as f32;

    let mut stack = Stack::new().push(at(
        center - SIZE / 2.0,
        center - SIZE / 2.0,
        body(skin, mood, phase, Length::Fixed(SIZE), opaque),
    ));

    for (index, peer) in peers.iter().enumerate() {
        let angle = -std::f32::consts::FRAC_PI_2
            + index as f32 * std::f32::consts::TAU / count;
        let x = center + radius * angle.cos() - 22.0;
        let y = center + radius * angle.sin() - 22.0;

        let avatar = mouse_area(
            container(widgets::avatar(&peer.name, 44.0, peer.seen_secs < 30))
                .width(Length::Fixed(44.0))
                .height(Length::Fixed(44.0)),
        )
        .on_press(Message::PeerClicked(peer.id.clone()));

        stack = stack.push(at(x, y, avatar));
    }

    let content: Element<'a, Message> = container(stack)
        .width(Length::Fixed(RING_SIZE))
        .height(Length::Fixed(RING_SIZE))
        .into();

    if opaque {
        // 没有窗口 alpha 时整块窗口会发黑，垫一层实心圆角底
        container(content)
            .width(Length::Fixed(RING_SIZE))
            .height(Length::Fixed(RING_SIZE))
            .style(|_| container::Style {
                background: Some(theme::PANEL_SOLID.into()),
                border: iced::Border {
                    color: theme::LINE,
                    width: 1.0,
                    radius: CARD_RADIUS.into(),
                },
                ..container::Style::default()
            })
            .into()
    } else {
        content
    }
}

/// 展开时窗口左上角：把宠物中心平移回画布中心
pub fn expanded_position(center: Point) -> Point {
    Point::new(center.x - RING_SIZE / 2.0, center.y - RING_SIZE / 2.0)
}

fn body<'a>(
    skin: Skin,
    mood: Mood,
    phase: f32,
    size: Length,
    opaque: bool,
) -> Element<'a, Message> {
    let program = PetCanvas {
        skin,
        pose: motion::pose(skin, mood, phase),
        badge: mood == Mood::Unread,
    };

    let face = container(canvas(program).width(Length::Fill).height(Length::Fill))
        .width(size)
        .height(size);

    // 没有窗口 alpha 时透明窗会变黑框，退化成一块圆角实心面板
    let face = if opaque {
        face.style(|_| container::Style {
            background: Some(theme::PANEL_SOLID.into()),
            border: iced::Border {
                color: theme::LINE,
                width: 1.0,
                radius: CARD_RADIUS.into(),
            },
            ..container::Style::default()
        })
    } else {
        face
    };

    mouse_area(face)
        .on_press(Message::PetPress)
        .on_release(Message::PetRelease)
        .on_right_press(Message::PetRightPress)
        .into()
}

/// 把子元素摆到环形画布的 (x, y) 处
fn at<'a>(
    x: f32,
    y: f32,
    child: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(child)
        .width(Length::Fixed(RING_SIZE))
        .height(Length::Fixed(RING_SIZE))
        .align_x(Alignment::Start)
        .align_y(Alignment::Start)
        .padding(Padding {
            top: y,
            right: 0.0,
            bottom: 0.0,
            left: x,
        })
        .into()
}

struct PetCanvas {
    skin: Skin,
    pose: motion::Pose,
    badge: bool,
}

impl canvas::Program<Message> for PetCanvas {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());

        art::draw(&mut frame, self.skin, &self.pose);

        if self.badge {
            art::unread_badge(&mut frame);
        }

        vec![frame.into_geometry()]
    }
}
