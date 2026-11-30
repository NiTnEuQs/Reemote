//! Écran de session : affiche l'ordinateur distant et transmet souris et clavier.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Instant;

use anyhow::Result;
use eframe::egui::{
    self, pos2, Align, Color32, ColorImage, Event, Frame, Key, Layout, Margin, PointerButton, Pos2, Rect, RichText,
    TextureHandle, TextureOptions, ViewportCommand,
};

use super::theme;
use crate::client::{self, Update};
use crate::crypto::{Connected, Sender};
use crate::proto::{ClientMsg, KeyRef, Special, MOD_ALT, MOD_CTRL, MOD_META, MOD_SHIFT};

pub struct RemoteSession {
    name: String,
    tx: Sender,
    updates: mpsc::Receiver<Update>,
    alive: Arc<AtomicBool>,
    tex: Option<TextureHandle>,
    size: [usize; 2],
    monitors: Vec<String>,
    active_monitor: usize,
    view: Option<Rect>,
    last_pos: Option<(u32, u32)>,
    buttons: [bool; 3],
    scroll_acc: f32,
    frames: u32,
    fps: u32,
    fps_t: Instant,
    pub lost: bool,
}

impl RemoteSession {
    pub fn start(ctx: &egui::Context, name: String, c: Connected) -> Self {
        let (out, updates) = mpsc::channel();
        let ctx2 = ctx.clone();
        let alive = client::spawn_receiver(c.rx, out, move || ctx2.request_repaint());
        Self {
            name,
            tx: c.tx,
            updates,
            alive,
            tex: None,
            size: [0, 0],
            monitors: Vec::new(),
            active_monitor: 0,
            view: None,
            last_pos: None,
            buttons: [false; 3],
            scroll_acc: 0.0,
            frames: 0,
            fps: 0,
            fps_t: Instant::now(),
            lost: false,
        }
    }

    pub fn close(&mut self) {
        self.tx.shutdown();
    }

    /// Dessine la session. Renvoie `false` quand elle est terminée.
    pub fn ui(&mut self, ctx: &egui::Context) -> bool {
        while let Ok(u) = self.updates.try_recv() {
            match u {
                Update::Resize(w, h) => {
                    self.size = [w, h];
                    let blank = ColorImage::from_rgba_unmultiplied([w, h], &vec![0u8; w * h * 4]);
                    self.tex = Some(ctx.load_texture("ecran-distant", blank, TextureOptions::LINEAR));
                }
                Update::Monitors(names, active) => {
                    self.monitors = names;
                    self.active_monitor = active;
                }
                Update::Rect { x, y, w, h, rgba } => {
                    if let Some(t) = &mut self.tex {
                        t.set_partial([x, y], ColorImage::from_rgba_unmultiplied([w, h], &rgba), TextureOptions::LINEAR);
                    }
                    self.frames += 1;
                }
            }
        }
        if self.fps_t.elapsed().as_secs_f32() >= 1.0 {
            self.fps = self.frames;
            self.frames = 0;
            self.fps_t = Instant::now();
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));

        let mut keep = true;
        let mut switch: Option<u8> = None;
        if !self.alive.load(Ordering::SeqCst) {
            self.lost = true;
            return false;
        }
        let fullscreen = ctx.input(|i| i.viewport().fullscreen).unwrap_or(false);

        egui::TopBottomPanel::top("barre-session")
            .frame(Frame::new().fill(theme::PANEL).inner_margin(Margin::symmetric(14, 8)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    theme::status_dot(ui, theme::SUCCESS, "Connecté");
                    ui.label(RichText::new(&self.name).strong());
                    ui.label(theme::muted(format!("{}×{} · {} img/s", self.size[0], self.size[1], self.fps)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::danger(ui, "Déconnecter").clicked() {
                            keep = false;
                        }
                        if self.monitors.len() > 1 {
                            let mut chosen = None;
                            egui::ComboBox::from_id_salt("ecran-distant")
                                .selected_text(self.monitors.get(self.active_monitor).cloned().unwrap_or_default())
                                .show_ui(ui, |ui| {
                                    for (i, n) in self.monitors.iter().enumerate() {
                                        if ui.selectable_label(i == self.active_monitor, n).clicked() {
                                            chosen = Some(i);
                                        }
                                    }
                                });
                            if let Some(i) = chosen {
                                self.active_monitor = i;
                                switch = Some(i as u8);
                            }
                        }
                        let label = if fullscreen { "Quitter le plein écran" } else { "Plein écran" };
                        if theme::secondary(ui, label).clicked() {
                            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!fullscreen));
                        }
                    });
                });
            });

        egui::CentralPanel::default().frame(Frame::new().fill(Color32::BLACK)).show(ctx, |ui| {
            let avail = ui.available_rect_before_wrap();
            let (Some(tex), [w, h]) = (&self.tex, self.size) else {
                ui.centered_and_justified(|ui| {
                    ui.spinner();
                });
                return;
            };
            let k = (avail.width() / w as f32).min(avail.height() / h as f32);
            let rect = Rect::from_center_size(avail.center(), egui::vec2(w as f32 * k, h as f32 * k));
            ui.painter().image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            self.view = Some(rect);
        });

        if let Some(i) = switch {
            if self.send(ClientMsg::SelectMonitor(i)).is_err() {
                self.lost = true;
                return false;
            }
        }
        if let Some(rect) = self.view {
            if self.forward_input(ctx, rect).is_err() {
                self.lost = true;
                return false;
            }
        }
        keep
    }

    fn send(&mut self, m: ClientMsg) -> Result<()> {
        self.tx.send(&m.encode())
    }

    fn forward_input(&mut self, ctx: &egui::Context, rect: Rect) -> Result<()> {
        let (events, m, scroll, hover) =
            ctx.input(|i| (i.events.clone(), i.modifiers, i.raw_scroll_delta, i.pointer.hover_pos()));
        let [fw, fh] = self.size;
        if fw == 0 || fh == 0 {
            return Ok(());
        }
        let to_remote = |p: Pos2| -> (u32, u32) {
            let x = ((p.x - rect.min.x) / rect.width() * fw as f32).clamp(0.0, (fw - 1) as f32);
            let y = ((p.y - rect.min.y) / rect.height() * fh as f32).clamp(0.0, (fh - 1) as f32);
            (x as u32, y as u32)
        };

        let mods = (m.shift as u8 * MOD_SHIFT)
            | (m.ctrl as u8 * MOD_CTRL)
            | (m.alt as u8 * MOD_ALT)
            | (m.mac_cmd as u8 * MOD_META);
        // Ctrl+Alt sans Cmd = AltGr sous Windows : c'est de la saisie, pas un raccourci.
        let shortcut = m.mac_cmd || (m.ctrl && !m.alt);
        let typed_any = events.iter().any(|e| matches!(e, Event::Text(_)));
        let cmd_mod = if cfg!(target_os = "macos") { MOD_META } else { MOD_CTRL };

        for ev in events {
            match ev {
                Event::PointerMoved(p) if rect.contains(p) => {
                    let pos = to_remote(p);
                    if self.last_pos != Some(pos) {
                        self.last_pos = Some(pos);
                        self.send(ClientMsg::MouseMove { x: pos.0, y: pos.1 })?;
                    }
                }
                Event::PointerButton { pos, button, pressed, .. } => {
                    let idx = match button {
                        PointerButton::Primary => 0,
                        PointerButton::Secondary => 1,
                        PointerButton::Middle => 2,
                        _ => continue,
                    };
                    if pressed && !rect.contains(pos) {
                        continue;
                    }
                    if self.buttons[idx] != pressed {
                        self.buttons[idx] = pressed;
                        self.send(ClientMsg::MouseButton { button: idx as u8, down: pressed })?;
                    }
                }
                Event::Text(t) if !shortcut => self.send(ClientMsg::Text(t))?,
                Event::Copy => self.send(ClientMsg::Combo { mods: cmd_mod, key: KeyRef::Char('c') })?,
                Event::Cut => self.send(ClientMsg::Combo { mods: cmd_mod, key: KeyRef::Char('x') })?,
                Event::Paste(_) => self.send(ClientMsg::Combo { mods: cmd_mod, key: KeyRef::Char('v') })?,
                Event::Key { key, pressed: true, .. } => {
                    if let Some(sp) = special(key) {
                        // Un espace simple arrive déjà comme texte.
                        if sp == Special::Space && !shortcut && !(m.alt && !typed_any) {
                            continue;
                        }
                        self.send(ClientMsg::Combo { mods, key: KeyRef::Special(sp) })?;
                    } else if let Some(c) = letter(key) {
                        if shortcut || (m.alt && !typed_any) {
                            self.send(ClientMsg::Combo { mods, key: KeyRef::Char(c) })?;
                        }
                    }
                }
                _ => {}
            }
        }

        if hover.is_some_and(|p| rect.contains(p)) {
            self.scroll_acc -= scroll.y;
            const STEP: f32 = 40.0;
            while self.scroll_acc >= STEP {
                self.scroll_acc -= STEP;
                self.send(ClientMsg::Scroll { dy: 1 })?;
            }
            while self.scroll_acc <= -STEP {
                self.scroll_acc += STEP;
                self.send(ClientMsg::Scroll { dy: -1 })?;
            }
        }
        Ok(())
    }
}

fn special(k: Key) -> Option<Special> {
    Some(match k {
        Key::Enter => Special::Enter,
        Key::Backspace => Special::Backspace,
        Key::Tab => Special::Tab,
        Key::Escape => Special::Escape,
        Key::Delete => Special::Delete,
        Key::Home => Special::Home,
        Key::End => Special::End,
        Key::PageUp => Special::PageUp,
        Key::PageDown => Special::PageDown,
        Key::ArrowLeft => Special::Left,
        Key::ArrowRight => Special::Right,
        Key::ArrowUp => Special::Up,
        Key::ArrowDown => Special::Down,
        Key::Space => Special::Space,
        Key::F1 => Special::F(1),
        Key::F2 => Special::F(2),
        Key::F3 => Special::F(3),
        Key::F4 => Special::F(4),
        Key::F5 => Special::F(5),
        Key::F6 => Special::F(6),
        Key::F7 => Special::F(7),
        Key::F8 => Special::F(8),
        Key::F9 => Special::F(9),
        Key::F10 => Special::F(10),
        Key::F11 => Special::F(11),
        Key::F12 => Special::F(12),
        _ => return None,
    })
}

fn letter(k: Key) -> Option<char> {
    // Les noms de touches egui sont « A ».. « Z » et « 0 ».. « 9 ».
    let name = k.name();
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphanumeric() => Some(c.to_ascii_lowercase()),
        _ => None,
    }
}
