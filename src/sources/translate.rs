//! English translations of lyrics, from MyMemory (mymemory.translated.net),
//! a free translation service that needs no account.
//!
//! The free allowance is about 5,000 characters a day, so every translation
//! is cached on disk and a song is only ever sent once. Lyrics that already
//! look English are not sent at all.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context as _, Result};
use serde::Deserialize;

use super::subsonic::encode;

/// The service takes at most 500 bytes of text per request.
const MAX_BYTES: usize = 480;

/// What came back for a set of lyric lines.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, Deserialize)]
pub struct Translation {
    /// One entry per lyric line; `None` where there is nothing to show.
    pub lines: Vec<Option<String>>,
    /// True when these are real English lyrics for the song (from LRCLIB),
    /// false when they are a machine translation.
    #[serde(default)]
    pub from_lyrics: bool,
    /// The day's free allowance ran out before every line was done.
    pub cut_short: bool,
}

/// Common English words; a lyric made mostly of these is English.
const ENGLISH: [&str; 60] = [
    "the", "and", "you", "i", "to", "a", "me", "my", "in", "of", "it", "is", "that", "on", "for", "your", "we", "be",
    "all", "with", "this", "but", "so", "no", "don't", "i'm", "what", "when", "can", "are", "was", "just", "like",
    "love", "know", "never", "now", "up", "out", "do", "if", "they", "have", "one", "not", "oh", "will", "there", "down",
    "from", "time", "want", "got", "it's", "she", "he", "her", "say", "go", "see",
];

/// English words that romanised Japanese, Korean or Chinese does not also
/// spell (so not "no", "to", "me", "a" or "i").
const CLEARLY_ENGLISH: [&str; 44] = [
    "the", "and", "you", "of", "is", "that", "for", "your", "with", "this", "but", "don't", "i'm", "what", "when",
    "was", "just", "like", "love", "know", "never", "now", "out", "they", "have", "not", "will", "there", "from",
    "time", "want", "it's", "my", "we", "be", "all", "can", "up", "down", "her", "say", "see", "in", "on",
];

/// Whether `candidate` reads as English where the original is not Latin
/// script. A romanised version of the lyrics (the same words in Latin
/// letters) fails this: its lines have no English words in them.
pub fn is_real_english(original: &[String], candidate: &[Option<String>]) -> bool {
    let foreign = |line: &str| line.chars().any(|c| c.is_alphabetic() && c as u32 >= 0x250);
    let (mut checked, mut english) = (0, 0);
    for (line, translated) in original.iter().zip(candidate) {
        let (true, Some(translated)) = (foreign(line), translated) else { continue };
        checked += 1;
        let has_english = translated
            .split(|c: char| !(c.is_alphabetic() || c == '\''))
            .any(|w| CLEARLY_ENGLISH.contains(&w.to_lowercase().as_str()));
        english += has_english as usize;
    }
    // Latin-script originals can't be told apart this way; trust those.
    checked == 0 || english * 2 >= checked
}

/// Whether lyrics are plainly in English, going by words that romanised
/// Japanese, Korean or Chinese does not have.
pub fn is_clearly_english(lines: &[String]) -> bool {
    let text = lines.join(" ").to_lowercase().replace('\u{2019}', "'");
    let words = || text.split(|c: char| !(c.is_alphabetic() || c == '\'')).filter(|w| !w.is_empty());
    words().filter(|w| CLEARLY_ENGLISH.contains(w)).count() * 100 >= words().count() * 12
}

/// The source language to translate from, or `None` when the lyrics are
/// already English (or empty). `japanese` is from `romanize::looks_japanese`.
pub fn source_language(lines: &[String], japanese: bool) -> Option<&'static str> {
    let text = lines.join(" ");
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    if letters == 0 {
        return None;
    }
    let count = |test: fn(char) -> bool| text.chars().filter(|c| test(*c)).count();
    let hangul = count(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c));
    let han = count(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
    let kana = count(|c| ('\u{3041}'..='\u{30FA}').contains(&c));
    // Songs often mix English lines in, so a modest share of Chinese,
    // Japanese or Korean (a tenth of the letters, or a couple of lines' worth)
    // is enough to count.
    let enough = |n: usize| n >= 12 || n * 10 > letters;
    if enough(hangul) && hangul >= kana + han {
        return Some("ko");
    }
    if japanese && enough(kana + han) {
        return Some("ja");
    }
    if enough(han) {
        return Some("zh-CN");
    }
    // Any other script that is not Latin (Cyrillic, Arabic, Thai, ...).
    let latin = text.chars().filter(|c| c.is_alphabetic() && (*c as u32) < 0x250).count();
    if latin * 2 < letters {
        return Some("autodetect");
    }
    // Latin script: English if enough of its words are common English ones.
    let words: Vec<String> = text
        .split(|c: char| !(c.is_alphabetic() || c == '\''))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    if words.len() < 4 {
        return None;
    }
    let english = words.iter().filter(|w| ENGLISH.contains(&w.as_str())).count();
    (english * 100 / words.len() < 22).then_some("autodetect")
}

#[derive(Deserialize)]
struct Reply {
    #[serde(rename = "responseData")]
    data: ReplyData,
    #[serde(rename = "quotaFinished", default)]
    quota_finished: Option<bool>,
}

#[derive(Deserialize)]
struct ReplyData {
    #[serde(rename = "translatedText", default)]
    text: Option<String>,
}

/// One reply's outcome.
#[derive(Debug, PartialEq)]
enum Outcome {
    Text(String),
    /// Today's free allowance is used up.
    OutOfQuota,
    Nothing,
}

fn read_reply(body: &str) -> Outcome {
    let Ok(reply) = serde_json::from_str::<Reply>(body) else { return Outcome::Nothing };
    let text = reply.data.text.unwrap_or_default();
    if reply.quota_finished == Some(true) || text.to_uppercase().contains("MYMEMORY WARNING") {
        return Outcome::OutOfQuota;
    }
    // The service HTML-escapes a few characters.
    let text = text.replace("&#39;", "'").replace("&quot;", "\"").replace("&amp;", "&").replace("&gt;", ">").replace("&lt;", "<");
    let text = text.trim().to_string();
    if text.is_empty() || is_service_message(&text) { Outcome::Nothing } else { Outcome::Text(text) }
}

/// Text the service sends in place of a translation, such as its complaint
/// when a line is already in English. Never something to show as a lyric.
fn is_service_message(text: &str) -> bool {
    let text = text.to_uppercase();
    ["PLEASE SELECT TWO DISTINCT LANGUAGES", "INVALID LANGUAGE PAIR", "INVALID SOURCE LANGUAGE", "QUERY LENGTH LIMIT"]
        .iter()
        .any(|message| text.contains(message))
}

fn cache_file(lines: &[String], from: &str) -> Result<PathBuf> {
    let dir = crate::config::cache_dir()?.join("translations");
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir.join(format!("{:x}.json", md5::compute(format!("{from}\n{}", lines.join("\n"))))))
}

/// A complete translation from the cache, if these lyrics were done before.
pub fn cached(lines: &[String], from: &str) -> Option<Translation> {
    let text = std::fs::read_to_string(cache_file(lines, from).ok()?).ok()?;
    let mut done: Translation = serde_json::from_str(&text).ok()?;
    // Translations saved before service messages were filtered may hold some.
    for line in &mut done.lines {
        if line.as_deref().is_some_and(is_service_message) {
            *line = None;
        }
    }
    Some(done)
}

/// Translate lyric lines to English. Blocking. Each distinct line is sent
/// once (choruses repeat), and a complete result is cached.
pub fn translate(lines: &[String], from: &str) -> Result<Translation> {
    if let Some(done) = cached(lines, from) {
        return Ok(done);
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(concat!("symphh/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut known: HashMap<String, Option<String>> = HashMap::new();
    let mut cut_short = false;
    for line in lines {
        let text = line.trim();
        // Nothing to translate in blank lines or lines without letters.
        if text.is_empty() || !text.chars().any(char::is_alphabetic) || known.contains_key(text) {
            continue;
        }
        if cut_short || text.len() > MAX_BYTES {
            continue;
        }
        // In a Chinese, Japanese or Korean song, lines written entirely in
        // Latin letters are already English: don't spend the allowance on them.
        if matches!(from, "ja" | "ko" | "zh-CN") && !text.chars().any(|c| c.is_alphabetic() && c as u32 >= 0x2E80) {
            continue;
        }
        let url = format!(
            "https://api.mymemory.translated.net/get?q={}&langpair={}%7Cen",
            encode(text),
            encode(from)
        );
        let body = agent.get(&url).call().ok().and_then(|mut r| r.body_mut().read_to_string().ok());
        match body.as_deref().map(read_reply) {
            Some(Outcome::Text(translated)) => {
                // A line that comes back unchanged was not in another language.
                let same = translated.eq_ignore_ascii_case(text);
                known.insert(text.to_string(), (!same).then_some(translated));
            }
            Some(Outcome::OutOfQuota) => cut_short = true,
            Some(Outcome::Nothing) | None => {
                known.insert(text.to_string(), None);
            }
        }
    }
    let result = Translation {
        lines: lines.iter().map(|l| known.get(l.trim()).cloned().flatten()).collect(),
        from_lyrics: false,
        cut_short,
    };
    // Only a complete translation is kept, so a cut-short one is retried another day.
    if !cut_short && result.lines.iter().any(Option::is_some) {
        if let Ok(path) = cache_file(lines, from) {
            let _ = std::fs::write(path, serde_json::to_string(&result)?);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lang(lines: &[&str], japanese: bool) -> Option<&'static str> {
        source_language(&lines.iter().map(|l| l.to_string()).collect::<Vec<_>>(), japanese)
    }

    #[test]
    fn english_is_left_alone() {
        assert_eq!(lang(&["I don't know what you want from me", "Hold on, we're going home tonight"], false), None);
        assert_eq!(lang(&["", "♪"], false), None);
        assert_eq!(lang(&["la la"], false), None);
    }

    #[test]
    fn other_languages_are_recognised() {
        assert_eq!(lang(&["君の名は", "東京へ行った"], true), Some("ja"));
        assert_eq!(lang(&["사랑해 정말로", "별이 빛나는 밤"], false), Some("ko"));
        assert_eq!(lang(&["月亮代表我的心"], false), Some("zh-CN"));
        // Mostly English with some Japanese lines still counts as Japanese.
        let mixed = [
            "Coming down, could you fill your satisfaction?",
            "You're a MOB. Can't you feel your own frustration?",
            "You're a MOB. What do you want to be?",
            "今、氾濫していく感情を身にまとって break it down",
            "Cryin' my life, cryin' my psyche",
            "The MOB is alive. The MOB is high",
        ];
        assert_eq!(lang(&mixed, true), Some("ja"));
        // One stray character does not.
        assert_eq!(lang(&["I love you so much tonight", "and you know that it is true ♪ 愛"], true), None);
        assert_eq!(lang(&["Я тебя люблю, моя дорогая"], false), Some("autodetect"));
        assert_eq!(lang(&["Quiero bailar contigo esta noche", "Bajo la luna llena del verano"], false), Some("autodetect"));
        assert_eq!(lang(&["Je ne regrette rien, ni le bien ni le mal"], false), Some("autodetect"));
    }

    #[test]
    fn a_romanised_version_is_not_english() {
        let original: Vec<String> =
            ["Back streets, walking on the edge", "ただただ荒れていく時代に", "過去の輝きに価値はない", "心の形を作る"]
                .map(String::from)
                .to_vec();
        let some = |lines: [&str; 4]| lines.map(|l| Some(l.to_string())).to_vec();
        let romaji = some([
            "Back streets, walking on the edge",
            "Tadatada arete iku jidai ni",
            "Kako no kagayaki ni kachi wanai",
            "Kokoro no katachi o tsukuru",
        ]);
        assert!(!is_real_english(&original, &romaji));
        let english = some([
            "Back streets, walking on the edge",
            "In an age that just keeps falling apart",
            "There is no worth in the glory of the past",
            "Shaping the form of my heart",
        ]);
        assert!(is_real_english(&original, &english));
    }

    #[test]
    fn reads_replies() {
        let ok = r#"{"responseData":{"translatedText":"Your name &amp; mine, it&#39;s"},"quotaFinished":false,"responseStatus":200}"#;
        assert_eq!(read_reply(ok), Outcome::Text("Your name & mine, it's".into()));
        let warn = r#"{"responseData":{"translatedText":"MYMEMORY WARNING: YOU USED ALL AVAILABLE FREE TRANSLATIONS FOR TODAY."},"responseStatus":429}"#;
        assert_eq!(read_reply(warn), Outcome::OutOfQuota);
        let done = r#"{"responseData":{"translatedText":"x"},"quotaFinished":true}"#;
        assert_eq!(read_reply(done), Outcome::OutOfQuota);
        assert_eq!(read_reply("<html>"), Outcome::Nothing);
        assert_eq!(read_reply(r#"{"responseData":{"translatedText":null}}"#), Outcome::Nothing);
        let same = r#"{"responseData":{"translatedText":"PLEASE SELECT TWO DISTINCT LANGUAGES"},"responseStatus":"403"}"#;
        assert_eq!(read_reply(same), Outcome::Nothing);
    }
}
