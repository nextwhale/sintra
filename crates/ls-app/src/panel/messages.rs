//! 「消息」tab：所有会话的消息按时间倒序平铺。

use std::rc::Rc;

use ls_core::i18n::tr;
use nsh_core::prelude::*;

use crate::panel::{ago, ellipsize_by};
use crate::state::State;
use crate::theme;

pub fn content(s: &Rc<State>, dark: bool) -> AnyElement {
    let state = s.clone();

    scroll()
        .flex_1()
        .p(px(8.0))
        .child(dynamic(move || list(&state, dark)))
        .into_element()
}

fn list(s: &Rc<State>, dark: bool) -> AnyElement {
    let rows = s.recent_rows();
    let t = tr(s.lang.get());

    if rows.is_empty() {
        return view()
            .w_full()
            .py(px(theme::PAD))
            .child(
                text(t.empty_messages)
                    .text_size(px(theme::FS_SMALL))
                    .text_color(|| theme::muted()),
            )
            .into_element();
    }

    let mut column = view().flex_col().gap(px(6.0)).w_full();

    for row in rows {
        let open_state = s.clone();
        let id = row.id.clone();
        let label = ellipsize_by(&format!("{}:{}", row.name, row.text), 214.0);
        let time = ago(row.at);

        column = column.child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .w_full()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(theme::RADIUS_ITEM))
                .bg(move || theme::surface(dark))
                .border(px(1.0))
                .border_color(move || theme::line(dark))
                .on_press(move || open_state.open_chat(&id))
                .child(
                    text(label)
                        .flex_1()
                        .truncate()
                        .text_size(px(theme::FS_SMALL))
                        .text_color(move || theme::text_color(dark)),
                )
                .child(
                    text(time)
                        .text_size(px(theme::FS_SMALL - 1.0))
                        .text_color(|| theme::muted()),
                ),
        );
    }

    column.into_element()
}
