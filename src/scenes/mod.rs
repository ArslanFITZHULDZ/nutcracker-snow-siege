//! Scenes: main menu, gameplay (with tutorial and results), animation preview.

pub mod gameplay;
pub mod menu;
pub mod preview;
pub mod result;
pub mod tutorial;

use crate::game::Ctx;

#[derive(Clone, Debug, PartialEq)]
pub enum SceneCmd {
    Menu,
    Play { tutorial: bool },
    Preview,
}

pub enum Scene {
    Menu(menu::MenuScene),
    Gameplay(Box<gameplay::GameplayScene>),
    Preview(preview::PreviewScene),
}

impl Scene {
    /// `system_pause`: tab hidden or phone in portrait.
    pub fn update(&mut self, ctx: &mut Ctx, system_pause: bool) -> Option<SceneCmd> {
        match self {
            Scene::Menu(s) => s.update(ctx),
            Scene::Gameplay(s) => s.update(ctx, system_pause),
            Scene::Preview(s) => s.update(ctx),
        }
    }

    pub fn draw(&mut self, ctx: &mut Ctx) {
        match self {
            Scene::Menu(s) => s.draw(ctx),
            Scene::Gameplay(s) => s.draw(ctx),
            Scene::Preview(s) => s.draw(ctx),
        }
    }
}
