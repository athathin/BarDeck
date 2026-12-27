//! A line to run, and those that were run before.
use crate::state::*;
use crate::ui::*;
use bardeck_core::rect;

const PAD: f32 = 18.0;
const LINE: f32 = 38.0;
/// How many of the last ones are shown.
pub const SEEN: usize = 6;

pub fn size(st: &State) -> (f32, f32) {
    let before = st.runs.len().min(SEEN) as f32;
    (440.0, PAD * 2.0 + 32.0 + 10.0 + 44.0 + 12.0 + if before > 0.0 { before * LINE + 12.0 } else { 0.0 } + 36.0)
}
pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut h = a.cut_top(32.0);
    ui.icon_button(h.cut_right(30.0).center(30.0, 30.0), g::CLOSE, "Close", Act::Close);
    ui.text("Run", h, 15.0, 600, c.text);
    a.cut_top(10.0);
    ui.field(a.cut_top(44.0), Field::Run, "A program, folder, file or address", Some(g::RIGHT), 15.0);
    a.cut_top(12.0);
    let line = st.draft(Field::Run).to_string();
    let foot = a.cut_bottom(36.0).columns(2, 8.0);
    ui.button(foot[0], Some(g::SHIELD), "As administrator", Kind::Normal, Act::Run(line.clone(), true));
    ui.button(foot[1], None, "Run", Kind::Primary, Act::Run(line.clone(), false));
    for (i, l) in st.runs.iter().take(SEEN).enumerate() {
        let r = a.cut_top(LINE).inset(0.0, 1.5);
        if *l == line {
            ui.p.fill(r, 8.0, c.well);
        }
        ui.spot(r, l, 8.0, Act::Run(l.clone(), false));
        let mut r = r.inset(12.0, 0.0);
        ui.p.icon(g::CLOCK, r.cut_left(16.0), 14.0, c.dim);
        r.cut_left(12.0);
        let x = r.cut_right(24.0);
        ui.icon_button(rect(x.x, x.cy() - 13.0, 26.0, 26.0), g::CLOSE, &format!("Forget {l}"), Act::RunForget(i)).tip = Some("Forget".into());
        ui.text(l, r, 13.0, 400, c.text);
    }
}
