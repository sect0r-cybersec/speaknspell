//! Retro editor, following the "Speak n Spell plugin UI" design canvas (800 x 520).

use crate::{Shared, SnsParams};
use nih_plug::prelude::*;
use nih_plug_egui::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind,
    UiBuilder,
};
use nih_plug_egui::{create_egui_editor, EguiState};
use std::sync::atomic::Ordering;
use std::sync::Arc;

const W: u32 = 800;
const H: u32 = 520;

const BG: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x1f);
const RED: Color32 = Color32::from_rgb(0xd6, 0x27, 0x18);
const RED_DARK: Color32 = Color32::from_rgb(0x9e, 0x17, 0x0d);
const RED_LIGHT: Color32 = Color32::from_rgb(0xef, 0x4a, 0x37);
const BLACK: Color32 = Color32::from_rgb(0x14, 0x14, 0x14);
const GRILLE: Color32 = Color32::from_rgb(0x2b, 0x2b, 0x2b);
const VFD_BG: Color32 = Color32::from_rgb(0x07, 0x11, 0x0e);
const VFD_ON: Color32 = Color32::from_rgb(0x5f, 0xf2, 0xc4);
const VFD_GLOW: Color32 = Color32::from_rgba_premultiplied(0x0e, 0x40, 0x31, 0x40);
const VFD_OFF: Color32 = Color32::from_rgb(0x0b, 0x1c, 0x18);
const BLUE: Color32 = Color32::from_rgb(0x24, 0x39, 0x9a);
const BLUE_LIGHT: Color32 = Color32::from_rgb(0x3a, 0x52, 0xc4);
const BLUE_DARK: Color32 = Color32::from_rgb(0x15, 0x24, 0x6b);
const YELLOW: Color32 = Color32::from_rgb(0xf7, 0xc2, 0x1a);
const YELLOW_DARK: Color32 = Color32::from_rgb(0xd3, 0x9c, 0x00);
const YELLOW_CARD: Color32 = Color32::from_rgb(0xfb, 0xd8, 0x5a);
const LOGO: Color32 = Color32::from_rgb(0xff, 0xd2, 0x3f);
const LABEL: Color32 = Color32::from_rgb(0x8a, 0x2b, 0x0f);
const INK: Color32 = Color32::from_rgb(0x1d, 0x1d, 0x1d);

pub fn default_state() -> Arc<EguiState> {
    EguiState::from_size(W, H)
}

struct EditorState {
    text: String,
}

pub fn create(params: Arc<SnsParams>, shared: Arc<Shared>) -> Option<Box<dyn Editor>> {
    let init_text = params.text.read().map(|t| t.clone()).unwrap_or_default();
    let p = params.clone();
    create_egui_editor(
        params.editor_state.clone(),
        EditorState { text: init_text },
        move |_ctx, state| {
            // Re-sync when the window opens, in case the host restored state meanwhile.
            if let Ok(t) = p.text.read() {
                state.text = t.clone();
            }
        },
        move |ctx, setter, state| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                draw(ui, setter, state, &params, &shared);
            });
            ctx.request_repaint();
        },
    )
}

fn draw(ui: &mut egui::Ui, setter: &ParamSetter, state: &mut EditorState, params: &SnsParams, shared: &Shared) {
    let full = ui.max_rect();
    let painter = ui.painter().clone();
    painter.rect_filled(full, 0, BG);

    // Case
    let case = full.shrink(18.0);
    painter.rect_filled(case, 34, RED_DARK);
    painter.rect_filled(Rect::from_min_max(case.min, pos2(case.max.x, case.max.y - 6.0)), 34, RED);
    painter.rect_stroke(case.shrink(1.0), 33, Stroke::new(2.0, RED_LIGHT.gamma_multiply(0.6)), StrokeKind::Inside);
    let inner = Rect::from_min_max(pos2(case.min.x + 22.0, case.min.y + 18.0), pos2(case.max.x - 22.0, case.max.y - 18.0));

    // Display bar
    let bar = Rect::from_min_size(inner.min, vec2(inner.width(), 96.0));
    painter.rect_filled(bar, 14, BLACK);
    let grille = Rect::from_min_size(pos2(bar.min.x + 16.0, bar.center().y - 30.0), vec2(150.0, 60.0));
    for i in 0..6 {
        let y = grille.min.y + 4.0 + i as f32 * 10.5;
        painter.rect_filled(Rect::from_min_size(pos2(grille.min.x, y), vec2(grille.width(), 4.0)), 2, GRILLE);
    }
    let led_x = bar.max.x - 43.0;
    let vfd = Rect::from_min_max(pos2(grille.max.x + 16.0, bar.center().y - 32.0), pos2(led_x - 27.0, bar.center().y + 32.0));
    painter.rect_filled(vfd, 6, VFD_BG);
    painter.rect_stroke(vfd, 6, Stroke::new(2.0, Color32::BLACK), StrokeKind::Inside);
    let cells = crate::speech::DISPLAY_LEN;
    let cell_w = (vfd.width() - 20.0) / cells as f32;
    for i in 0..cells {
        let c = shared.display[i].load(Ordering::Relaxed);
        let r = Rect::from_min_size(pos2(vfd.min.x + 10.0 + i as f32 * cell_w, vfd.min.y + 10.0), vec2(cell_w, vfd.height() - 20.0));
        draw_segment_char(&painter, r.shrink2(vec2(cell_w * 0.18, 0.0)), c);
    }
    let speaking = shared.speaking.load(Ordering::Relaxed);
    let led = pos2(led_x, bar.center().y - 8.0);
    if speaking {
        painter.circle_filled(led, 12.0, Color32::from_rgba_premultiplied(0x60, 0x12, 0x0c, 0x60));
    }
    painter.circle_filled(led, 7.0, if speaking { Color32::from_rgb(0xff, 0x4d, 0x3d) } else { Color32::from_rgb(0x4a, 0x14, 0x10) });
    painter.text(pos2(led_x, bar.center().y + 14.0), Align2::CENTER_CENTER, "MIDI", FontId::proportional(11.0), Color32::from_gray(0xbd));

    // Blue panel and yellow tray
    let footer_h = 44.0;
    let panel = Rect::from_min_max(pos2(inner.min.x, bar.max.y + 14.0), pos2(inner.max.x, inner.max.y - footer_h - 14.0));
    painter.rect_filled(panel, 22, BLUE);
    painter.rect_stroke(panel, 22, Stroke::new(3.0, BLUE_LIGHT), StrokeKind::Inside);
    let tray = panel.shrink(12.0);
    painter.rect_filled(tray, 14, YELLOW_DARK);
    painter.rect_filled(Rect::from_min_max(tray.min, pos2(tray.max.x, tray.max.y - 4.0)), 14, YELLOW);
    let content = Rect::from_min_max(pos2(tray.min.x + 18.0, tray.min.y + 14.0), pos2(tray.max.x - 18.0, tray.max.y - 14.0));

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
        if let Ok(mut t) = params.text.write() {
            *t = state.text.clone();
        }
    }
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

    let say_resp = ui.interact(say, ui.id().with("say"), Sense::click());
    let pressed = say_resp.is_pointer_button_down_on();
    let face = if pressed { say.translate(vec2(0.0, 4.0)) } else { say };
    painter.rect_filled(say.translate(vec2(0.0, 5.0)), 12, Color32::from_rgb(0x8e, 0x13, 0x09));
    painter.rect_filled(face, 12, Color32::from_rgb(0xe1, 0x2a, 0x1b));
    painter.text(face.center(), Align2::CENTER_CENTER, "SAY IT", FontId::proportional(22.0), Color32::WHITE);
    if say_resp.clicked() || enter {
        shared.say_requests.fetch_add(1, Ordering::Relaxed);
    }
    say_resp.on_hover_text("Speak the phrase (or Enter). MIDI note 60 plays at original pitch.");

    // Row 2: knobs
    let knob_row = Rect::from_min_size(pos2(content.min.x, say.max.y + 14.0), vec2(content.width(), 82.0));
    let card_w = (knob_row.width() - 32.0) / 3.0;
    let knobs: [(&str, &FloatParam); 3] = [("GAIN", &params.gain), ("SPEED", &params.speed), ("PITCH", &params.pitch)];
    for (i, (name, param)) in knobs.iter().enumerate() {
        let card = Rect::from_min_size(pos2(knob_row.min.x + i as f32 * (card_w + 16.0), knob_row.min.y), vec2(card_w, knob_row.height()));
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
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, &label, FontId::proportional(14.0), Color32::WHITE);
                    if resp.clicked() {
                        shared.audition.store(n as i32 - 1, Ordering::Relaxed);
                    }
                    if resp.secondary_clicked() {
                        if !state.text.is_empty() && !state.text.ends_with(' ') {
                            state.text.push(' ');
                        }
                        state.text.push_str(&label);
                        if let Ok(mut t) = params.text.write() {
                            *t = state.text.clone();
                        }
                    }
                    resp.on_hover_text(format!("Click: hear phrase {n}. Right-click: add {label} to the text."));
                }
            });
        });
    });

    // Footer
    let footer = Rect::from_min_max(pos2(inner.min.x + 6.0, inner.max.y - footer_h), pos2(inner.max.x - 6.0, inner.max.y));
    let logo_font = FontId::proportional(36.0);
    let lp = pos2(footer.min.x, footer.center().y);
    painter.text(lp + vec2(3.0, 3.0), Align2::LEFT_CENTER, "Speak n Spell", logo_font.clone(), Color32::from_rgb(0x7d, 0x12, 0x08));
    for dx in [0.0, 0.7, 1.4] {
        painter.text(lp + vec2(dx, 0.0), Align2::LEFT_CENTER, "Speak n Spell", logo_font.clone(), LOGO);
    }
    let note = Color32::from_rgb(0xff, 0xd9, 0xd3);
    painter.text(pos2(footer.max.x, footer.center().y - 8.0), Align2::RIGHT_CENTER, "LPC VOICE · TMC0281", FontId::proportional(11.0), note);
    painter.text(
        pos2(footer.max.x, footer.center().y + 8.0),
        Align2::RIGHT_CENTER,
        format!("UK 1978 · {} WORDS", shared.vocab.words.len()),
        FontId::proportional(11.0),
        note,
    );
}

fn draw_knob(ui: &mut egui::Ui, painter: &egui::Painter, setter: &ParamSetter, card: Rect, name: &str, param: &FloatParam) {
    painter.rect_filled(card, 12, YELLOW_CARD);
    let centre = pos2(card.min.x + 14.0 + 31.0, card.center().y);
    let knob_rect = Rect::from_center_size(centre, vec2(62.0, 62.0));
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
    if resp.double_clicked() {
        setter.begin_set_parameter(param);
        setter.set_parameter_normalized(param, param.default_normalized_value());
        setter.end_set_parameter(param);
    }
    let hovered = resp.hovered();
    resp.on_hover_text("Drag to adjust (Shift for fine), double-click to reset");

    painter.circle_filled(centre + vec2(0.0, 4.0), 31.0, BLUE_DARK);
    painter.circle_filled(centre, 31.0, if hovered { BLUE_LIGHT } else { Color32::from_rgb(0x2a, 0x40, 0xa6) });
    let norm = param.unmodulated_normalized_value();
    let angle = (-135.0 + norm * 270.0).to_radians();
    let dir = vec2(angle.sin(), -angle.cos());
    painter.line_segment([centre + dir * 9.0, centre + dir * 24.0], Stroke::new(4.0, LOGO));

    let tx = knob_rect.max.x + 12.0;
    painter.text(pos2(tx, card.center().y - 12.0), Align2::LEFT_CENTER, name, FontId::proportional(13.0), LABEL);
    let value = param.normalized_value_to_string(norm, true);
    painter.text(pos2(tx, card.center().y + 10.0), Align2::LEFT_CENTER, value, FontId::monospace(18.0), INK);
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

fn draw_segment_char(painter: &egui::Painter, r: Rect, c: u8) {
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
            painter.line_segment(line, Stroke::new(w * 2.2, VFD_GLOW));
            painter.line_segment(line, Stroke::new(w, VFD_ON));
        } else {
            painter.line_segment(line, Stroke::new(w, VFD_OFF));
        }
    }
}
