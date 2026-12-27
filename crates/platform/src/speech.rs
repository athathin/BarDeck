//! Writing what is said, with the speech recognition of Windows.
use crate::Post;
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Globalization::Language;
use windows::Media::SpeechRecognition::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// The microphone is on, for this language.
    Ready(String),
    /// Not over yet, and it may turn out to be something else.
    Guess(String),
    Text(String),
    End(End),
}
/// Why it stopped listening.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    /// It was asked to, or nobody said anything for a while.
    Done,
    /// “Online speech recognition” is off in Windows' settings.
    Private,
    Microphone,
    /// Windows cannot write this language.
    Language,
    Other(String),
}
const PRIVATE: HRESULT = HRESULT(0x8004_5509u32 as i32);
const NO_LANGUAGE: HRESULT = HRESULT(0x8004_55bcu32 as i32);
const NO_ACCESS: HRESULT = HRESULT(0x8007_0005u32 as i32);
fn why(e: &Error) -> End {
    match e.code() {
        PRIVATE => End::Private,
        NO_LANGUAGE => End::Language,
        NO_ACCESS => End::Microphone,
        _ => End::Other(e.message()),
    }
}
fn ended(s: SpeechRecognitionResultStatus) -> End {
    match s {
        SpeechRecognitionResultStatus::Success | SpeechRecognitionResultStatus::UserCanceled | SpeechRecognitionResultStatus::TimeoutExceeded => End::Done,
        SpeechRecognitionResultStatus::MicrophoneUnavailable => End::Microphone,
        SpeechRecognitionResultStatus::TopicLanguageNotSupported | SpeechRecognitionResultStatus::GrammarLanguageMismatch => End::Language,
        SpeechRecognitionResultStatus::NetworkFailure => End::Other("There is no connection to the service".into()),
        s => End::Other(format!("Windows stopped listening ({})", s.0)),
    }
}

/// Listens for as long as it lives.
pub struct Listening {
    stop: Sender<()>,
}
impl Drop for Listening {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

/// The language Windows can write that fits this one best, such as `en-US` for `en-GB`.
fn fitting<'a>(all: &'a [String], wanted: &str) -> Option<&'a String> {
    let short = |t: &str| t.split('-').next().unwrap_or_default().to_ascii_lowercase();
    all.iter().find(|t| t.eq_ignore_ascii_case(wanted)).or_else(|| all.iter().find(|t| short(t) == short(wanted)))
}
/// Start to listen for this language, like `en-US`. What is heard comes to `post`, the end of it last.
pub fn listen(tag: String, post: Post<Heard>) -> Listening {
    let (stop, rx) = channel();
    crate::util::thread("speech", move || {
        let work = || -> Result<End> {
            let all: Vec<String> = SpeechRecognizer::SupportedTopicLanguages()?.into_iter().filter_map(|l| Some(l.LanguageTag().ok()?.to_string())).collect();
            let Some(tag) = fitting(&all, &tag) else { return Ok(End::Language) };
            let language = Language::CreateLanguage(&HSTRING::from(tag))?;
            let name = language.DisplayName()?.to_string();
            let r = SpeechRecognizer::Create(&language)?;
            r.Constraints()?.Append(&SpeechRecognitionTopicConstraint::Create(SpeechRecognitionScenario::Dictation, h!("dictation"))?)?;
            let ready = r.CompileConstraintsAsync()?.join()?.Status()?;
            if ready != SpeechRecognitionResultStatus::Success {
                return Ok(ended(ready));
            }
            let to = post.clone();
            r.HypothesisGenerated(&TypedEventHandler::new(move |_, e: Ref<SpeechRecognitionHypothesisGeneratedEventArgs>| {
                to(Heard::Guess(e.ok()?.Hypothesis()?.Text()?.to_string()));
                Ok(())
            }))?;
            let s = r.ContinuousRecognitionSession()?;
            s.SetAutoStopSilenceTimeout(Duration::from_secs(20).into())?;
            let to = post.clone();
            s.ResultGenerated(&TypedEventHandler::new(move |_, e: Ref<SpeechContinuousRecognitionResultGeneratedEventArgs>| {
                let r = e.ok()?.Result()?;
                let text = r.Text()?.to_string();
                if r.Confidence()? != SpeechRecognitionConfidence::Rejected && !text.trim().is_empty() {
                    to(Heard::Text(text));
                }
                Ok(())
            }))?;
            // It may also end by itself.
            let (over, end) = channel();
            s.Completed(&TypedEventHandler::new(move |_, e: Ref<SpeechContinuousRecognitionCompletedEventArgs>| {
                let _ = over.send(ended(e.ok()?.Status()?));
                Ok(())
            }))?;
            s.StartAsync()?.join()?;
            post(Heard::Ready(name));
            loop {
                if let Ok(e) = end.recv_timeout(Duration::from_millis(100)) {
                    let _ = r.Close();
                    return Ok(e);
                }
                if !matches!(rx.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)) {
                    // What was being said is still written.
                    let _ = s.StopAsync().and_then(|a| a.join());
                    let _ = r.Close();
                    return Ok(End::Done);
                }
            }
        };
        let end = work().unwrap_or_else(|e| why(&e));
        post(Heard::End(end));
    });
    Listening { stop }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_nearest_language_is_taken_and_no_other() {
        let all = ["en-US", "de-DE", "en-GB"].map(String::from);
        assert_eq!(fitting(&all, "en-GB").unwrap(), "en-GB");
        assert_eq!(fitting(&all, "en-AU").unwrap(), "en-US");
        assert_eq!(fitting(&all, "el-GR"), None);
    }
    #[test]
    fn a_setting_of_windows_is_told_from_a_failure() {
        assert_eq!(why(&PRIVATE.into()), End::Private);
        assert_eq!(ended(SpeechRecognitionResultStatus::TimeoutExceeded), End::Done);
        assert!(matches!(ended(SpeechRecognitionResultStatus::Unknown), End::Other(_)));
    }
}
