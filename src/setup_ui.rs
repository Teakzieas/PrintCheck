//! The setup window. Shown when a copy of the program that is not the installed
//! one is started (for example the downloaded file): install, update, uninstall.

use crate::install::{self, InstallOptions};
use crate::{paths, paths::Settings, theme, winutil};
use anyhow::Result;
use eframe::egui::{self, Color32, RichText, Stroke};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Install,
    Uninstall,
}

enum Phase {
    Choose,
    Working(Action, Receiver<std::result::Result<Vec<String>, String>>),
    Done(Action, Vec<String>),
    Failed(Action, String),
}

struct SetupApp {
    logo: egui::TextureHandle,
    opts: InstallOptions,
    installed: bool,
    confirm_uninstall: bool,
    phase: Phase,
    close_at: Option<Instant>,
    frames: u32,
}

/// Opens the setup window and blocks until it is closed.
pub fn run() -> Result<()> {
    let installed = paths::installed_exe().exists();
    let opts = if installed {
        InstallOptions {
            autostart: winutil::autostart_enabled(),
            pin_folder: true,
            start_menu: winutil::start_menu_shortcut().map(|p| p.exists()).unwrap_or(true),
        }
    } else {
        InstallOptions::default()
    };
    let icon = egui::IconData { rgba: winutil::icon_rgba(64), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PrintCheck Setup")
            .with_inner_size([580.0, 600.0])
            .with_min_inner_size([520.0, 480.0])
            .with_icon(icon)
            .with_active(true),
        ..Default::default()
    };
    eframe::run_native(
        "PrintCheck Setup",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            let rgba = winutil::icon_rgba(128);
            let image = egui::ColorImage::from_rgba_unmultiplied([128, 128], &rgba);
            let logo = cc.egui_ctx.load_texture("printcheck-logo", image, egui::TextureOptions::LINEAR);
            Ok(Box::new(SetupApp { logo, opts, installed, confirm_uninstall: false, phase: Phase::Choose, close_at: None, frames: 0 }))
        }),
    )
    .map_err(|e| anyhow::anyhow!("window error: {e}"))
}

/// The watch folder the install uses (or used), without creating any files.
fn watch_folder() -> PathBuf {
    if paths::settings_file().exists() {
        let w = Settings::load().watch_folder;
        if !paths::old_default_watch_folders().iter().any(|old| paths::same_path(old, &w)) {
            return w;
        }
    }
    paths::default_watch_folder()
}

fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(16.0).strong().color(Color32::from_rgb(6, 24, 22)))
            .fill(theme::ACCENT)
            .rounding(8.0)
            .min_size(egui::vec2(180.0, 40.0)),
    )
}

fn secondary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).size(15.0)).rounding(8.0).min_size(egui::vec2(110.0, 40.0)))
}

fn danger_button(ui: &mut egui::Ui, text: &str, filled: bool) -> egui::Response {
    let b = if filled {
        egui::Button::new(RichText::new(text).size(15.0).strong().color(Color32::WHITE)).fill(theme::RED)
    } else {
        egui::Button::new(RichText::new(text).size(15.0).color(theme::RED)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0_f32, theme::RED.gamma_multiply(0.7)))
    };
    ui.add(b.rounding(8.0).min_size(egui::vec2(110.0, 40.0)))
}

/// A selectable path in monospace, for copying.
fn path_label(ui: &mut egui::Ui, path: &std::path::Path) {
    ui.add(egui::Label::new(RichText::new(path.display().to_string()).monospace().color(theme::TEXT)).selectable(true).wrap());
}

/// "Name: value" result lines, with the name in bold.
fn result_lines(ui: &mut egui::Ui, lines: &[String]) {
    for line in lines {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            match line.split_once(": ") {
                Some((k, v)) => {
                    ui.label(RichText::new(format!("{k}:")).strong());
                    ui.label(RichText::new(v).color(theme::MUTED));
                }
                None => {
                    ui.label(RichText::new(line).color(theme::MUTED));
                }
            }
        });
    }
}

impl SetupApp {
    fn start(&self, ctx: &egui::Context, action: Action) -> Phase {
        let (tx, rx) = channel();
        let opts = self.opts;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = match action {
                Action::Install => install::install_with(&opts),
                Action::Uninstall => install::uninstall_report(),
            };
            let _ = tx.send(r.map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
        Phase::Working(action, rx)
    }

    fn header(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(egui::Image::new(egui::load::SizedTexture::new(self.logo.id(), egui::vec2(76.0, 76.0))));
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.add_space(4.0);
                ui.label(RichText::new("PrintCheck").size(28.0).strong());
                ui.label(RichText::new("Pre-flight checker for sliced Bambu Studio prints").color(theme::MUTED));
                ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).small().color(theme::MUTED));
            });
        });
    }

    fn options(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.opts.autostart, "Start PrintCheck when I log in");
        ui.checkbox(&mut self.opts.pin_folder, "Pin the PrintCheck folder to Quick access");
        ui.checkbox(&mut self.opts.start_menu, "Add to the Start menu");
    }

    fn choose(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> Phase {
        let mut next = Phase::Choose;
        if !self.installed {
            theme::card(ui, "Install", "for this user, no administrator rights needed", |ui| {
                self.options(ui);
                ui.add_space(10.0);
                ui.label(RichText::new("Installs to").small().color(theme::MUTED));
                path_label(ui, &paths::app_home());
                ui.add_space(4.0);
                ui.label(RichText::new("Export sliced files to").small().color(theme::MUTED));
                path_label(ui, &watch_folder());
            });
            ui.horizontal(|ui| {
                if primary_button(ui, "Install").clicked() {
                    next = self.start(ctx, Action::Install);
                }
            });
            return next;
        }

        theme::card(ui, "Installed", "PrintCheck is already set up for this user", |ui| {
            ui.label(RichText::new("Program folder").small().color(theme::MUTED));
            path_label(ui, &paths::app_home());
            ui.add_space(4.0);
            ui.label(RichText::new("Watch folder").small().color(theme::MUTED));
            path_label(ui, &watch_folder());
            ui.add_space(10.0);
            ui.label(RichText::new("Options for reinstalling").small().color(theme::MUTED));
            self.options(ui);
        });
        if self.confirm_uninstall {
            egui::Frame::none()
                .fill(theme::RED.gamma_multiply(0.10))
                .stroke(Stroke::new(1.0_f32, theme::RED.gamma_multiply(0.6)))
                .rounding(12.0)
                .inner_margin(egui::Margin::symmetric(18.0, 14.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Remove PrintCheck?").strong().color(theme::RED));
                    ui.label(
                        RichText::new("This stops PrintCheck and deletes its program folder, settings, saved prints and chats, and anything still in the watch folder.")
                            .color(theme::TEXT),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if danger_button(ui, "Yes, remove PrintCheck", true).clicked() {
                            next = self.start(ctx, Action::Uninstall);
                        }
                        if secondary_button(ui, "Cancel").clicked() {
                            self.confirm_uninstall = false;
                        }
                    });
                });
        } else {
            ui.horizontal(|ui| {
                if primary_button(ui, "Reinstall / update").clicked() {
                    next = self.start(ctx, Action::Install);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if danger_button(ui, "Uninstall", false).clicked() {
                        self.confirm_uninstall = true;
                    }
                });
            });
        }
        next
    }

    fn done(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, action: Action, lines: &[String]) {
        match action {
            Action::Install => {
                ui.label(RichText::new("Installed").size(22.0).strong().color(theme::GREEN));
                ui.label(RichText::new("PrintCheck is running. Look for the teal tick icon in the system tray.").color(theme::MUTED));
                ui.add_space(10.0);
                theme::card(ui, "Export sliced files to", "", |ui| {
                    path_label(ui, &watch_folder());
                    ui.add_space(8.0);
                    result_lines(ui, lines);
                });
                ui.horizontal(|ui| {
                    if primary_button(ui, "Open the PrintCheck folder").clicked() {
                        winutil::open_folder(&watch_folder());
                    }
                    if secondary_button(ui, "Close").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            }
            Action::Uninstall => {
                ui.label(RichText::new("Removed").size(22.0).strong().color(theme::GREEN));
                ui.add_space(10.0);
                theme::card(ui, "What was done", "", |ui| result_lines(ui, lines));
                if self.close_at.is_some() {
                    ui.label(RichText::new("This window closes now so the program file can be deleted.").color(theme::MUTED));
                } else if secondary_button(ui, "Close").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    fn failed(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, action: Action, error: &str) -> bool {
        let title = match action {
            Action::Install => "Install failed",
            Action::Uninstall => "Uninstall failed",
        };
        ui.label(RichText::new(title).size(22.0).strong().color(theme::RED));
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(error).color(theme::RED)).selectable(true).wrap());
        ui.add_space(12.0);
        let mut back = false;
        ui.horizontal(|ui| {
            if secondary_button(ui, "Back").clicked() {
                back = true;
            }
            if secondary_button(ui, "Close").clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
        back
    }
}

impl eframe::App for SetupApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Draw a few frames right after opening: a window that paints only once can stay blank
        // until the first mouse move on some graphics drivers.
        if self.frames < 20 {
            self.frames += 1;
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        // Pick up the result of the background work.
        if let Phase::Working(action, rx) = &self.phase {
            let action = *action;
            let finished = match rx.try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Disconnected) => Some(Err("the work stopped unexpectedly".to_string())),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(r) = finished {
                self.confirm_uninstall = false;
                self.installed = paths::installed_exe().exists();
                self.phase = match r {
                    Ok(lines) => {
                        if action == Action::Uninstall {
                            self.installed = false;
                            // The installed copy cannot be deleted while it shows this window.
                            if paths::running_installed_exe() {
                                self.close_at = Some(Instant::now() + Duration::from_millis(2500));
                            }
                        }
                        Phase::Done(action, lines)
                    }
                    Err(e) => Phase::Failed(action, e),
                };
            }
        }
        if let Some(t) = self.close_at {
            let now = Instant::now();
            if now >= t {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(t - now);
            }
        }

        let frame = egui::Frame::none().fill(theme::PAGE).inner_margin(egui::Margin::symmetric(28.0, 24.0));
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            self.header(ui);
            ui.add_space(18.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let phase = std::mem::replace(&mut self.phase, Phase::Choose);
                self.phase = match phase {
                    Phase::Choose => self.choose(ui, ctx),
                    Phase::Working(action, rx) => {
                        ui.add_space(30.0);
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(22.0).color(theme::ACCENT));
                            ui.add_space(6.0);
                            let text = match action {
                                Action::Install => "Installing...",
                                Action::Uninstall => "Removing...",
                            };
                            ui.label(RichText::new(text).size(18.0));
                        });
                        ui.label(RichText::new("This takes a few seconds.").color(theme::MUTED));
                        Phase::Working(action, rx)
                    }
                    Phase::Done(action, lines) => {
                        self.done(ui, ctx, action, &lines);
                        Phase::Done(action, lines)
                    }
                    Phase::Failed(action, error) => {
                        if self.failed(ui, ctx, action, &error) {
                            Phase::Choose
                        } else {
                            Phase::Failed(action, error)
                        }
                    }
                };
            });
        });
    }
}
