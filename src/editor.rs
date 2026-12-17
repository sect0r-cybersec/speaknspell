//! Retro editor, following the "Speak n Spell plugin UI" design canvas (800 x 520).

use crate::vsm::WordGroup;
use crate::{Shared, SnsParams};
use nih_plug::prelude::*;
use nih_plug_egui::egui::{
    self, emath::TSTransform, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2,
    StrokeKind, UiBuilder,
};
use nih_plug_egui::{create_egui_editor, resizable_window::ResizableWindow, EguiState};
use std::sync::atomic::Ordering;
use std::sync::Arc;

const W: u32 = 800;
const H: u32 = 520;

const BG: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x1f);
const RED: Color32 = Color32::from_rgb(0xc8, 0x30, 0x1e);
const RED_DARK: Color32 = Color32::from_rgb(0x8f, 0x1b, 0x10);
const RED_LIGHT: Color32 = Color32::from_rgb(0xdd, 0x5a, 0x44);
const BLACK: Color32 = Color32::from_rgb(0x17, 0x16, 0x15);
const GRILLE: Color32 = Color32::from_rgb(0x2b, 0x2b, 0x2b);
const GRILLE_HOVER: Color32 = Color32::from_rgb(0x4a, 0x78, 0xe0);
const VFD_BG: Color32 = Color32::from_rgb(0x0a, 0x15, 0x12);
const VFD_ON: Color32 = Color32::from_rgb(0x58, 0xe0, 0xb6);
const VFD_GLOW: Color32 = Color32::from_rgba_premultiplied(0x0e, 0x40, 0x31, 0x40);
const VFD_OFF: Color32 = Color32::from_rgb(0x0b, 0x1c, 0x18);
const BLUE: Color32 = Color32::from_rgb(0x2b, 0x3d, 0x8c);
const BLUE_LIGHT: Color32 = Color32::from_rgb(0x40, 0x54, 0xa8);
const BLUE_DARK: Color32 = Color32::from_rgb(0x1a, 0x27, 0x66);
const YELLOW: Color32 = Color32::from_rgb(0xee, 0xbc, 0x27);
const YELLOW_DARK: Color32 = Color32::from_rgb(0xc3, 0x8f, 0x0a);
const YELLOW_CARD: Color32 = Color32::from_rgb(0xf3, 0xd0, 0x64);
const LOGO: Color32 = Color32::from_rgb(0xf0, 0xc9, 0x4a);
const LABEL: Color32 = Color32::from_rgb(0x7c, 0x2d, 0x12);
const INK: Color32 = Color32::from_rgb(0x1d, 0x1d, 0x1d);

pub fn default_state() -> Arc<EguiState> {
    EguiState::from_size(W, H)
}

/// Sends changed text to be built into a playable phrase.
pub type RenderFn = Arc<dyn Fn(String) + Send + Sync>;

struct EditorState {
    text: String,
    name: &'static str,
    tagline: &'static str,
    render: RenderFn,
    wear: Option<egui::TextureHandle>,
    /// Showing the word-list page instead of the controls.
    words_page: bool,
    /// Alphabetical word groups (tabs on the word page) and the one shown.
    groups: Vec<WordGroup>,
    group: usize,
}

/// Strength of the wear marks on the red and yellow plastic.
const WEAR: f32 = 0.15;
/// Board pixels per texture pixel. Below 1 keeps the marks fine; the texture mirror-repeats.
const WEAR_SCALE: f32 = 0.7;
/// Colour of the wear marks: chipped, faded plastic.
const WEAR_RGB: [u8; 3] = [255, 243, 232];
/// Window size steps for the SIZE button.
const SIZES: [f32; 4] = [0.75, 1.0, 1.25, 1.5];
/// Words per tab on the word page: 8 columns x 6 rows.
const WORDS_PER_GROUP: usize = 48;
/// Wear mask made by tools/make_wear_mask.py from a CC0 OpenClipart texture:
/// u32 LE width, u32 LE height, then one alpha byte per pixel.
const WEAR_MASK: &[u8] = include_bytes!("../assets/wear.bin");

fn wear_image() -> egui::ColorImage {
    let w = u32::from_le_bytes(WEAR_MASK[0..4].try_into().unwrap()) as usize;
    let h = u32::from_le_bytes(WEAR_MASK[4..8].try_into().unwrap()) as usize;
    let mut rgba = Vec::with_capacity(w * h * 4);
    for &a in &WEAR_MASK[8..8 + w * h] {
        rgba.extend_from_slice(&[WEAR_RGB[0], WEAR_RGB[1], WEAR_RGB[2], a]);
    }
    egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba)
}

/// Lay the wear texture over `rect`, anchored to the board so the case and tray line up. The
/// texture mirror-repeats, so its tile edges don't show.
fn wear_overlay(painter: &egui::Painter, rect: Rect, radius: u8, tex: egui::TextureId, tex_size: Vec2) {
    let t = tex_size * WEAR_SCALE;
    let uv = Rect::from_min_max(pos2(rect.min.x / t.x, rect.min.y / t.y), pos2(rect.max.x / t.x, rect.max.y / t.y));
    painter.add(egui::epaint::RectShape::filled(rect, radius, Color32::WHITE.gamma_multiply(WEAR)).with_texture(tex, uv));
}

pub fn create(
    params: Arc<SnsParams>,
    shared: Arc<Shared>,
    name: &'static str,
    tagline: &'static str,
    render: RenderFn,
) -> Option<Box<dyn Editor>> {
    let init_text = params.text.read().map(|t| t.clone()).unwrap_or_default();
    let p = params.clone();
    let egui_state = params.editor_state.clone();
    create_egui_editor(
        params.editor_state.clone(),
        EditorState { text: init_text, name, tagline, render, wear: None, words_page: false, groups: shared.vocab.alpha_groups(WORDS_PER_GROUP), group: 0 },
        move |ctx, state| {
            // Each time the window opens it gets a new egui context, so upload the texture again.
            // (Keeping the old handle left the CLAP editor without its texture after reopening.)
            state.wear = Some(ctx.load_texture("wear", wear_image(), egui::TextureOptions::LINEAR_MIRRORED_REPEAT));
            // Re-sync when the window opens, in case the host restored state meanwhile.
            if let Ok(t) = p.text.read() {
                state.text = t.clone();
            }
        },
        move |ctx, setter, state| {
            // Drag the bottom-right corner to resize. The 800 x 520 layout is drawn on its own
            // layer and scaled to fit, letterboxed to keep the proportions.
            ResizableWindow::new("sns-resize").min_size(vec2(400.0, 260.0)).keep_aspect(vec2(W as f32, H as f32)).show(ctx, &egui_state, |ui| {
                let screen = ui.clip_rect();
                ui.painter().rect_filled(screen, 0, BG);
                let base = Rect::from_min_size(Pos2::ZERO, vec2(W as f32, H as f32));
                let scale = (screen.width() / base.width()).min(screen.height() / base.height()).max(0.1);
                let offset = screen.center().to_vec2() - base.size() * scale / 2.0;
                let area = egui::Area::new(egui::Id::new("sns-content"))
                    .fixed_pos(Pos2::ZERO)
                    .order(egui::Order::Middle)
                    .constrain(false)
                    .show(ui.ctx(), |ui| {
                        ui.set_clip_rect(base);
                        draw(ui, base, setter, state, &params, &shared, &egui_state);
                    });
                ui.ctx().set_transform_layer(area.response.layer_id, TSTransform::new(offset, scale));
                // Resize grip, drawn above the scaled layer so it stays visible.
                let grip = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("grip")));
                let c = screen.max - vec2(4.0, 4.0);
                for w in [4.0, 8.0, 12.0] {
                    grip.line_segment([pos2(c.x - w, c.y), pos2(c.x, c.y - w)], Stroke::new(1.5, Color32::from_gray(0x80)));
                }
            });
            ctx.request_repaint();
        },
    )
}

/// Store the edited text in the plugin state and send it to be built.
fn commit_text(state: &EditorState, params: &SnsParams) {
    if let Ok(mut t) = params.text.write() {
        *t = state.text.clone();
    }
    (state.render)(state.text.clone());
}

fn draw(
    ui: &mut egui::Ui,
    full: Rect,
    setter: &ParamSetter,
    state: &mut EditorState,
    params: &SnsParams,
    shared: &Shared,
    egui_state: &EguiState,
) {
    let painter = ui.painter().clone();
    let wear = state.wear.as_ref().map(|t| (t.id(), t.size_vec2()));
    painter.rect_filled(full, 0, BG);

    // Case
    let case = full.shrink(18.0);
    painter.rect_filled(case, 34, RED_DARK);
    painter.rect_filled(Rect::from_min_max(case.min, pos2(case.max.x, case.max.y - 6.0)), 34, RED);
    painter.rect_stroke(case.shrink(1.0), 33, Stroke::new(2.0, RED_LIGHT.gamma_multiply(0.6)), StrokeKind::Inside);
    let inner = Rect::from_min_max(pos2(case.min.x + 22.0, case.min.y + 18.0), pos2(case.max.x - 22.0, case.max.y - 18.0));
    let footer_h = 44.0;

    // Footer
    let footer = Rect::from_min_max(pos2(inner.min.x + 6.0, inner.max.y - footer_h), pos2(inner.max.x - 6.0, inner.max.y));
    let logo_font = FontId::proportional(36.0);
    let lp = pos2(footer.min.x, footer.center().y);
    painter.text(lp + vec2(3.0, 3.0), Align2::LEFT_CENTER, state.name, logo_font.clone(), Color32::from_rgb(0x6e, 0x14, 0x08));
    for dx in [0.0, 0.7, 1.4] {
        painter.text(lp + vec2(dx, 0.0), Align2::LEFT_CENTER, state.name, logo_font.clone(), LOGO);
    }
    // Wear sits over the red plastic and its printed logo, under the display and panel.
    if let Some((tex, size)) = wear {
        wear_overlay(&painter, case, 34, tex, size);
    }
    // Window size: click cycles 75 / 100 / 125 / 150 %, right-click returns to 100 %.
    let size_btn = Rect::from_min_size(pos2(footer.max.x - 210.0, footer.center().y - 13.0), vec2(80.0, 26.0));
    let size_resp = ui.interact(size_btn, ui.id().with("size"), Sense::click());
    let current = egui_state.size().0 as f32 / W as f32;
    let idx = SIZES.iter().position(|s| (s - current).abs() < 0.01);
    if size_resp.clicked() {
        let next = SIZES[idx.map_or(1, |i| (i + 1) % SIZES.len())];
        egui_state.set_requested_size(((W as f32 * next).round() as u32, (H as f32 * next).round() as u32));
    }
    if size_resp.secondary_clicked() {
        egui_state.set_requested_size((W, H));
    }
    let size_fill = if size_resp.hovered() { RED_LIGHT } else { RED_DARK };
    painter.rect_filled(size_btn, 13, size_fill);
    painter.text(
        size_btn.center(),
        Align2::CENTER_CENTER,
        format!("SIZE {:.0}%", current * 100.0),
        FontId::proportional(12.0),
        Color32::from_rgb(0xf1, 0xcf, 0xc6),
    );
    size_resp.on_hover_text("Window size: click to cycle, right-click for 100%. You can also drag the corner.");

    // Small print stays legible above the wear; the big logo is worn with the plastic.
    let note = Color32::from_rgb(0xf1, 0xcf, 0xc6);
    painter.text(pos2(footer.max.x, footer.center().y - 8.0), Align2::RIGHT_CENTER, "LPC VOICE · TMC0281", FontId::proportional(11.0), note);
    painter.text(
        pos2(footer.max.x, footer.center().y + 8.0),
        Align2::RIGHT_CENTER,
        state.tagline,
        FontId::proportional(11.0),
        note,
    );


    // Display bar
    let bar = Rect::from_min_size(inner.min, vec2(inner.width(), 96.0));
    painter.rect_filled(bar, 14, BLACK);
    // The speaker grille opens the word list (and closes it again). It turns blue on hover.
    let grille = Rect::from_min_size(pos2(bar.min.x + 16.0, bar.center().y - 30.0), vec2(150.0, 60.0));
    let grille_resp = ui.interact(grille.expand(6.0), ui.id().with("grille"), Sense::click());
    let grille_col = if grille_resp.hovered() {
        GRILLE_HOVER
    } else if state.words_page {
        BLUE
    } else {
        GRILLE
    };
    for i in 0..6 {
        let y = grille.min.y + 4.0 + i as f32 * 10.5;
        painter.rect_filled(Rect::from_min_size(pos2(grille.min.x, y), vec2(grille.width(), 4.0)), 2, grille_col);
    }
    if grille_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if grille_resp.clicked() {
        state.words_page = !state.words_page;
    }
    grille_resp.on_hover_text(if state.words_page { "Back to the controls" } else { "Words in the ROM" });
    let led_x = bar.max.x - 43.0;
    let vfd = Rect::from_min_max(pos2(grille.max.x + 16.0, bar.center().y - 32.0), pos2(led_x - 27.0, bar.center().y + 32.0));
    painter.rect_filled(vfd, 6, VFD_BG);
    painter.rect_stroke(vfd, 6, Stroke::new(2.0, Color32::BLACK), StrokeKind::Inside);
    let cells = crate::speech::DISPLAY_LEN;
    let cell_w = (vfd.width() - 20.0) / cells as f32;
    for i in 0..cells {
        let c = shared.display[i].load(Ordering::Relaxed);
        let r = Rect::from_min_size(pos2(vfd.min.x + 10.0 + i as f32 * cell_w, vfd.min.y + 10.0), vec2(cell_w, vfd.height() - 20.0));
        draw_segment_char(&painter, r.shrink2(vec2(cell_w * 0.18, 0.0)), c, BURN[i % BURN.len()]);
    }
    let speaking = shared.speaking.load(Ordering::Relaxed);
    let led = pos2(led_x, bar.center().y - 8.0);
    if speaking {
        painter.circle_filled(led, 12.0, Color32::from_rgba_premultiplied(0x60, 0x12, 0x0c, 0x60));
    }
    painter.circle_filled(led, 7.0, if speaking { Color32::from_rgb(0xff, 0x4d, 0x3d) } else { Color32::from_rgb(0x4a, 0x14, 0x10) });
    painter.text(pos2(led_x, bar.center().y + 14.0), Align2::CENTER_CENTER, "MIDI", FontId::proportional(11.0), Color32::from_gray(0xbd));

    // Blue panel and yellow tray
    let panel = Rect::from_min_max(pos2(inner.min.x, bar.max.y + 14.0), pos2(inner.max.x, inner.max.y - footer_h - 14.0));
    painter.rect_filled(panel, 22, BLUE);
    painter.rect_stroke(panel, 22, Stroke::new(3.0, BLUE_LIGHT), StrokeKind::Inside);
    let tray = panel.shrink(12.0);
    painter.rect_filled(tray, 14, YELLOW_DARK);
    painter.rect_filled(Rect::from_min_max(tray.min, pos2(tray.max.x, tray.max.y - 4.0)), 14, YELLOW);
    if let Some((tex, size)) = wear {
        wear_overlay(&painter, tray, 14, tex, size);
    }
    let content = Rect::from_min_max(pos2(tray.min.x + 18.0, tray.min.y + 14.0), pos2(tray.max.x - 18.0, tray.max.y - 14.0));
    if state.words_page {
        draw_word_page(ui, &painter, content, state, params, shared);
        return;
    }

    // Row 1: phrase box + SAY IT
    let say = Rect::from_min_size(pos2(content.max.x - 118.0, content.min.y), vec2(118.0, 72.0));
    let label_pos = pos2(content.min.x, content.min.y + 2.0);
    painter.text(label_pos, Align2::LEFT_TOP, "TYPE A PHRASE", FontId::proportional(13.0), LABEL);
    let input = Rect::from_min_max(pos2(content.min.x, say.max.y - 46.0), pos2(say.min.x - 14.0, say.max.y));
    painter.rect_filled(input, 8, INK);
    painter.rect_filled(input.shrink(3.0), 6, VFD_BG);
    let edit = egui::TextEdit::singleline(&mut state.text)
        .font(FontId::monospace(22.0))
        .text_color(VFD_ON)
        .frame(false)
        .char_limit(400)
        .hint_text(egui::RichText::new("type words or #phrase").color(Color32::from_rgb(0x2f, 0x8f, 0x74)))
        .vertical_align(egui::Align::Center);
    let resp = ui.put(input.shrink2(vec2(12.0, 4.0)), edit);
    if resp.changed() {
        commit_text(state, params);
    }
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

    let say_resp = ui.interact(say, ui.id().with("say"), Sense::click());
    let pressed = say_resp.is_pointer_button_down_on();
    let face = if pressed { say.translate(vec2(0.0, 4.0)) } else { say };
    painter.rect_filled(say.translate(vec2(0.0, 5.0)), 12, Color32::from_rgb(0x7f, 0x16, 0x0c));
    painter.rect_filled(face, 12, Color32::from_rgb(0xcc, 0x33, 0x22));
    painter.text(face.center(), Align2::CENTER_CENTER, "SAY IT", FontId::proportional(22.0), Color32::from_rgb(0xf6, 0xee, 0xe8));
    if say_resp.clicked() || enter {
        shared.say_requests.fetch_add(1, Ordering::Relaxed);
    }
    say_resp.on_hover_text("Speak the phrase (or Enter). MIDI: C5 in FL Studio (note 60) plays at the original pitch; other notes transpose it.");

    // Row 2: knobs
    let knob_row = Rect::from_min_size(pos2(content.min.x, say.max.y + 14.0), vec2(content.width(), 82.0));
    let card_w = (knob_row.width() - 36.0) / 4.0;
    let knobs: [(&str, &FloatParam); 4] = [
        ("GAIN", &params.gain),
        ("SPEED", &params.speed),
        ("PITCH", &params.pitch),
        ("FORMANT", &params.formant),
    ];
    for (i, (name, param)) in knobs.iter().enumerate() {
        let card = Rect::from_min_size(pos2(knob_row.min.x + i as f32 * (card_w + 12.0), knob_row.min.y), vec2(card_w, knob_row.height()));
        draw_knob(ui, &painter, setter, card, name, param);
    }

    // Row 3: phrase chips
    let chip_row = Rect::from_min_max(pos2(content.min.x, knob_row.max.y + 14.0), pos2(content.max.x, content.max.y));
    painter.text(pos2(chip_row.min.x, chip_row.min.y + 15.0), Align2::LEFT_CENTER, "PHRASES", FontId::proportional(12.0), LABEL);
    let scroll_rect = Rect::from_min_max(pos2(chip_row.min.x + 70.0, chip_row.min.y), pos2(chip_row.max.x, chip_row.min.y + 30.0));
    let n_phrases = shared.vocab.phrases.len();
    ui.scope_builder(UiBuilder::new().max_rect(scroll_rect), |ui| {
        egui::ScrollArea::horizontal().id_salt("chips").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for n in 1..=n_phrases {
                    let label = format!("#{n}");
                    let (r, resp) = ui.allocate_exact_size(vec2(46.0, 30.0), Sense::click());
                    let fill = if resp.hovered() { BLUE_LIGHT } else { BLUE };
                    ui.painter().rect_filled(r, 15, fill);
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, &label, FontId::proportional(14.0), Color32::from_rgb(0xf4, 0xef, 0xe6));
                    if resp.clicked() {
                        shared.audition.store(n as i32 - 1, Ordering::Relaxed);
                    }
                    if resp.secondary_clicked() {
                        if !state.text.is_empty() && !state.text.ends_with(' ') {
                            state.text.push(' ');
                        }
                        state.text.push_str(&label);
                        commit_text(state, params);
                    }
                    resp.on_hover_text(format!("Click: hear phrase {n}. Right-click: add {label} to the text."));
                }
            });
        });
    });

}

/// Every word in the ROM, alphabetical, in letter-range tabs. Clicking a word adds it to the end of
/// the phrase and speaks it.
fn draw_word_page(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    content: Rect,
    state: &mut EditorState,
    params: &SnsParams,
    shared: &Shared,
) {
    let vocab = &shared.vocab;
    let gap = 6.0;
    let mut text_changed = false;

    // Row 1: the phrase so far, Delete Word, Clear, Back
    let row1_h = 34.0;
    let key = |ui: &mut egui::Ui, r: Rect, id: &str, label: &str, base: Color32, hover: Color32| -> bool {
        let resp = ui.interact(r, ui.id().with(id), Sense::click());
        painter.rect_filled(r, 12, if resp.hovered() { hover } else { base });
        painter.text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(12.0), Color32::from_rgb(0xf6, 0xee, 0xe8));
        resp.clicked()
    };
    let back = Rect::from_min_size(pos2(content.max.x - 70.0, content.min.y + 5.0), vec2(70.0, 24.0));
    let clear = Rect::from_min_size(pos2(back.min.x - gap - 70.0, back.min.y), vec2(70.0, 24.0));
    let delete = Rect::from_min_size(pos2(clear.min.x - gap - 110.0, back.min.y), vec2(110.0, 24.0));
    if key(ui, back, "word-back", "BACK", RED, RED_LIGHT) {
        state.words_page = false;
    }
    if key(ui, clear, "word-clear", "CLEAR", BLUE, BLUE_LIGHT) {
        state.text.clear();
        text_changed = true;
    }
    if key(ui, delete, "word-delete", "DELETE WORD", BLUE, BLUE_LIGHT) {
        let kept = state.text.trim_end().rsplit_once(char::is_whitespace).map_or("", |(head, _)| head).trim_end().to_string();
        state.text = kept;
        text_changed = true;
    }
    let field = Rect::from_min_max(content.min, pos2(delete.min.x - 10.0, content.min.y + row1_h));
    painter.rect_filled(field, 8, INK);
    painter.rect_filled(field.shrink(3.0), 6, VFD_BG);
    let font = FontId::monospace(18.0);
    let max_chars = ((field.width() - 24.0) / (font.size * 0.6)) as usize;
    let shown: String = if state.text.chars().count() > max_chars {
        let tail: String = state.text.chars().rev().take(max_chars.saturating_sub(1)).collect::<Vec<_>>().into_iter().rev().collect();
        format!("\u{2026}{tail}")
    } else {
        state.text.clone()
    };
    painter.text(pos2(field.min.x + 12.0, field.center().y), Align2::LEFT_CENTER, shown, font, VFD_ON);

    // Row 2: letter-range tabs
    let tabs_y = field.max.y + 8.0;
    let tab_h = 22.0;
    let n = state.groups.len().max(1);
    let tab_w = (content.width() - gap * (n - 1) as f32) / n as f32;
    for i in 0..state.groups.len() {
        let r = Rect::from_min_size(pos2(content.min.x + i as f32 * (tab_w + gap), tabs_y), vec2(tab_w, tab_h));
        let resp = ui.interact(r, ui.id().with(("word-tab", i)), Sense::click());
        let fill = if state.group == i { RED } else if resp.hovered() { BLUE_LIGHT } else { BLUE };
        painter.rect_filled(r, 11, fill);
        let g = &state.groups[i];
        painter.text(r.center(), Align2::CENTER_CENTER, format!("{}  ({})", g.label, g.words.len()), FontId::proportional(12.0), Color32::from_rgb(0xf4, 0xef, 0xe6));
        if resp.clicked() {
            state.group = i;
        }
    }

    // Word keys: alphabetical, left to right
    let cols = 8;
    let rows = WORDS_PER_GROUP.div_ceil(cols);
    let grid = Rect::from_min_max(pos2(content.min.x, tabs_y + tab_h + 8.0), content.max);
    let key_w = (grid.width() - gap * (cols - 1) as f32) / cols as f32;
    let key_h = (grid.height() - 5.0 * (rows - 1) as f32) / rows as f32;
    let words = state.groups.get(state.group).map(|g| g.words.clone()).unwrap_or_default();
    for (k, &wi) in words.iter().enumerate() {
        let (row, col) = (k / cols, k % cols);
        let r = Rect::from_min_size(pos2(grid.min.x + col as f32 * (key_w + gap), grid.min.y + row as f32 * (key_h + 5.0)), vec2(key_w, key_h));
        let resp = ui.interact(r, ui.id().with(("word", wi)), Sense::click());
        painter.rect_filled(r, 5, if resp.hovered() { Color32::from_rgb(0xfb, 0xe3, 0x8c) } else { YELLOW_CARD });
        let label = String::from_utf8_lossy(&vocab.words[wi].spelling).into_owned();
        painter.text(r.center(), Align2::CENTER_CENTER, &label, FontId::monospace(12.0), INK);
        if resp.clicked() {
            if !state.text.is_empty() && !state.text.ends_with(' ') {
                state.text.push(' ');
            }
            state.text.push_str(&label.to_lowercase());
            text_changed = true;
            shared.preview_word.store(wi as i32, Ordering::Relaxed);
        }
    }

    if text_changed {
        commit_text(state, params);
    }
}

/// Aged filaments: some VFD cells burn dimmer than others (matches the design canvas).
const BURN: [f32; 10] = [1.0, 0.93, 1.0, 0.84, 1.0, 0.97, 0.9, 1.0, 0.95, 0.8];

fn draw_knob(ui: &mut egui::Ui, painter: &egui::Painter, setter: &ParamSetter, card: Rect, name: &str, param: &FloatParam) {
    painter.rect_filled(card, 12, YELLOW_CARD);
    let r = 26.0;
    let centre = pos2(card.min.x + 12.0 + r, card.center().y);
    let knob_rect = Rect::from_center_size(centre, vec2(2.0 * r, 2.0 * r));
    let resp = ui.interact(knob_rect, ui.id().with(name), Sense::click_and_drag());
    if resp.drag_started() {
        setter.begin_set_parameter(param);
    }
    if resp.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let delta = (resp.drag_delta().x - resp.drag_delta().y) * if fine { 0.001 } else { 0.005 };
        let v = (param.unmodulated_normalized_value() + delta).clamp(0.0, 1.0);
        setter.set_parameter_normalized(param, v);
    }
    if resp.drag_stopped() {
        setter.end_set_parameter(param);
    }
    let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
    if resp.double_clicked() || (resp.clicked() && ctrl) {
        setter.begin_set_parameter(param);
        setter.set_parameter_normalized(param, param.default_normalized_value());
        setter.end_set_parameter(param);
    }
    let hovered = resp.hovered();
    resp.on_hover_text("Drag to adjust (Shift for fine). Ctrl-click or double-click to reset.");

    painter.circle_filled(centre + vec2(0.0, 4.0), r, BLUE_DARK);
    painter.circle_filled(centre, r, if hovered { BLUE_LIGHT } else { Color32::from_rgb(0x2e, 0x40, 0x96) });
    let norm = param.unmodulated_normalized_value();
    let angle = (-135.0 + norm * 270.0).to_radians();
    let dir = vec2(angle.sin(), -angle.cos());
    painter.line_segment([centre + dir * 8.0, centre + dir * 20.0], Stroke::new(4.0, Color32::from_rgb(0xe8, 0xc8, 0x62).gamma_multiply(0.85)));

    let tx = knob_rect.max.x + 10.0;
    painter.text(pos2(tx, card.center().y - 11.0), Align2::LEFT_CENTER, name, FontId::proportional(12.0), LABEL);
    let value = param.normalized_value_to_string(norm, true);
    painter.text(pos2(tx, card.center().y + 10.0), Align2::LEFT_CENTER, value, FontId::monospace(16.0), INK);
}

// 14-segment VFD glyphs. Bit order: a b c d e f g1 g2 h i j k l m.
const A: u16 = 1 << 0;
const B: u16 = 1 << 1;
const C: u16 = 1 << 2;
const D: u16 = 1 << 3;
const E: u16 = 1 << 4;
const F: u16 = 1 << 5;
const G1: u16 = 1 << 6;
const G2: u16 = 1 << 7;
const HH: u16 = 1 << 8;
const I: u16 = 1 << 9;
const J: u16 = 1 << 10;
const K: u16 = 1 << 11;
const L: u16 = 1 << 12;
const M: u16 = 1 << 13;

fn glyph(c: u8) -> u16 {
    match c.to_ascii_uppercase() {
        b'A' => A | B | C | E | F | G1 | G2,
        b'B' => A | B | C | D | I | L | G2,
        b'C' => A | D | E | F,
        b'D' => A | B | C | D | I | L,
        b'E' => A | D | E | F | G1 | G2,
        b'F' => A | E | F | G1,
        b'G' => A | C | D | E | F | G2,
        b'H' => B | C | E | F | G1 | G2,
        b'I' => A | D | I | L,
        b'J' => B | C | D | E,
        b'K' => E | F | G1 | J | M,
        b'L' => D | E | F,
        b'M' => B | C | E | F | HH | J,
        b'N' => B | C | E | F | HH | M,
        b'O' => A | B | C | D | E | F,
        b'P' => A | B | E | F | G1 | G2,
        b'Q' => A | B | C | D | E | F | M,
        b'R' => A | B | E | F | G1 | G2 | M,
        b'S' => A | C | D | F | G1 | G2,
        b'T' => A | I | L,
        b'U' => B | C | D | E | F,
        b'V' => E | F | K | J,
        b'W' => B | C | E | F | K | M,
        b'X' => HH | J | K | M,
        b'Y' => HH | J | L,
        b'Z' => A | D | J | K,
        b'0' => A | B | C | D | E | F | J | K,
        b'1' => B | C | J,
        b'2' => A | B | D | E | G1 | G2,
        b'3' => A | B | C | D | G2,
        b'4' => B | C | F | G1 | G2,
        b'5' => A | C | D | F | G1 | G2,
        b'6' => A | C | D | E | F | G1 | G2,
        b'7' => A | B | C,
        b'8' => A | B | C | D | E | F | G1 | G2,
        b'9' => A | B | C | D | F | G1 | G2,
        b'#' => B | C | G1 | G2 | I | L,
        _ => 0,
    }
}

fn draw_segment_char(painter: &egui::Painter, r: Rect, c: u8, burn: f32) {
    let bits = glyph(c);
    let slant = r.width() * 0.12;
    // Map unit coords to the cell with a slight italic slant, like the original VFD.
    let p = |x: f32, y: f32| -> Pos2 { pos2(r.min.x + x * r.width() + (0.5 - y) * slant, r.min.y + y * r.height()) };
    let g = 0.06; // gap at segment ends
    let segs: [(u16, [(f32, f32); 2]); 14] = [
        (A, [(g, 0.0), (1.0 - g, 0.0)]),
        (B, [(1.0, g), (1.0, 0.5 - g)]),
        (C, [(1.0, 0.5 + g), (1.0, 1.0 - g)]),
        (D, [(g, 1.0), (1.0 - g, 1.0)]),
        (E, [(0.0, 0.5 + g), (0.0, 1.0 - g)]),
        (F, [(0.0, g), (0.0, 0.5 - g)]),
        (G1, [(g, 0.5), (0.5 - g, 0.5)]),
        (G2, [(0.5 + g, 0.5), (1.0 - g, 0.5)]),
        (HH, [(0.1, 0.08), (0.42, 0.42)]),
        (I, [(0.5, g), (0.5, 0.5 - g)]),
        (J, [(0.9, 0.08), (0.58, 0.42)]),
        (K, [(0.1, 0.92), (0.42, 0.58)]),
        (L, [(0.5, 0.5 + g), (0.5, 1.0 - g)]),
        (M, [(0.9, 0.92), (0.58, 0.58)]),
    ];
    let w = (r.width() * 0.13).max(2.0);
    for (bit, [(x0, y0), (x1, y1)]) in segs {
        let line = [p(x0, y0), p(x1, y1)];
        if bits & bit != 0 {
            painter.line_segment(line, Stroke::new(w * 2.2, VFD_GLOW.gamma_multiply(burn)));
            painter.line_segment(line, Stroke::new(w, VFD_ON.gamma_multiply(burn)));
        } else {
            painter.line_segment(line, Stroke::new(w, VFD_OFF));
        }
    }
}
