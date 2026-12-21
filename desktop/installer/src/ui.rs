use std::sync::mpsc::{channel, Receiver};

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Margin, RichText, Stroke, Vec2};
use vylaris_common as common;

use crate::setup::{self, Options};

const ACCENT: Color32 = Color32::from_rgb(0x2f, 0x6f, 0xed);
const INK: Color32 = Color32::from_rgb(0x12, 0x18, 0x26);
const MUTED: Color32 = Color32::from_rgb(0x66, 0x70, 0x85);
const BG: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);
const DANGER: Color32 = Color32::from_rgb(0xd9, 0x2d, 0x20);
const OK: Color32 = Color32::from_rgb(0x07, 0x94, 0x55);

// Boxicons
const I_CHAT: &str = "\u{ed2d}";
const I_CHECK: &str = "\u{ea46}";
const I_ERROR: &str = "\u{eac7}";

enum Step {
    Options,
    Working,
    Done,
    Failed(String),
}

struct Setup {
    uninstall: bool,
    step: Step,
    desktop: bool,
    autostart: bool,
    launch: bool,
    delete_data: bool,
    server: String,
    error: String,
    webview_ok: bool,
    result: Option<Receiver<Result<(), String>>>,
}

pub fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let uninstall = args.iter().any(|a| a == "--uninstall");
    let server_arg = args.iter().find_map(|a| a.strip_prefix("--server=")).unwrap_or("");

    // Unbeaufsichtigte Verteilung: VylarisChat-Setup.exe --silent [--server=https://…]
    if args.iter().any(|a| a == "--silent") {
        let result = if uninstall {
            setup::uninstall(false).map(|_| setup::remove_self_later())
        } else {
            let server = if server_arg.is_empty() {
                String::new()
            } else {
                match common::normalize_server(server_arg) {
                    Ok(s) => s,
                    Err(_) => std::process::exit(2),
                }
            };
            setup::install(&Options { desktop_shortcut: true, autostart: false, server })
        };
        std::process::exit(if result.is_ok() { 0 } else { 1 });
    }

    let app = Setup {
        uninstall,
        step: Step::Options,
        desktop: true,
        autostart: false,
        launch: true,
        delete_data: false,
        server: if server_arg.is_empty() { common::load_server().unwrap_or_default() } else { server_arg.to_string() },
        error: String::new(),
        webview_ok: setup::webview2_installed(),
        result: None,
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([760.0, 480.0])
        .with_resizable(false)
        .with_maximize_button(false);
    if let Ok(img) = image::load_from_memory(include_bytes!("../../assets/app.ico")) {
        let img = img.into_rgba8();
        let (width, height) = img.dimensions();
        viewport = viewport.with_icon(egui::IconData { rgba: img.into_raw(), width, height });
    }
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    let title = if uninstall { "VylarisChat deinstallieren" } else { "VylarisChat Setup" };
    let done = eframe::run_native(
        title,
        options,
        Box::new(|cc| {
            style(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = done {
        use windows::core::HSTRING;
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};
        let text = format!("Die Oberfläche konnte nicht gestartet werden:\n{e}\n\nAlternative: Setup mit --silent ausführen.");
        unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), MB_ICONERROR) };
    }
}

fn style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("boxicons".into(), std::sync::Arc::new(FontData::from_static(include_bytes!("../../assets/boxicons.ttf"))));
    fonts.families.insert(FontFamily::Name("icons".into()), vec!["boxicons".into()]);
    // Segoe UI verwenden, wenn vorhanden.
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts.font_data.insert("segoe".into(), std::sync::Arc::new(FontData::from_owned(bytes)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Light);

    let mut s = (*ctx.style()).clone();
    s.spacing.item_spacing = Vec2::new(8.0, 10.0);
    s.spacing.button_padding = Vec2::new(18.0, 9.0);
    s.spacing.icon_width = 18.0;
    s.animation_time = 0.0;
    s.visuals.override_text_color = Some(INK);
    s.visuals.panel_fill = BG;
    s.visuals.selection.bg_fill = ACCENT.gamma_multiply(0.3);
    s.visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    let w = &mut s.visuals.widgets;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0xcd, 0xd3, 0xdd));
    // Keine Klick-Animation: gedrückt sieht genauso aus wie Hover.
    w.hovered.expansion = 0.0;
    w.active = w.hovered;
    ctx.set_style(s);
}

fn icon(text: &str, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name("icons".into()))).color(color)
}

fn muted(text: &str) -> RichText {
    RichText::new(text).size(13.0).color(MUTED)
}

fn primary(ui: &mut egui::Ui, text: &str, color: Color32) -> bool {
    let button = egui::Button::new(RichText::new(text).size(15.0).color(Color32::WHITE))
        .fill(color)
        .stroke(Stroke::NONE)
        .corner_radius(10)
        .min_size(Vec2::new(150.0, 38.0));
    ui.add(button).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

impl Setup {
    fn start(&mut self, ctx: &egui::Context) {
        let server = if self.uninstall || self.server.trim().is_empty() {
            String::new()
        } else {
            match common::normalize_server(&self.server) {
                Ok(s) => s,
                Err(msg) => {
                    self.error = msg.to_string();
                    return;
                }
            }
        };
        self.error.clear();
        if setup::app_running() {
            self.error = "VylarisChat läuft noch. Bitte zuerst schliessen.".into();
            return;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        let (uninstall, delete_data) = (self.uninstall, self.delete_data);
        let options = Options { desktop_shortcut: self.desktop, autostart: self.autostart, server };
        std::thread::spawn(move || {
            let r = if uninstall { setup::uninstall(delete_data) } else { setup::install(&options) };
            let _ = tx.send(r.map_err(|e| e.to_string()));
            ctx.request_repaint();
        });
        self.result = Some(rx);
        self.step = Step::Working;
    }

    fn brand(&self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        // Farbverlauf der Seitenleiste.
        let top = ACCENT;
        let bottom = Color32::from_rgb(0x17, 0x2f, 0x6b);
        let mut mesh = egui::Mesh::default();
        for (pos, color) in [(rect.left_top(), top), (rect.right_top(), top), (rect.right_bottom(), bottom), (rect.left_bottom(), bottom)] {
            mesh.colored_vertex(pos, color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(egui::Shape::mesh(mesh));
        ui.add_space(48.0);
        ui.vertical_centered(|ui| {
            ui.label(icon(I_CHAT, 72.0, Color32::WHITE));
            ui.label(RichText::new("VylarisChat").size(24.0).color(Color32::WHITE));
            ui.label(RichText::new(format!("Version {}", env!("CHAT_VERSION"))).size(13.0).color(Color32::from_white_alpha(190)));
        });
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
            ui.add_space(18.0);
            ui.label(RichText::new("powered by VylarisChat").size(12.0).color(Color32::from_white_alpha(150)));
        });
    }

    fn content(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let heading = |ui: &mut egui::Ui, t: &str| ui.label(RichText::new(t).size(22.0).color(INK));
        let close = |ctx: &egui::Context| ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        match &self.step {
            Step::Options if self.uninstall => {
                heading(ui, "VylarisChat deinstallieren");
                ui.label(muted("Die App und ihre Verknüpfungen werden von diesem PC entfernt."));
                ui.add_space(12.0);
                ui.checkbox(&mut self.delete_data, "Auch Anmeldung und lokale Daten löschen");
                if self.delete_data {
                    ui.label(RichText::new("Damit wird auch der Verschlüsselungsschlüssel dieses Geräts gelöscht. Zum erneuten Lesen verschlüsselter Nachrichten brauchst du deine Passphrase.").size(13.0).color(DANGER));
                }
            }
            Step::Options => {
                heading(ui, "Installation");
                ui.label(muted("Wird nur für dein Benutzerkonto installiert, ohne Administratorrechte."));
                ui.add_space(10.0);
                ui.label("Serveradresse (optional)");
                ui.add(egui::TextEdit::singleline(&mut self.server).hint_text("chat.meinefirma.ch").desired_width(f32::INFINITY).margin(Margin::symmetric(10, 8)));
                ui.label(muted("Leer lassen, um sie beim ersten Start einzugeben."));
                ui.add_space(6.0);
                ui.checkbox(&mut self.desktop, "Verknüpfung auf dem Desktop erstellen");
                ui.checkbox(&mut self.autostart, "Beim Anmelden an Windows starten");
                if !self.webview_ok {
                    ui.label(RichText::new("Die Microsoft-Edge-WebView2-Laufzeit fehlt. Die App braucht sie zum Starten.").size(13.0).color(DANGER));
                    ui.hyperlink_to(RichText::new("WebView2 bei Microsoft herunterladen").color(ACCENT).underline(), "https://developer.microsoft.com/microsoft-edge/webview2/");
                }
            }
            Step::Working => {
                heading(ui, if self.uninstall { "Wird entfernt" } else { "Wird installiert" });
                ui.spinner();
            }
            Step::Done => {
                ui.label(icon(I_CHECK, 56.0, OK));
                heading(ui, if self.uninstall { "VylarisChat wurde entfernt" } else { "VylarisChat ist installiert" });
                if !self.uninstall {
                    ui.checkbox(&mut self.launch, "VylarisChat jetzt starten");
                }
            }
            Step::Failed(msg) => {
                ui.label(icon(I_ERROR, 56.0, DANGER));
                heading(ui, "Das hat nicht geklappt");
                ui.label(muted(msg));
            }
        }
        if !self.error.is_empty() {
            ui.label(RichText::new(&self.error).color(DANGER));
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Max), |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match self.step {
                    Step::Options => {
                        let (label, color) = if self.uninstall { ("Deinstallieren", DANGER) } else { ("Installieren", ACCENT) };
                        if primary(ui, label, color) {
                            self.start(ctx);
                        }
                        if ui.add(egui::Button::new("Abbrechen").corner_radius(10).min_size(Vec2::new(110.0, 38.0))).clicked() {
                            close(ctx);
                        }
                    }
                    Step::Working => {}
                    Step::Done => {
                        if primary(ui, "Fertigstellen", ACCENT) {
                            if self.uninstall {
                                setup::remove_self_later();
                            } else if self.launch {
                                setup::launch_app();
                            }
                            close(ctx);
                        }
                    }
                    Step::Failed(_) => {
                        if primary(ui, "Zurück", ACCENT) {
                            self.step = Step::Options;
                        }
                        if ui.add(egui::Button::new("Schliessen").corner_radius(10).min_size(Vec2::new(110.0, 38.0))).clicked() {
                            close(ctx);
                        }
                    }
                });
            });
        });
    }
}

impl eframe::App for Setup {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(Ok(r)) = self.result.as_ref().map(|rx| rx.try_recv()) {
            self.result = None;
            self.step = match r {
                Ok(()) => Step::Done,
                Err(e) => Step::Failed(e),
            };
        }
        egui::SidePanel::left("brand").exact_width(240.0).resizable(false).frame(egui::Frame::NONE).show_separator_line(false).show(ctx, |ui| self.brand(ui));
        let frame = egui::Frame::NONE.fill(BG).inner_margin(Margin::symmetric(32, 26));
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| self.content(ui, ctx));
    }
}
