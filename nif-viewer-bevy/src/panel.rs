//! On-screen panel for the light, camera speed, light box and render pass.

use bevy::feathers::containers::{pane, pane_body, pane_header};
use bevy::feathers::controls::{
    ColorChannel, ColorSwatchValue, FeathersCheckbox, FeathersColorSlider, FeathersColorSwatch,
    FeathersSlider, SliderBaseColor,
};
use bevy::feathers::dark_theme::create_dark_theme;
use bevy::feathers::display::{caption, label};
use bevy::feathers::theme::UiTheme;
use bevy::feathers::FeathersPlugins;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::Checked;
use bevy::ui_widgets::{SliderStep, SliderValue, ValueChange};
use bevy::window::PrimaryWindow;

use crate::light::LightSettings;
use crate::lightbox::Lightbox;
use crate::main_pass::SinglePass;
use crate::navigation::NavigationCamera;
use crate::{save_screenshot, SaveScreenshot};

/// Whether the control panel is shown. The U key toggles it.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelVisible(pub bool);

/// Adds the control panel. Needs [`crate::ViewerPlugin`].
pub struct ControlPanelPlugin {
    pub visible: bool,
}

impl Plugin for ControlPanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FeathersPlugins)
            .insert_resource(UiTheme(create_dark_theme()))
            .insert_resource(PanelVisible(self.visible))
            .add_systems(Startup, panel.spawn())
            .add_systems(Update, (toggle_panel.after(save_screenshot), scale_panel))
            // After all other systems that change the settings.
            .add_systems(
                PostUpdate,
                show_settings.before(bevy::ui::UiSystems::Prepare),
            )
            .add_observer(slider_changed)
            .add_observer(checkbox_changed);
    }
}

/// Root node of the panel.
#[derive(Component, Default, Clone)]
pub(crate) struct ControlPanel;

/// The setting a widget shows and changes.
#[derive(Component, Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Setting {
    /// Relative to the default speed for the model.
    #[default]
    Speed,
    Red,
    Green,
    Blue,
    Intensity,
    Ambient,
    Azimuth,
    Elevation,
    AutoOrbit,
    Lightbox,
    SinglePass,
}

fn panel() -> impl Scene {
    bsn! {
        @pane()
        Node {
            position_type: PositionType::Absolute,
            top: px(8),
            right: px(8),
            width: px(250),
        }
        ControlPanel
        Hovered
        TabGroup
        Children [
            @pane_header()
            Children [ @caption("Controls (U)") ]
            --
            @pane_body()
            Children [
                @slider("Speed", Setting::Speed, 0.1, 5.0, 0.1)
                --
                Node { align_items: AlignItems::Center, column_gap: px(6) }
                Children [
                    @label("Light colour")
                    --
                    @FeathersColorSwatch
                    Node { flex_grow: 1.0 }
                ]
                --
                @FeathersColorSlider { @value: 1.0, @channel: ColorChannel::Red }
                AccessibleLabel("Light red")
                Setting::Red
                --
                @FeathersColorSlider { @value: 1.0, @channel: ColorChannel::Green }
                AccessibleLabel("Light green")
                Setting::Green
                --
                @FeathersColorSlider { @value: 1.0, @channel: ColorChannel::Blue }
                AccessibleLabel("Light blue")
                Setting::Blue
                --
                @slider("Intensity", Setting::Intensity, 0.0, 20.0, 0.1)
                --
                @slider("Ambient", Setting::Ambient, 0.0, 1.0, 0.01)
                --
                @slider("Azimuth", Setting::Azimuth, 0.0, 360.0, 1.0)
                --
                @slider("Elevation", Setting::Elevation, -89.0, 89.0, 1.0)
                --
                @checkbox("Auto-orbit light", Setting::AutoOrbit)
                --
                @checkbox("Light box (B)", Setting::Lightbox)
                --
                @checkbox("Single render pass", Setting::SinglePass)
            ]
        ]
    }
}

fn slider(name: &'static str, setting: Setting, min: f32, max: f32, step: f32) -> impl Scene {
    bsn! {
        Node { align_items: AlignItems::Center, column_gap: px(6) }
        Children [
            Node { width: px(64) }
            Children [ @label(name) ]
            --
            @FeathersSlider { @min: min, @max: max }
            SliderStep(step)
            AccessibleLabel(name)
            setting
        ]
    }
}

fn checkbox(name: &'static str, setting: Setting) -> impl Scene {
    bsn! {
        @FeathersCheckbox { @caption: bsn! { @caption(name) } }
        AccessibleLabel(name)
        setting
    }
}

/// Angles in degrees of the direction towards which the light travels.
fn angles(direction: Vec3) -> (f32, f32) {
    let direction = direction.try_normalize().unwrap_or(Vec3::NEG_Y);
    (
        direction
            .z
            .atan2(direction.x)
            .to_degrees()
            .rem_euclid(360.0),
        (-direction.y).clamp(-1.0, 1.0).asin().to_degrees(),
    )
}

fn direction(azimuth: f32, elevation: f32) -> Vec3 {
    let (azimuth, elevation) = (azimuth.to_radians(), elevation.to_radians());
    Vec3::new(
        elevation.cos() * azimuth.cos(),
        -elevation.sin(),
        elevation.cos() * azimuth.sin(),
    )
}

fn slider_changed(
    change: On<ValueChange<f32>>,
    settings: Query<&Setting>,
    mut light: ResMut<LightSettings>,
    mut camera: Single<&mut NavigationCamera>,
) {
    let Ok(setting) = settings.get(change.source) else {
        return;
    };
    let value = change.value;
    match setting {
        Setting::Speed => {
            let speed = camera.default_speed() * value;
            camera.set_speed(speed);
        }
        Setting::Red => light.colour[0] = value,
        Setting::Green => light.colour[1] = value,
        Setting::Blue => light.colour[2] = value,
        Setting::Intensity => light.intensity = value,
        Setting::Ambient => light.ambient = value,
        Setting::Azimuth => {
            light.direction = direction(value, angles(light.direction).1);
            light.auto_orbit = false;
        }
        Setting::Elevation => {
            light.direction = direction(angles(light.direction).0, value);
            light.auto_orbit = false;
        }
        Setting::AutoOrbit | Setting::Lightbox | Setting::SinglePass => {}
    }
}

fn checkbox_changed(
    change: On<ValueChange<bool>>,
    settings: Query<&Setting>,
    mut light: ResMut<LightSettings>,
    mut lightbox: ResMut<Lightbox>,
    mut single_pass: ResMut<SinglePass>,
) {
    match settings.get(change.source) {
        Ok(Setting::AutoOrbit) => light.auto_orbit = change.value,
        Ok(Setting::Lightbox) => lightbox.0 = change.value,
        Ok(Setting::SinglePass) => single_pass.0 = change.value,
        _ => {}
    }
}

/// Copy the current settings, whoever changed them, to the widgets.
fn show_settings(
    mut commands: Commands,
    light: Res<LightSettings>,
    (lightbox, single_pass): (Res<Lightbox>, Res<SinglePass>),
    camera: Single<&NavigationCamera>,
    widgets: Query<(Entity, &Setting, Option<&SliderValue>, Has<Checked>)>,
    mut colour_sliders: Query<&mut SliderBaseColor>,
    swatches: Query<(Entity, &ColorSwatchValue)>,
) {
    let (azimuth, elevation) = angles(light.direction);
    let [r, g, b] = light.colour;
    for (entity, setting, shown, checked) in &widgets {
        // Feathers shows every decimal of the value, so round it here.
        let value = match setting {
            Setting::Speed => (camera.speed() / camera.default_speed() * 100.0).round() / 100.0,
            Setting::Red => r,
            Setting::Green => g,
            Setting::Blue => b,
            Setting::Intensity => (light.intensity * 10.0).round() / 10.0,
            Setting::Ambient => (light.ambient * 100.0).round() / 100.0,
            Setting::Azimuth => azimuth.round(),
            Setting::Elevation => elevation.round(),
            Setting::AutoOrbit | Setting::Lightbox | Setting::SinglePass => {
                let on = match setting {
                    Setting::AutoOrbit => light.auto_orbit,
                    Setting::Lightbox => lightbox.0,
                    _ => single_pass.0,
                };
                if on && !checked {
                    commands.entity(entity).insert(Checked);
                } else if !on && checked {
                    commands.entity(entity).remove::<Checked>();
                }
                continue;
            }
        };
        if shown.is_some_and(|shown| shown.0 != value) {
            commands.entity(entity).insert(SliderValue(value));
        }
    }

    // The same reading of the values as the web page's colour picker.
    let colour = Color::srgb(r, g, b);
    for mut base in &mut colour_sliders {
        if base.0 != colour {
            base.0 = colour;
        }
    }
    for (entity, shown) in &swatches {
        if shown.0 != colour {
            commands.entity(entity).insert(ColorSwatchValue(colour));
        }
    }
}

fn toggle_panel(
    keys: Res<ButtonInput<KeyCode>>,
    mut saving: MessageReader<SaveScreenshot>,
    mut visible: ResMut<PanelVisible>,
    mut panel: Query<&mut Node, With<ControlPanel>>,
) {
    if keys.just_pressed(KeyCode::KeyU) {
        visible.0 = !visible.0;
    }
    // Keep the panel out of screenshots.
    let display = if visible.0 && saving.read().count() == 0 {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut panel {
        if node.display != display {
            node.display = display;
        }
    }
}

/// Keep the panel readable when the window ignores the display scale.
fn scale_panel(window: Option<Single<&Window, With<PrimaryWindow>>>, mut scale: ResMut<UiScale>) {
    if let Some(window) = window {
        let wanted = window.resolution.base_scale_factor() / window.resolution.scale_factor();
        if scale.0 != wanted {
            scale.0 = wanted;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_and_direction_are_inverse() {
        for (azimuth, elevation) in [(0.0, 0.0), (228.0, 53.0), (300.0, -80.0)] {
            let (a, e) = angles(direction(azimuth, elevation));
            assert!((a - azimuth).abs() < 0.01 && (e - elevation).abs() < 0.01);
        }
    }
}
