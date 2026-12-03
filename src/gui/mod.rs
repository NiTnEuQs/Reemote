//! Fenêtre principale : « Mes ordinateurs » (se connecter) et « Cet ordinateur » (être contrôlé).

pub mod indicator;
mod remote;
pub mod theme;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use eframe::egui::{self, vec2, Align, Align2, Color32, Layout, RichText, ScrollArea, TextEdit, ViewportCommand};

use crate::client::{self, Presence};
use crate::config::{Config, Machine};
use crate::crypto::{self, AuthFailed, Connected, Credential};
use crate::system;
use crate::wol;
use remote::RemoteSession;

pub fn run() -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Reemote")
            .with_inner_size([980.0, 660.0])
            .with_min_inner_size([760.0, 500.0])
            .with_icon(theme::icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Reemote",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(App::new(&cc.egui_ctx)))
        }),
    )
    .map_err(|e| anyhow!("{e}"))
}

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Machines,
    ThisComputer,
}

enum Dialog {
    Edit { index: Option<usize>, name: String, address: String, mac: String, remote_id: String, error: String },
    Password { index: usize, wake: bool, password: String, remember: bool, error: String },
    ConfirmDelete(usize),
    /// Erreur de connexion, affichée jusqu'à ce qu'on la ferme.
    Error { title: String, message: String },
}

struct Connecting {
    index: usize,
    wake: bool,
    remember: bool,
    /// Mot de passe tapé (gardé en mémoire si la connexion échoue avant la vérification).
    password: Option<String>,
    status: Arc<Mutex<String>>,
    cancel: Arc<AtomicBool>,
    result: mpsc::Receiver<Result<Connected>>,
}

struct HostState {
    running: bool,
    peer: Option<String>,
    autostart: bool,
    polled: Instant,
}

struct App {
    cfg: Config,
    page: Page,
    dialog: Option<Dialog>,
    connecting: Option<Connecting>,
    /// Mot de passe déjà tapé pour un ordinateur, réutilisé tant que l'app reste ouverte
    /// (la clé ne peut être mémorisée qu'après une connexion réussie).
    typed: Option<(usize, String, bool)>,
    remote: Option<RemoteSession>,
    toast: Option<(String, bool, Instant)>,
    host: HostState,
    ip: Option<String>,
    mac: Option<String>,
    pw_new: String,
    pw_confirm: String,
    /// Adresses des ordinateurs à surveiller, et leur état (allumé, éteint, occupé).
    watched: Arc<Mutex<Vec<String>>>,
    presence: Arc<Mutex<HashMap<String, Presence>>>,
    /// Nouvelle version disponible sur GitHub : (numéro, page de la release).
    update: Arc<Mutex<Option<(String, String)>>>,
}

/// Sonde les ordinateurs de la liste toutes les 5 secondes, en parallèle.
fn spawn_presence_watcher(ctx: egui::Context, watched: Arc<Mutex<Vec<String>>>, presence: Arc<Mutex<HashMap<String, Presence>>>) {
    thread::spawn(move || loop {
        let targets = watched.lock().unwrap().clone();
        let probes: Vec<_> = targets
            .into_iter()
            .map(|t| thread::spawn(move || (client::probe(&t), t)))
            .collect();
        let results: HashMap<String, Presence> =
            probes.into_iter().filter_map(|h| h.join().ok()).map(|(p, t)| (t, p)).collect();
        let changed = *presence.lock().unwrap() != results;
        if changed {
            *presence.lock().unwrap() = results;
            ctx.request_repaint();
        }
        thread::sleep(Duration::from_secs(5));
    });
}

/// Regarde au démarrage puis toutes les 6 heures si une nouvelle version est publiée.
fn spawn_update_checker(ctx: egui::Context, update: Arc<Mutex<Option<(String, String)>>>) {
    thread::spawn(move || loop {
        if let Some(json) = system::http_get(client::RELEASES_API) {
            let found = client::newer_release(&json, env!("CARGO_PKG_VERSION"));
            if found.is_some() {
                *update.lock().unwrap() = found;
                ctx.request_repaint();
            }
        }
        thread::sleep(Duration::from_secs(6 * 3600));
    });
}

enum Action {
    Connect(usize, bool),
    Wake(usize),
    Edit(usize),
    Delete(usize),
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        let watched = Arc::new(Mutex::new(Vec::new()));
        let presence = Arc::new(Mutex::new(HashMap::new()));
        let update = Arc::new(Mutex::new(None));
        spawn_presence_watcher(ctx.clone(), watched.clone(), presence.clone());
        spawn_update_checker(ctx.clone(), update.clone());
        Self {
            cfg: Config::load(),
            page: Page::Machines,
            dialog: None,
            connecting: None,
            typed: None,
            remote: None,
            toast: None,
            host: HostState {
                running: system::host_running(),
                peer: system::session_peer(),
                autostart: system::autostart_enabled(),
                polled: Instant::now(),
            },
            ip: system::local_ip(),
            mac: system::mac(),
            pw_new: String::new(),
            pw_confirm: String::new(),
            watched,
            presence,
            update,
        }
    }

    fn notify(&mut self, msg: impl Into<String>, error: bool) {
        self.toast = Some((msg.into(), error, Instant::now()));
    }

    fn save(&mut self) {
        if let Err(e) = self.cfg.save() {
            self.notify(format!("Enregistrement impossible : {e:#}"), true);
        }
    }

    // ---------- connexion ----------

    fn start_connect(&mut self, ctx: &egui::Context, index: usize, wake: bool, cred: Credential, remember: bool) {
        let m = &self.cfg.machines[index];
        let target = client::spec(&m.address, &m.remote_id);
        let mac = if wake { wol::parse_mac(&m.mac).ok() } else { None };
        let status = Arc::new(Mutex::new(String::from("Connexion…")));
        let cancel = Arc::new(AtomicBool::new(false));
        let password = match &cred {
            Credential::Password(p) => Some(p.clone()),
            Credential::Stored { .. } => None,
        };
        let (tx, rx) = mpsc::channel();
        {
            let (status, cancel, ctx) = (status.clone(), cancel.clone(), ctx.clone());
            thread::spawn(move || {
                let r = client::connect(&target, mac, cred, &cancel, &status);
                let _ = tx.send(r);
                ctx.request_repaint();
            });
        }
        self.connecting = Some(Connecting { index, wake, remember, password, status, cancel, result: rx });
    }

    fn connect_clicked(&mut self, ctx: &egui::Context, index: usize, wake: bool) {
        match self.cfg.machines[index].saved_key {
            Some((install_salt, key)) => {
                self.start_connect(ctx, index, wake, Credential::Stored { install_salt, key }, true)
            }
            None => {
                if let Some((i, pw, remember)) = self.typed.clone() {
                    if i == index {
                        return self.start_connect(ctx, index, wake, Credential::Password(pw), remember);
                    }
                }
                self.dialog = Some(Dialog::Password {
                    index,
                    wake,
                    password: String::new(),
                    remember: true,
                    error: String::new(),
                })
            }
        }
    }

    fn poll_connecting(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.connecting else { return };
        let res = match c.result.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(150));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => Err(anyhow!("connexion interrompue")),
        };
        let c = self.connecting.take().unwrap();
        if c.cancel.load(Ordering::SeqCst) {
            return;
        }
        match res {
            Ok(conn) => {
                self.typed = None;
                let m = &mut self.cfg.machines[c.index];
                let new_key = c.remember.then_some((conn.install_salt, conn.key));
                if m.saved_key != new_key {
                    m.saved_key = new_key;
                    self.save();
                }
                let name = self.cfg.machines[c.index].name.clone();
                self.remote = Some(RemoteSession::start(ctx, name, conn));
            }
            Err(e) if e.downcast_ref::<AuthFailed>().is_some() => {
                self.typed = None;
                if self.cfg.machines[c.index].saved_key.take().is_some() {
                    self.save();
                }
                self.dialog = Some(Dialog::Password {
                    index: c.index,
                    wake: false,
                    password: String::new(),
                    remember: true,
                    error: "Mot de passe incorrect.".into(),
                });
                let _ = c.wake;
            }
            Err(e) if e.downcast_ref::<crypto::Busy>().is_some() => {
                if let Some(pw) = c.password {
                    self.typed = Some((c.index, pw, c.remember));
                }
                self.notify("Cet ordinateur est déjà contrôlé par quelqu'un d'autre.", true);
            }
            Err(e) => {
                if let Some(pw) = c.password {
                    self.typed = Some((c.index, pw, c.remember));
                }
                let name = self.cfg.machines.get(c.index).map(|m| m.name.clone()).unwrap_or_default();
                self.dialog = Some(Dialog::Error { title: format!("Connexion à « {name} » impossible"), message: format!("{e:#}") });
            }
        }
    }

    // ---------- hôte ----------

    fn poll_host(&mut self, ctx: &egui::Context) {
        if self.host.polled.elapsed() >= Duration::from_secs(1) {
            self.host.running = system::host_running();
            self.host.peer = if self.host.running { system::session_peer() } else { None };
            self.host.polled = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    // ---------- interface ----------

    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("navigation")
            .exact_width(230.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::same(18)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("🖥").size(26.0));
                    ui.label(RichText::new("Reemote").size(20.0).strong());
                });
                ui.add_space(22.0);
                for (page, label) in [(Page::Machines, "🖧   Mes ordinateurs"), (Page::ThisComputer, "⚙   Cet ordinateur")] {
                    let selected = self.page == page;
                    let text = RichText::new(label).size(15.5).color(if selected { Color32::WHITE } else { theme::MUTED });
                    let btn = egui::Button::new(text)
                        .fill(if selected { theme::ACCENT_DARK } else { Color32::TRANSPARENT })
                        .stroke(egui::Stroke::NONE)
                        .min_size(vec2(ui.available_width(), 38.0));
                    if ui.add(btn).clicked() {
                        self.page = page;
                    }
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    let update = self.update.lock().unwrap().clone();
                    ui.horizontal(|ui| {
                        ui.label(theme::muted(format!("Version {}", env!("CARGO_PKG_VERSION").replace('+', "."))).small());
                        if let Some((version, page)) = update {
                            let btn = egui::Button::new(
                                RichText::new(format!("⬇ Mettre à jour ({version})")).color(Color32::WHITE).small(),
                            )
                            .fill(theme::ACCENT)
                            .stroke(egui::Stroke::NONE);
                            if ui
                                .add(btn)
                                .on_hover_text(format!("Télécharger Reemote {version}. Notes de version : {page}"))
                                .clicked()
                            {
                                system::open_url(system::latest_download_url());
                            }
                        }
                    });
                    let (color, text) = match (&self.host.peer, self.host.running) {
                        (Some(_), _) => (theme::WARNING, "Cet ordinateur est contrôlé"),
                        (None, true) => (theme::SUCCESS, "Accès à distance activé"),
                        (None, false) => (theme::MUTED, "Accès à distance désactivé"),
                    };
                    theme::status_dot(ui, color, text);
                });
            });
    }

    fn machines_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.heading("Mes ordinateurs");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::primary(ui, "＋  Ajouter un ordinateur").clicked() {
                    self.dialog = Some(Dialog::Edit {
                        index: None,
                        name: String::new(),
                        address: String::new(),
                        mac: String::new(),
                        remote_id: String::new(),
                        error: String::new(),
                    });
                }
            });
        });
        ui.label(theme::muted("Allumez un ordinateur à distance et prenez-en le contrôle."));
        ui.add_space(8.0);

        if self.cfg.machines.is_empty() {
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(20.0);
                    ui.label(RichText::new("🖥").size(48.0));
                    ui.label(theme::title("Aucun ordinateur pour l'instant"));
                    ui.label(theme::muted(
                        "Installez Reemote sur l'ordinateur à contrôler, activez l'accès à distance\n\
                         dans « Cet ordinateur », puis ajoutez-le ici avec son adresse IP.",
                    ));
                    ui.add_space(20.0);
                });
            });
            return;
        }

        // Ordinateurs à sonder : mis à jour seulement si la liste a changé.
        let addresses: Vec<String> = self.cfg.machines.iter().map(|m| client::spec(&m.address, &m.remote_id)).collect();
        {
            let mut w = self.watched.lock().unwrap();
            if *w != addresses {
                *w = addresses;
            }
        }
        let presence = self.presence.lock().unwrap().clone();
        let mut action = None;
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (i, m) in self.cfg.machines.iter().enumerate() {
                theme::card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let state = presence.get(&client::spec(&m.address, &m.remote_id)).copied();
                        let (color, text) = match state {
                            Some(Presence::Available) => (theme::SUCCESS, "Allumé"),
                            Some(Presence::Busy) => (theme::WARNING, "Allumé · déjà contrôlé"),
                            Some(Presence::Offline) => (theme::MUTED, "Éteint ou injoignable"),
                            None => (theme::MUTED, "Recherche…"),
                        };
                        // Icône colorée : verte si allumé, orange si déjà contrôlé, grise si éteint.
                        ui.add_sized(vec2(44.0, 44.0), egui::Label::new(RichText::new("🖥").size(34.0).color(color)));
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(theme::title(&m.name));
                                theme::status_dot(ui, color, text);
                            });
                            let mut info = if m.address.is_empty() { "À distance".to_string() } else { m.address.clone() };
                            if !m.remote_id.is_empty() && !m.address.is_empty() {
                                info += "   ·   accès à distance";
                            }
                            if !m.mac.is_empty() {
                                info += &format!("   ·   MAC {}", m.mac);
                            }
                            ui.label(theme::muted(info));
                            if m.saved_key.is_some() {
                                ui.label(theme::muted("🔒 Mot de passe mémorisé").small());
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.menu_button(RichText::new("⋯").size(18.0), |ui| {
                                if ui.button("Modifier").clicked() {
                                    action = Some(Action::Edit(i));
                                    ui.close_menu();
                                }
                                if ui.button(RichText::new("Supprimer").color(theme::DANGER)).clicked() {
                                    action = Some(Action::Delete(i));
                                    ui.close_menu();
                                }
                            });
                            let has_mac = !m.mac.is_empty();
                            if theme::primary(ui, "Se connecter").clicked() {
                                action = Some(Action::Connect(i, false));
                            }
                            if has_mac {
                                if theme::secondary(ui, "⚡ Allumer et connecter").clicked() {
                                    action = Some(Action::Connect(i, true));
                                }
                                if theme::secondary(ui, "Allumer").clicked() {
                                    action = Some(Action::Wake(i));
                                }
                            }
                        });
                    });
                });
                ui.add_space(4.0);
            }
        });

        match action {
            Some(Action::Connect(i, wake)) => self.connect_clicked(ctx, i, wake),
            Some(Action::Wake(i)) => {
                let m = &self.cfg.machines[i];
                let r = wol::parse_mac(&m.mac).map_err(anyhow::Error::msg).and_then(|mac| client::wake(&mac, &m.address));
                let name = m.name.clone();
                match r {
                    Ok(()) => self.notify(format!("Signal d'allumage envoyé à « {name} »."), false),
                    Err(e) => self.notify(format!("{e:#}"), true),
                }
            }
            Some(Action::Edit(i)) => {
                let m = &self.cfg.machines[i];
                self.dialog = Some(Dialog::Edit {
                    index: Some(i),
                    name: m.name.clone(),
                    address: m.address.clone(),
                    mac: m.mac.clone(),
                    remote_id: m.remote_id.clone(),
                    error: String::new(),
                });
            }
            Some(Action::Delete(i)) => self.dialog = Some(Dialog::ConfirmDelete(i)),
            None => {}
        }
    }

    fn this_computer_page(&mut self, ui: &mut egui::Ui) {
        ui.heading("Cet ordinateur");
        ui.label(theme::muted("Autorisez la prise de contrôle de cet ordinateur depuis vos autres appareils."));
        ui.add_space(8.0);

        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let has_pw = self.cfg.verifier.is_some();

            // Accès à distance
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(theme::title("Accès à distance"));
                        match (&self.host.peer, self.host.running) {
                            (Some(p), _) => theme::status_dot(ui, theme::WARNING, &format!("Contrôlé en ce moment par {p}")),
                            (None, true) => theme::status_dot(ui, theme::SUCCESS, "Activé — en attente de connexion"),
                            (None, false) if has_pw => theme::status_dot(ui, theme::MUTED, "Désactivé"),
                            (None, false) => theme::status_dot(ui, theme::MUTED, "Définissez d'abord un mot de passe ci-dessous"),
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut on = self.host.running;
                        if theme::toggle(ui, &mut on, has_pw || self.host.running).changed() {
                            if on {
                                match system::spawn_host() {
                                    Ok(()) => self.host.running = true,
                                    Err(e) => self.notify(format!("{e:#}"), true),
                                }
                            } else {
                                system::stop_host();
                                self.host.running = false;
                                self.host.peer = None;
                            }
                            self.host.polled = Instant::now() + Duration::from_millis(500);
                        }
                    });
                });
                ui.add_space(6.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Démarrer avec l'ordinateur").strong());
                        ui.label(theme::muted("Indispensable pour s'y connecter juste après l'avoir allumé à distance."));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut on = self.host.autostart;
                        if theme::toggle(ui, &mut on, true).changed() {
                            match system::set_autostart(on) {
                                Ok(()) => self.host.autostart = on,
                                Err(e) => self.notify(format!("{e:#}"), true),
                            }
                        }
                    });
                });
            });
            ui.add_space(4.0);

            // Informations de connexion
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(theme::title("Pour s'y connecter"));
                ui.label(theme::muted("Sur l'autre ordinateur, ajoutez celui-ci avec ces informations."));
                ui.label(
                    theme::muted("L'identifiant à distance permet de se connecter hors de chez vous. Ne le publiez pas : le mot de passe reste nécessaire.")
                        .small(),
                );
                egui::Grid::new("infos").num_columns(3).spacing(vec2(18.0, 8.0)).show(ui, |ui| {
                    let mut rows = vec![
                        ("Adresse IP", self.ip.clone().unwrap_or_else(|| "inconnue".into())),
                        ("Adresse MAC", self.mac.clone().unwrap_or_else(|| "inconnue".into())),
                        ("Port", self.cfg.port.to_string()),
                    ];
                    // Identifiant pour se connecter hors du réseau local (écrit par l'hôte au démarrage).
                    let remote_id = std::fs::read_to_string(system::tunnel_id_path()).ok().map(|s| s.trim().to_string());
                    if let Some(id) = remote_id.filter(|s| s.len() > 20) {
                        rows.push(("Identifiant à distance", id));
                    }
                    for (label, value) in rows {
                        ui.label(theme::muted(label));
                        let shown = if value.chars().count() > 24 {
                            let head: String = value.chars().take(10).collect();
                            let tail: String = value.chars().rev().take(10).collect::<Vec<_>>().into_iter().rev().collect();
                            format!("{head}…{tail}")
                        } else {
                            value.clone()
                        };
                        ui.label(RichText::new(&shown).monospace().size(15.0));
                        if ui.small_button("Copier").clicked() {
                            ui.ctx().copy_text(value);
                        }
                        ui.end_row();
                    }
                });
            });
            ui.add_space(4.0);

            // Mot de passe
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(theme::title(if has_pw { "Changer le mot de passe" } else { "Définir un mot de passe" }));
                ui.label(theme::muted("Il sera demandé à chaque connexion. 8 caractères minimum."));
                let w = 280.0;
                ui.add(TextEdit::singleline(&mut self.pw_new).password(true).hint_text("Nouveau mot de passe").desired_width(w));
                ui.add(TextEdit::singleline(&mut self.pw_confirm).password(true).hint_text("Confirmation").desired_width(w));
                if theme::primary(ui, "Enregistrer le mot de passe").clicked() {
                    if self.pw_new.chars().count() < 8 {
                        self.notify("Le mot de passe doit faire au moins 8 caractères.", true);
                    } else if self.pw_new != self.pw_confirm {
                        self.notify("Les deux mots de passe ne correspondent pas.", true);
                    } else {
                        match crypto::verifier(&self.pw_new, &self.cfg.install_salt) {
                            Ok(v) => {
                                self.cfg.verifier = Some(v);
                                self.pw_new.clear();
                                self.pw_confirm.clear();
                                self.save();
                                self.notify("Mot de passe enregistré.", false);
                            }
                            Err(e) => self.notify(format!("{e:#}"), true),
                        }
                    }
                }
            });
            ui.add_space(4.0);

            // Qualité
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(theme::title("Qualité de l'image"));
                let mut fps = self.cfg.fps;
                let mut reduced = self.cfg.scale > 1;
                ui.horizontal(|ui| {
                    ui.label("Images par seconde");
                    ui.add(egui::Slider::new(&mut fps, 5..=30));
                });
                ui.checkbox(&mut reduced, "Résolution réduite (connexions lentes, moins de mémoire)");
                let scale = if reduced { 2 } else { 1 };
                if fps != self.cfg.fps || scale != self.cfg.scale {
                    self.cfg.fps = fps;
                    self.cfg.scale = scale;
                    self.save();
                }
                ui.label(theme::muted("S'applique à la prochaine connexion.").small());
            });
            ui.add_space(4.0);

            // Aide
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(theme::title("Allumer cet ordinateur à distance"));
                ui.label(theme::muted(
                    "Activez « Wake on LAN » dans le BIOS et dans les propriétés de la carte réseau (Windows),\n\
                     ou « Réactiver pour l'accès au réseau » (Mac). Un câble Ethernet est fortement conseillé.",
                ));
                #[cfg(target_os = "macos")]
                {
                    ui.add_space(6.0);
                    ui.label(theme::title("Autorisations macOS"));
                    ui.label(theme::muted("Nécessaires pour partager l'écran et recevoir la souris et le clavier."));
                    ui.horizontal(|ui| {
                        if theme::secondary(ui, "Enregistrement de l'écran").clicked() {
                            system::open_privacy_settings("Privacy_ScreenCapture");
                        }
                        if theme::secondary(ui, "Accessibilité").clicked() {
                            system::open_privacy_settings("Privacy_Accessibility");
                        }
                    });
                }
            });
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.dialog.take() else { return };
        let mut keep = true;
        let window = |title: &str| {
            egui::Window::new(RichText::new(title).strong().size(17.0))
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
                .default_width(380.0)
        };
        match &mut d {
            Dialog::Edit { index, name, address, mac, remote_id, error } => {
                let title = if index.is_some() { "Modifier l'ordinateur" } else { "Ajouter un ordinateur" };
                window(title).show(ctx, |ui| {
                    ui.label("Nom");
                    ui.add(TextEdit::singleline(name).hint_text("PC du bureau").desired_width(f32::INFINITY));
                    ui.label("Adresse IP ou nom (réseau local)");
                    ui.add(TextEdit::singleline(address).hint_text("192.168.1.42").desired_width(f32::INFINITY));
                    ui.label("Identifiant à distance (facultatif, pour se connecter hors de chez vous)");
                    ui.add(TextEdit::singleline(remote_id).hint_text("collez l'identifiant affiché sur l'ordinateur").desired_width(f32::INFINITY));
                    ui.label("Adresse MAC (facultatif, pour l'allumer)");
                    ui.add(TextEdit::singleline(mac).hint_text("AA:BB:CC:DD:EE:FF").desired_width(f32::INFINITY));
                    ui.label(theme::muted("Ces informations sont affichées dans « Cet ordinateur » sur la machine à contrôler.").small());
                    if !error.is_empty() {
                        ui.label(RichText::new(error.as_str()).color(theme::DANGER));
                    }
                    ui.horizontal(|ui| {
                        if theme::primary(ui, "Enregistrer").clicked() {
                            if name.trim().is_empty() || (address.trim().is_empty() && remote_id.trim().is_empty()) {
                                *error = "Le nom et l'adresse (ou l'identifiant à distance) sont obligatoires.".into();
                            } else if !mac.trim().is_empty() && wol::parse_mac(mac.trim()).is_err() {
                                *error = "Adresse MAC invalide.".into();
                            } else {
                                let m = Machine {
                                    name: name.trim().into(),
                                    address: address.trim().into(),
                                    mac: mac.trim().to_uppercase(),
                                    remote_id: remote_id.trim().into(),
                                    saved_key: None,
                                };
                                match index {
                                    Some(i) => {
                                        let old = &mut self.cfg.machines[*i];
                                        let same_host = old.address == m.address && old.remote_id == m.remote_id;
                                        let key = if same_host { old.saved_key } else { None };
                                        *old = Machine { saved_key: key, ..m };
                                    }
                                    None => self.cfg.machines.push(m),
                                }
                                self.typed = None;
                                self.save();
                                keep = false;
                            }
                        }
                        if theme::secondary(ui, "Annuler").clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Dialog::Password { index, wake, password, remember, error } => {
                let name = self.cfg.machines[*index].name.clone();
                window(&format!("Connexion à « {name} »")).show(ctx, |ui| {
                    ui.label("Mot de passe de l'ordinateur distant");
                    let resp = ui.add(TextEdit::singleline(password).password(true).desired_width(f32::INFINITY));
                    resp.request_focus();
                    ui.checkbox(remember, "Se souvenir du mot de passe sur cet ordinateur");
                    if !error.is_empty() {
                        ui.label(RichText::new(error.as_str()).color(theme::DANGER));
                    }
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.horizontal(|ui| {
                        if (theme::primary(ui, "Se connecter").clicked() || enter) && !password.is_empty() {
                            let cred = Credential::Password(std::mem::take(password));
                            self.start_connect(ctx, *index, *wake, cred, *remember);
                            keep = false;
                        }
                        if theme::secondary(ui, "Annuler").clicked() {
                            keep = false;
                        }
                    });
                });
            }
            Dialog::Error { .. } => {}
            Dialog::ConfirmDelete(i) => {
                let name = self.cfg.machines[*i].name.clone();
                window("Supprimer l'ordinateur").show(ctx, |ui| {
                    ui.label(format!("Supprimer « {name} » de la liste ?"));
                    ui.horizontal(|ui| {
                        if theme::danger(ui, "Supprimer").clicked() {
                            self.cfg.machines.remove(*i);
                            self.typed = None;
                            self.save();
                            keep = false;
                        }
                        if theme::secondary(ui, "Annuler").clicked() {
                            keep = false;
                        }
                    });
                });
            }
        }
        if let Dialog::Error { title, message } = &d {
            window(title).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(RichText::new(message.as_str()).color(theme::DANGER));
                ui.add_space(4.0);
                ui.label(theme::muted(
                    "Vérifiez que l'accès à distance est activé sur cet ordinateur, que les deux appareils sont \
                     sur le même réseau, et que le pare-feu autorise Reemote.",
                ));
                if theme::primary(ui, "OK").clicked() {
                    keep = false;
                }
            });
        }
        if keep && self.dialog.is_none() {
            self.dialog = Some(d);
        }
    }

    fn connecting_overlay(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.connecting else { return };
        let name = self.cfg.machines.get(c.index).map(|m| m.name.clone()).unwrap_or_default();
        let status = c.status.lock().unwrap().clone();
        let mut cancel = false;
        egui::Window::new(RichText::new(format!("Connexion à « {name} »")).strong().size(17.0))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(status);
                });
                if theme::secondary(ui, "Annuler").clicked() {
                    cancel = true;
                }
            });
        if cancel {
            c.cancel.store(true, Ordering::SeqCst);
            self.connecting = None;
        }
    }

    fn toast_ui(&mut self, ctx: &egui::Context) {
        let Some((msg, error, t)) = &self.toast else { return };
        if t.elapsed() > Duration::from_secs(5) {
            self.toast = None;
            return;
        }
        let color = if *error { theme::DANGER } else { theme::SUCCESS };
        egui::Area::new(egui::Id::new("toast"))
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::CARD_HOVER)
                    .stroke(egui::Stroke::new(1.0, color))
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.label(RichText::new(msg.as_str()).color(theme::TEXT));
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(r) = self.remote.as_mut() {
            if r.ui(ctx) {
                return;
            }
            let lost = r.lost;
            r.close();
            self.remote = None;
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            if lost {
                self.notify("La connexion avec l'ordinateur distant a été perdue.", true);
            } else {
                self.notify("Déconnecté.", false);
            }
        }

        self.poll_connecting(ctx);
        self.poll_host(ctx);
        self.sidebar(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::same(28)))
            .show(ctx, |ui| match self.page {
                Page::Machines => self.machines_page(ui, ctx),
                Page::ThisComputer => self.this_computer_page(ui),
            });
        self.dialogs(ctx);
        self.connecting_overlay(ctx);
        self.toast_ui(ctx);
    }
}
