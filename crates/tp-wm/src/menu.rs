//! Menus that the compositor draws by itself: the system menu, the window list and the
//! Alt+Tab switcher. They still work when the shell has crashed.

use smithay::backend::renderer::element::memory::MemoryRenderBuffer;
use smithay::utils::{Logical, Point, Rectangle, Size};
use tp_common::config::Minimize;
use tp_common::i18n::tr;
use tp_common::skin::TitleButton;
use tp_draw::{Canvas, TextStyle};

use crate::state::State;
use crate::windows::WinId;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Restore(WinId),
    Move(WinId),
    Resize(WinId),
    Minimize(WinId),
    Maximize(WinId),
    Close(WinId),
    Activate(WinId),
    NextDesktop(WinId),
    WindowList,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub label: String,
    pub shortcut: &'static str,
    pub action: Option<Action>,
    pub separator_before: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    System,
    List,
    /// The Alt+Tab one. Letting go of Alt picks the window.
    Switcher,
}

pub struct Menu {
    pub kind: Kind,
    pub area: Rectangle<i32, Logical>,
    pub items: Vec<Item>,
    pub hover: Option<usize>,
    title: String,
    picture: Option<(f64, MemoryRenderBuffer)>,
}

const ROW: i32 = 20;
const GAP: i32 = 7;
const EDGE: i32 = 3;

impl Menu {
    fn title_height(&self) -> i32 {
        if self.title.is_empty() {
            0
        } else {
            ROW + 2
        }
    }

    /// Where each row starts, counted from the menu's top.
    fn rows(&self) -> impl Iterator<Item = (usize, i32)> + '_ {
        let mut y = EDGE + self.title_height();
        self.items.iter().enumerate().map(move |(index, item)| {
            if item.separator_before {
                y += GAP;
            }
            let row = y;
            y += ROW;
            (index, row)
        })
    }

    fn height(&self) -> i32 {
        let gaps = self
            .items
            .iter()
            .filter(|item| item.separator_before)
            .count() as i32;
        2 * EDGE + self.title_height() + self.items.len() as i32 * ROW + gaps * GAP
    }

    pub fn item_at(&self, point: Point<f64, Logical>) -> Option<usize> {
        let spot = point.to_i32_floor::<i32>() - self.area.loc;
        if spot.x < 0 || spot.x >= self.area.size.w {
            return None;
        }
        self.rows()
            .find(|&(_, y)| (y..y + ROW).contains(&spot.y))
            .map(|(index, _)| index)
    }

    pub fn set_hover(&mut self, hover: Option<usize>) -> bool {
        let hover = hover.filter(|&index| self.items[index].action.is_some());
        let changed = self.hover != hover;
        if changed {
            self.hover = hover;
            self.picture = None;
        }
        changed
    }

    /// Moves the highlight up or down and skips anything that can't be picked.
    pub fn step(&mut self, by: isize) {
        let count = self.items.len() as isize;
        if self.items.iter().all(|item| item.action.is_none()) {
            return;
        }
        let mut index = match self.hover {
            Some(index) => index as isize,
            None if by > 0 => -1,
            None => count,
        };
        loop {
            index = (index + by).rem_euclid(count);
            if self.items[index as usize].action.is_some() {
                break;
            }
        }
        self.set_hover(Some(index as usize));
    }

    pub fn chosen(&self) -> Option<Action> {
        self.items.get(self.hover?)?.action
    }
}

impl State {
    fn text_style(&self) -> TextStyle {
        TextStyle {
            size: self.skin.title_font_size,
            color: self.skin.colors.text,
            bold: false,
            center: false,
        }
    }

    fn open_menu(
        &mut self,
        kind: Kind,
        title: String,
        items: Vec<Item>,
        at: Option<Point<i32, Logical>>,
    ) {
        let style = self.text_style();
        let mut width = 0.0_f32;
        for item in &items {
            let mut needed = self.fonts.width(&item.label, &style);
            if !item.shortcut.is_empty() {
                needed += 24.0 + self.fonts.width(item.shortcut, &style);
            }
            width = width.max(needed);
        }
        let least = if kind == Kind::System { 60.0 } else { 260.0 };
        let mut menu = Menu {
            kind,
            area: Rectangle::default(),
            items,
            hover: None,
            title,
            picture: None,
        };
        let size = Size::from((width.clamp(least, 480.0) as i32 + 40, menu.height()));
        let Some(area) = self.current_screen().map(|screen| screen.area()) else {
            return;
        };
        let mut loc = at.unwrap_or_else(|| {
            area.loc + Point::from(((area.size.w - size.w) / 2, (area.size.h - size.h) / 2))
        });
        loc.x = loc.x.min(area.loc.x + area.size.w - size.w).max(area.loc.x);
        loc.y = loc.y.min(area.loc.y + area.size.h - size.h).max(area.loc.y);
        menu.area = Rectangle::new(loc, size);
        self.menu = Some(menu);
        self.redraw();
    }

    pub fn close_menu(&mut self) {
        if self.menu.take().is_some() {
            self.redraw();
        }
    }

    pub fn open_system_menu(&mut self, id: WinId, at: Point<i32, Logical>) {
        let Some(win) = self.win(id) else { return };
        let changed = win.maximized || win.snapped.is_some() || win.minimized;
        let (can_resize, can_close) = (win.can_resize(), true);
        let item = |label: &str, shortcut, action, enabled: bool, separator_before| Item {
            label: tr(label),
            shortcut,
            action: enabled.then_some(action),
            separator_before,
        };
        let mut items = vec![
            item("Restore", "Alt+F5", Action::Restore(id), changed, false),
            item("Move", "Alt+F7", Action::Move(id), !win.maximized, false),
            item("Size", "Alt+F8", Action::Resize(id), can_resize, false),
            item("Minimize", "Alt+F9", Action::Minimize(id), true, false),
            item(
                "Maximize",
                "Alt+F10",
                Action::Maximize(id),
                !win.maximized,
                false,
            ),
        ];
        if self.config.windows.minimize != Minimize::Hide {
            items.push(item("Hide", "", Action::Minimize(id), true, false));
        }
        if self.config.windows.desktops > 1 {
            items.push(item(
                "Send to next desktop",
                "",
                Action::NextDesktop(id),
                true,
                true,
            ));
        }
        items.push(item("Close", "Alt+F4", Action::Close(id), can_close, true));
        items.push(item(
            "Window list",
            "Ctrl+Esc",
            Action::WindowList,
            true,
            true,
        ));
        self.open_menu(Kind::System, String::new(), items, Some(at));
    }

    pub fn open_window_list(&mut self, at: Option<Point<i32, Logical>>, kind: Kind) {
        let several = self.config.windows.desktops > 1;
        let mut items: Vec<Item> = self
            .listed_windows()
            .map(|win| {
                let mut label = if win.title.is_empty() {
                    win.app_id.clone()
                } else {
                    win.title.clone()
                };
                if win.minimized {
                    label = format!("({label})");
                }
                if several && win.desktop != self.desktop {
                    label = format!("{label}  [{}]", win.desktop + 1);
                }
                Item {
                    label,
                    shortcut: "",
                    action: Some(Action::Activate(win.id)),
                    separator_before: false,
                }
            })
            .collect();
        if items.is_empty() {
            if kind == Kind::Switcher {
                return;
            }
            items.push(Item {
                label: tr("No windows are open"),
                shortcut: "",
                action: None,
                separator_before: false,
            });
        }
        self.open_menu(kind, tr("Window list"), items, at);
        if let Some(menu) = &mut self.menu {
            menu.step(1);
        }
    }

    /// Does whatever the highlighted item says.
    pub fn choose_menu_item(&mut self) {
        let action = self.menu.as_ref().and_then(Menu::chosen);
        self.close_menu();
        if let Some(action) = action {
            self.do_action(action);
        }
    }

    pub fn do_action(&mut self, action: Action) {
        match action {
            Action::Restore(id) => {
                if self.win(id).is_some_and(|win| win.minimized) {
                    self.activate(id);
                } else {
                    self.set_maximized(id, false);
                }
            }
            Action::Move(id) => self.start_keyboard_grab(id, false),
            Action::Resize(id) => self.start_keyboard_grab(id, true),
            Action::Minimize(id) => self.set_minimized(id, true),
            Action::Maximize(id) => self.set_maximized(id, true),
            Action::Close(id) => self.close_window(id),
            Action::Activate(id) => self.activate(id),
            Action::NextDesktop(id) => {
                let next = (self.desktop + 1) % self.config.windows.desktops.max(1);
                self.move_to_desktop(id, next);
            }
            Action::WindowList => self.open_window_list(None, Kind::List),
        }
    }

    pub fn press_title_button(&mut self, id: WinId, button: TitleButton) {
        match button {
            TitleButton::Minimize => self.set_minimized(id, true),
            TitleButton::Maximize => {
                let maximized = self.win(id).is_some_and(|win| win.maximized);
                self.set_maximized(id, !maximized);
            }
            TitleButton::Close => self.close_window(id),
        }
    }

    /// The menu as a picture, ready to put on the screen.
    pub fn menu_picture(
        &mut self,
        scale: f64,
    ) -> Option<(Rectangle<i32, Logical>, MemoryRenderBuffer)> {
        let style = self.text_style();
        let menu = self.menu.as_mut()?;
        if let Some((old_scale, picture)) = &menu.picture {
            if *old_scale == scale {
                return Some((menu.area, picture.clone()));
            }
        }
        let colors = &self.skin.colors;
        let (w, h) = (menu.area.size.w, menu.area.size.h);
        let mut canvas = Canvas::new(w, h, scale);
        let (width, height) = (w as f32, h as f32);
        canvas.raised([0.0, 0.0, width, height], colors);
        if !menu.title.is_empty() {
            canvas.fill(3.0, 3.0, width - 6.0, ROW as f32, colors.active_title);
            let style = TextStyle {
                color: colors.active_title_text,
                bold: true,
                center: true,
                ..style
            };
            let area = [8.0, 3.0, width - 16.0, ROW as f32];
            canvas.text(area, &menu.title, &style, &mut self.fonts);
        }
        for (index, y) in menu.rows() {
            let item = &menu.items[index];
            let y = y as f32;
            if item.separator_before {
                canvas.fill(4.0, y - 4.0, width - 8.0, 1.0, colors.shadow);
                canvas.fill(4.0, y - 3.0, width - 8.0, 1.0, colors.light);
            }
            let color = if menu.hover == Some(index) {
                canvas.fill(3.0, y, width - 6.0, ROW as f32, colors.selection);
                colors.selection_text
            } else if item.action.is_none() {
                colors.disabled_text
            } else {
                colors.text
            };
            let style = TextStyle { color, ..style };
            let area = [16.0, y, width - 28.0, ROW as f32];
            canvas.text(area, &item.label, &style, &mut self.fonts);
            if !item.shortcut.is_empty() {
                let wide = self.fonts.width(item.shortcut, &style);
                let area = [width - 12.0 - wide, y, wide + 4.0, ROW as f32];
                canvas.text(area, item.shortcut, &style, &mut self.fonts);
            }
        }
        let picture = crate::frame::to_buffer(&canvas.into_pixmap());
        menu.picture = Some((scale, picture.clone()));
        Some((menu.area, picture))
    }
}
