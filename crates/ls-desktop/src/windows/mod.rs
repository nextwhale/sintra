//! 窗口注册表与路由：把 `window::Id` 映射到界面里的角色。
//!
//! daemon 形态下每个窗口都是 `window::open` 现场创建的，系统关闭窗口后
//! 必须把 id 从表里抹掉，否则「再点托盘没反应」。

use iced::window;

pub mod panel;
pub mod pet;
pub mod preview;

/// 界面里的窗口角色
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Preview,
    Pet,
    Panel,
}

#[derive(Debug, Default)]
pub struct Registry {
    preview: Option<window::Id>,
    pet: Option<window::Id>,
    panel: Option<window::Id>,
}

impl Registry {
    pub fn route(&self, id: window::Id) -> Option<View> {
        [View::Preview, View::Pet, View::Panel]
            .into_iter()
            .find(|view| self.get(*view) == Some(id))
    }

    pub fn set(&mut self, view: View, id: window::Id) {
        *self.slot(view) = Some(id);
    }

    pub fn get(&self, view: View) -> Option<window::Id> {
        match view {
            View::Preview => self.preview,
            View::Pet => self.pet,
            View::Panel => self.panel,
        }
    }

    pub fn forget(&mut self, id: window::Id) {
        for view in [View::Preview, View::Pet, View::Panel] {
            if self.get(view) == Some(id) {
                *self.slot(view) = None;
            }
        }
    }

    fn slot(&mut self, view: View) -> &mut Option<window::Id> {
        match view {
            View::Preview => &mut self.preview,
            View::Pet => &mut self.pet,
            View::Panel => &mut self.panel,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_known_window() {
        let mut registry = Registry::default();
        let id = window::Id::unique();
        registry.set(View::Pet, id);
        assert_eq!(registry.route(id), Some(View::Pet));
        assert_eq!(registry.get(View::Pet), Some(id));
    }

    #[test]
    fn forgetting_window_clears_slot() {
        let mut registry = Registry::default();
        let id = window::Id::unique();
        registry.set(View::Panel, id);
        registry.forget(id);
        assert_eq!(registry.route(id), None);
        assert_eq!(registry.get(View::Panel), None);
    }

    #[test]
    fn unknown_window_routes_nowhere() {
        let registry = Registry::default();
        assert_eq!(registry.route(window::Id::unique()), None);
    }
}
