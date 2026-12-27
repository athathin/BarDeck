//! Win+H: what is being said, on its way to where the user is writing.
use crate::state::*;
use crate::ui::*;
use bardeck_core::rect;
use bardeck_platform::speech::End;

const PAD: f32 = 16.0;
pub const SIZE: (f32, f32) = (400.0, 132.0);

/// What is wrong, what helps, and the page of Windows for it.
fn trouble(e: &End) -> Option<(&str, &str, Option<&'static str>)> {
    Some(match e {
        End::Done => return None,
        End::Private => ("Speech recognition is off in Windows", "It is done online by Microsoft. You can allow it there", Some("ms-settings:privacy-speech")),
        End::Microphone => ("The microphone cannot be used", "It may be off for desktop apps, or missing", Some("ms-settings:privacy-microphone")),
        End::Language => ("Windows cannot write this language here", "Its own voice typing knows more of them", None),
        End::Other(e) => ("That did not work", e.as_str(), None),
    })
}
pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let v = &st.voice;
    let on = v.end.is_none();
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut foot = a.cut_bottom(32.0);
    a.cut_bottom(10.0);
    let mic = a.cut_left(52.0).center(48.0, 48.0);
    let ready = on && v.language.is_some();
    ui.p.circle(mic.cx(), mic.cy(), 24.0, if ready { c.accent } else { c.track });
    ui.p.icon(g::MIC, mic, 20.0, if ready { c.on_accent } else { c.dim });
    let s = ui.spot(mic, if on { "Stop listening" } else { "Listen" }, 24.0, Act::Listen);
    s.role = Role::Toggle(on);
    s.tip = Some(if on { "Stop" } else { "Listen again" }.into());
    a.cut_left(14.0);
    let close = a.cut_right(30.0);
    ui.icon_button(rect(close.x, close.y, 28.0, 28.0), g::CLOSE, "Close", Act::Close);
    a.cut_right(8.0);
    let (title, sub) = match v.end.as_ref().map(trouble) {
        Some(Some((title, sub, _))) => (title, sub),
        Some(None) => ("Not listening", if v.said.is_empty() { "Click the microphone to go on" } else { v.said.as_str() }),
        None if v.language.is_none() => ("One moment…", ""),
        None => (
            "Listening…",
            if !v.guess.is_empty() {
                v.guess.as_str()
            } else if !v.said.is_empty() {
                v.said.as_str()
            } else {
                "Say something. It is written where you are typing"
            },
        ),
    };
    ui.text(title, a.cut_top(22.0), 14.5, 600, c.text);
    ui.para(sub, a, 12.5, if v.guess.is_empty() { c.dim } else { c.text });
    let own = foot.cut_right(166.0);
    foot.cut_right(8.0);
    ui.button(own, None, "Windows’ voice typing", Kind::Normal, Act::WindowsVoice);
    match v.end.as_ref().and_then(trouble).and_then(|t| t.2) {
        Some(page) => {
            ui.button(foot.cut_left(130.0), None, "Open settings", Kind::Primary, Act::Url(page.into()));
        }
        None => ui.text(v.language.as_deref().unwrap_or(""), foot, 12.0, 400, c.faint),
    }
}
