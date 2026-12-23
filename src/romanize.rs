//! Latin-script pronunciation for Chinese, Japanese and Korean lyric lines,
//! shown under the original line.
//!
//! - Korean: Revised Romanization, syllable by syllable, with the common
//!   carry-over of a final consonant onto a following vowel.
//! - Chinese: pinyin with tone marks (the most common reading of each character).
//! - Japanese: words are split and read with the IPADIC dictionary (so kanji
//!   get their reading), then written in Hepburn-style romaji.

use pinyin::ToPinyin as _;

fn is_hangul(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

fn is_kana(c: char) -> bool {
    ('\u{3041}'..='\u{3096}').contains(&c) || ('\u{30A1}'..='\u{30FA}').contains(&c) || c == 'ー'
}

fn is_han(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3400}'..='\u{4DBF}').contains(&c)
}

/// Does any of these lines contain kana? Then Han characters in them are
/// Japanese kanji, not Chinese.
pub fn looks_japanese<'a>(lines: impl IntoIterator<Item = &'a str>) -> bool {
    lines.into_iter().any(|line| line.chars().any(|c| is_kana(c) && c != 'ー'))
}

/// The Japanese word splitter, loaded on first use. `None` if the built-in
/// dictionary fails to load; kana are then still read, kanji are not.
fn japanese_segmenter() -> Option<&'static lindera::segmenter::Segmenter> {
    static SEGMENTER: std::sync::OnceLock<Option<lindera::segmenter::Segmenter>> = std::sync::OnceLock::new();
    SEGMENTER
        .get_or_init(|| {
            lindera::dictionary::load_dictionary("embedded://ipadic")
                .inspect_err(|err| log::warn!("Japanese dictionary: {err}"))
                .ok()
                .map(|dictionary| lindera::segmenter::Segmenter::new(lindera::mode::Mode::Normal, dictionary, None))
        })
        .as_ref()
}

/// A Japanese line split into words, each with its dictionary entry's fields.
///
/// ASCII punctuation is kept out of the dictionary's sight. It does not know
/// it and takes it for a noun, which makes the word after it look like the end
/// of a compound: the 心 (こころ) in "(hey!)心" would be read しん, as in 好奇心.
fn japanese_words(line: &str) -> Option<Vec<(String, Vec<String>)>> {
    let segmenter = japanese_segmenter()?;
    let mut words = Vec::new();
    let mut rest = line;
    while let Some(first) = rest.chars().next() {
        let punctuation = first.is_ascii_punctuation();
        let end = rest.find(|c: char| c.is_ascii_punctuation() != punctuation).unwrap_or(rest.len());
        let (part, after) = rest.split_at(end);
        rest = after;
        if punctuation {
            words.push((part.to_string(), Vec::new()));
            continue;
        }
        // The splitter leaves out spaces; put back whatever it skipped.
        let mut done = 0;
        for token in segmenter.segment(std::borrow::Cow::Borrowed(part)).ok()?.iter_mut() {
            if token.byte_start > done {
                words.push((part[done..token.byte_start].to_string(), Vec::new()));
            }
            done = token.byte_end;
            let details = token.details().iter().map(|d| d.to_string()).collect();
            words.push((token.surface.to_string(), details));
        }
        if done < part.len() {
            words.push((part[done..].to_string(), Vec::new()));
        }
    }
    Some(correct_readings(words))
}

/// The reading of a small count of people or days, which has a word of its
/// own: 二人 is ふたり, not にん after に.
fn counted(number: &str, counter: char) -> Option<&'static str> {
    let number = match number {
        "一" | "1" | "１" => 1,
        "二" | "2" | "２" => 2,
        "三" | "3" | "３" => 3,
        "四" | "4" | "４" => 4,
        "五" | "5" | "５" => 5,
        "六" | "6" | "６" => 6,
        "七" | "7" | "７" => 7,
        "八" | "8" | "８" => 8,
        "九" | "9" | "９" => 9,
        "十" => 10,
        _ => return None,
    };
    Some(match (counter, number) {
        ('人', 1) => "ヒトリ",
        ('人', 2) => "フタリ",
        ('人', 4) => "ヨニン",
        // 一日 is いちにち (a whole day) far more often than ついたち in lyrics.
        ('日', 2) => "フツカ",
        ('日', 3) => "ミッカ",
        ('日', 4) => "ヨッカ",
        ('日', 5) => "イツカ",
        ('日', 6) => "ムイカ",
        ('日', 7) => "ナノカ",
        ('日', 8) => "ヨウカ",
        ('日', 9) => "ココノカ",
        ('日', 10) => "トオカ",
        _ => return None,
    })
}

/// Words IPADIC cuts in two, with the reading of the whole.
const SPLIT_WORDS: [(&str, &str, &str); 2] = [("高", "鳴り", "タカナリ"), ("エン", "タメ", "エンタメ")];

/// Put right readings that IPADIC's word scores get wrong. It knows 一人 and
/// 二人 as ひとり and ふたり, but scores a number and a counter as far likelier;
/// and for 間 and この間 it scores the less common reading higher.
fn correct_readings(words: Vec<(String, Vec<String>)>) -> Vec<(String, Vec<String>)> {
    const READING: usize = 7;
    let mut out: Vec<(String, Vec<String>)> = Vec::with_capacity(words.len());
    let mut words = words.into_iter().peekable();
    while let Some((mut surface, mut details)) = words.next() {
        let whole = words
            .peek()
            .and_then(|(next, _)| SPLIT_WORDS.iter().find(|(first, second, _)| surface == *first && next == second));
        if let Some((_, second, reading)) = whole {
            surface.push_str(second);
            let mut details = vec!["*".to_string(); READING + 1];
            details[0] = "名詞".to_string();
            details[1] = "一般".to_string();
            details[READING] = reading.to_string();
            out.push((surface, details));
            words.next();
            continue;
        }
        let is = |details: &[String], field: usize, value: &str| details.get(field).is_some_and(|d| d == value);
        // Part of a longer number (十二人) or an ordinal (第二) is read plainly.
        let in_number = out.last().is_some_and(|(_, d)| is(d, 1, "数") || is(d, 1, "数接続"));
        if is(&details, 1, "数")
            && !in_number
            && let Some((next, next_details)) = words.peek().cloned()
            && let Some(counter) = next.chars().next()
            && let Some(reading) = counted(&surface, counter)
        {
            // What follows the counter within the same word: 二人組 is split as 二 and 人組.
            let plain = if counter == '人' { "ニン" } else { "ニチ" };
            let rest = &next[counter.len_utf8()..];
            let rest_reading = match rest {
                "" => Some(""),
                _ => next_details.get(READING).and_then(|r| r.strip_prefix(plain)),
            };
            // Set words that keep the plain reading, such as 一人前.
            let after = words.clone().skip(1).map(|(s, _)| s).next().unwrap_or_default();
            let set_word = counter == '人' && (if rest.is_empty() { after.as_str() } else { rest }).starts_with(['前', '称']);
            if let (Some(rest_reading), false) = (rest_reading, set_word) {
                let mut merged = next_details.clone();
                merged.resize(merged.len().max(READING + 1), "*".to_string());
                merged[0] = "名詞".to_string();
                merged[1] = "一般".to_string();
                merged[READING] = format!("{reading}{rest_reading}");
                surface.push_str(&next);
                details = merged;
                words.next();
            }
        } else if let Some(reading) = details.get_mut(READING) {
            // あいだ when what comes before says which: 二人の間, 長い間, 巡る間.
            // On its own it is ま (間が悪い, 間もない), as in 知らぬ間に.
            let described = out.last().is_some_and(|(before, d)| {
                before == "の" || before != "ぬ" && ["動詞", "形容詞", "助動詞"].iter().any(|class| is(d, 0, class))
            });
            match surface.as_str() {
                "間" if reading == "マ" && described => *reading = "アイダ".to_string(),
                "この間" => *reading = "コノアイダ".to_string(),
                "その間" => *reading = "ソノアイダ".to_string(),
                _ => {}
            }
        }
        out.push((surface, details));
    }
    out
}

/// A Japanese line read word by word with the dictionary.
fn japanese_line(line: &str) -> Option<String> {
    // Words as (kana reading or literal text, is it Japanese). Endings that
    // belong to the word before them are appended to it.
    let mut words: Vec<(String, bool)> = Vec::new();
    for (surface, details) in japanese_words(line)? {
        let field = |i: usize| details.get(i).map(String::as_str).filter(|d| *d != "*");
        let japanese = surface.chars().any(|c| is_kana(c) || is_han(c));
        if !japanese {
            words.push((surface, false));
            continue;
        }
        let (class, kind) = (field(0).unwrap_or(""), field(1).unwrap_or(""));
        // Particles written with one kana but said differently.
        let reading = match (class, surface.as_str()) {
            ("助詞", "は") => "ワ".to_string(),
            ("助詞", "へ") => "エ".to_string(),
            ("助詞", "を") => "オ".to_string(),
            // IPADIC keeps the reading in its eighth field; unknown words have none.
            _ => field(7).map(str::to_string).unwrap_or_else(|| surface.clone()),
        };
        // Verb endings and the like continue the previous word: 行っ+た, 食べ+て; 好き+です and 一人+で stay apart.
        let continues = class == "助動詞" && reading != "デス" && surface != "で" || kind == "接続助詞" || kind == "接尾" || kind == "非自立";
        match words.last_mut() {
            Some((previous, true)) if continues => previous.push_str(&reading),
            _ => words.push((reading, true)),
        }
    }
    let mut out = String::new();
    for (word, japanese) in words {
        if japanese {
            let chars: Vec<char> = word.chars().collect();
            // Anything still not kana (a kanji the dictionary did not know) is kept as it is.
            let mut i = 0;
            let mut read = String::new();
            while i < chars.len() {
                if is_kana(chars[i]) {
                    let end = (i..chars.len()).find(|&j| !is_kana(chars[j])).unwrap_or(chars.len());
                    read.push_str(&kana(&chars[i..end]));
                    i = end;
                } else {
                    read.push(chars[i]);
                    i += 1;
                }
            }
            push_word(&mut out, &read);
        } else {
            let literal = word.replace('\u{3000}', " ");
            if literal.chars().next().is_some_and(|c| c.is_alphanumeric()) {
                push_word(&mut out, &literal);
            } else {
                out.push_str(&literal);
            }
        }
    }
    Some(out)
}

/// A piece of a Japanese line: its text, and for kanji the hiragana reading
/// to print above it.
#[derive(Clone, Debug, PartialEq)]
pub struct Ruby {
    pub text: String,
    pub reading: Option<String>,
}

fn to_hiragana(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            // Katakana sits exactly 0x60 above hiragana.
            '\u{30A1}'..='\u{30F6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            other => other,
        })
        .collect()
}

/// Split a word with kana between its kanji (詰め込, reading つめこ) so each
/// kanji run gets only its own part of the reading: 詰(つ) め 込(こ).
/// Falls back to one piece when the inner kana can't be found in the reading.
fn split_at_inner_kana(core: &str, reading: &str) -> Vec<Ruby> {
    let word: Vec<char> = core.chars().collect();
    let said: Vec<char> = reading.chars().collect();
    let whole = || vec![Ruby { text: core.to_string(), reading: Some(reading.to_string()) }];
    // The first run of kana that has kanji before it.
    let Some(start) = (1..word.len()).find(|&i| is_kana(word[i])) else { return whole() };
    let end = (start..word.len()).find(|&i| !is_kana(word[i])).unwrap_or(word.len());
    if end == word.len() {
        return whole();
    }
    let inner: Vec<char> = to_hiragana(&word[start..end].iter().collect::<String>()).chars().collect();
    // Each kanji before it is at least one kana long, and something must be left after it.
    let found = (start..said.len().saturating_sub(inner.len())).find(|&at| said[at..at + inner.len()] == inner[..]);
    let Some(at) = found else { return whole() };
    let text = |chars: &[char]| chars.iter().collect::<String>();
    let mut pieces = vec![
        Ruby { text: text(&word[..start]), reading: Some(text(&said[..at])) },
        Ruby { text: text(&word[start..end]), reading: None },
    ];
    pieces.extend(split_at_inner_kana(&text(&word[end..]), &text(&said[at + inner.len()..])));
    pieces
}

/// A Japanese line split so each run of kanji carries its reading (furigana).
/// Kana that the word already spells out (okurigana) are left outside the
/// reading. `None` when the line has no kanji or the dictionary is unavailable.
pub fn furigana(line: &str) -> Option<Vec<Ruby>> {
    if !line.chars().any(is_han) {
        return None;
    }
    let mut out: Vec<Ruby> = Vec::new();
    let plain = |out: &mut Vec<Ruby>, text: &str| {
        if text.is_empty() {
            return;
        }
        match out.last_mut() {
            Some(Ruby { text: last, reading: None }) => last.push_str(text),
            _ => out.push(Ruby { text: text.to_string(), reading: None }),
        }
    };
    for (surface, details) in japanese_words(line)? {
        let reading = details.get(7).filter(|d| *d != "*");
        let (Some(reading), true) = (reading, surface.chars().any(is_han)) else {
            plain(&mut out, &surface);
            continue;
        };
        let word: Vec<char> = surface.chars().collect();
        let said: Vec<char> = to_hiragana(reading).chars().collect();
        let same = |a: char, b: char| is_kana(a) && to_hiragana(&a.to_string()) == b.to_string();
        // Peel kana the word shares with its reading off both ends.
        let mut head = 0;
        while head < word.len() && head < said.len() && same(word[head], said[head]) {
            head += 1;
        }
        let mut tail = 0;
        while tail < word.len() - head
            && tail < said.len() - head
            && same(word[word.len() - 1 - tail], said[said.len() - 1 - tail])
        {
            tail += 1;
        }
        let core: String = word[head..word.len() - tail].iter().collect();
        let over: String = said[head..said.len() - tail].iter().collect();
        plain(&mut out, &word[..head].iter().collect::<String>());
        if over.is_empty() {
            plain(&mut out, &core);
        } else {
            for piece in split_at_inner_kana(&core, &over) {
                match piece.reading {
                    Some(_) => out.push(piece),
                    None => plain(&mut out, &piece.text),
                }
            }
        }
        plain(&mut out, &word[word.len() - tail..].iter().collect::<String>());
    }
    Some(out)
}

/// The romanised line, or `None` when there is nothing to romanise.
/// `japanese` says how to treat Han characters (see `looks_japanese`).
pub fn romanize(line: &str, japanese: bool) -> Option<String> {
    if !line.chars().any(|c| is_hangul(c) || is_kana(c) || is_han(c)) {
        return None;
    }
    if japanese && !line.chars().any(is_hangul) {
        if let Some(out) = japanese_line(line) {
            let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
            return (out != line.trim() && !out.is_empty()).then_some(out);
        }
    }
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if is_hangul(c) {
            let end = (i..chars.len()).find(|&j| !is_hangul(chars[j])).unwrap_or(chars.len());
            push_word(&mut out, &hangul(&chars[i..end]));
            i = end;
        } else if is_kana(c) {
            let end = (i..chars.len()).find(|&j| !is_kana(chars[j])).unwrap_or(chars.len());
            push_word(&mut out, &kana(&chars[i..end]));
            i = end;
        } else if is_han(c) && !japanese {
            match c.to_pinyin() {
                Some(reading) => push_word(&mut out, reading.with_tone()),
                None => out.push(c),
            }
            i += 1;
        } else {
            // Latin text, punctuation, spaces and (for Japanese) kanji pass through.
            if is_han(c) && out.chars().last().is_some_and(|p| p.is_ascii_alphabetic()) {
                out.push(' ');
            }
            let fullwidth_space = c == '\u{3000}';
            out.push(if fullwidth_space { ' ' } else { c });
            i += 1;
        }
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    (out != line.trim() && !out.is_empty()).then_some(out)
}

/// Append a romanised word, separated from a preceding word by a space.
fn push_word(out: &mut String, word: &str) {
    if out.chars().last().is_some_and(|c| c.is_alphanumeric()) {
        out.push(' ');
    }
    out.push_str(word);
}

const INITIALS: [&str; 19] =
    ["g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h"];
const MEDIALS: [&str; 21] = [
    "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu", "eu",
    "ui", "i",
];
/// Finals as pronounced at the end of a syllable.
const FINALS: [&str; 28] = [
    "", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "l", "l", "l", "p", "l", "m", "p", "p", "t", "t", "ng", "t",
    "t", "k", "t", "p", "t",
];
/// Finals as pronounced when carried onto a following vowel ("" = no carry-over).
const LINKED: [&str; 28] = [
    "", "g", "kk", "", "n", "", "", "d", "r", "", "", "", "", "", "", "", "m", "b", "", "s", "ss", "", "j", "ch", "k",
    "t", "p", "",
];

/// One run of Hangul syllables.
fn hangul(run: &[char]) -> String {
    let parts: Vec<(usize, usize, usize)> = run
        .iter()
        .map(|&c| {
            let n = c as usize - 0xAC00;
            (n / 588, n % 588 / 28, n % 28)
        })
        .collect();
    let mut out = String::new();
    for (i, &(initial, medial, last)) in parts.iter().enumerate() {
        // A final consonant before a vowel-initial syllable moves onto it.
        let carried = i > 0 && initial == 11 && !LINKED[parts[i - 1].2].is_empty();
        if !carried {
            // "r" after an "l" final is pronounced (and written) "l".
            let after_l = i > 0 && FINALS[parts[i - 1].2] == "l" && initial == 5;
            out.push_str(if after_l { "l" } else { INITIALS[initial] });
        }
        out.push_str(MEDIALS[medial]);
        let next_takes_it = parts.get(i + 1).is_some_and(|next| next.0 == 11) && !LINKED[last].is_empty();
        out.push_str(if next_takes_it { LINKED[last] } else { FINALS[last] });
    }
    out
}

/// Hepburn reading of one hiragana (katakana is folded onto hiragana first).
fn kana_base(c: char) -> Option<&'static str> {
    Some(match c {
        'あ' => "a", 'い' => "i", 'う' => "u", 'え' => "e", 'お' => "o",
        'か' => "ka", 'き' => "ki", 'く' => "ku", 'け' => "ke", 'こ' => "ko",
        'が' => "ga", 'ぎ' => "gi", 'ぐ' => "gu", 'げ' => "ge", 'ご' => "go",
        'さ' => "sa", 'し' => "shi", 'す' => "su", 'せ' => "se", 'そ' => "so",
        'ざ' => "za", 'じ' => "ji", 'ず' => "zu", 'ぜ' => "ze", 'ぞ' => "zo",
        'た' => "ta", 'ち' => "chi", 'つ' => "tsu", 'て' => "te", 'と' => "to",
        'だ' => "da", 'ぢ' => "ji", 'づ' => "zu", 'で' => "de", 'ど' => "do",
        'な' => "na", 'に' => "ni", 'ぬ' => "nu", 'ね' => "ne", 'の' => "no",
        'は' => "ha", 'ひ' => "hi", 'ふ' => "fu", 'へ' => "he", 'ほ' => "ho",
        'ば' => "ba", 'び' => "bi", 'ぶ' => "bu", 'べ' => "be", 'ぼ' => "bo",
        'ぱ' => "pa", 'ぴ' => "pi", 'ぷ' => "pu", 'ぺ' => "pe", 'ぽ' => "po",
        'ま' => "ma", 'み' => "mi", 'む' => "mu", 'め' => "me", 'も' => "mo",
        'や' => "ya", 'ゆ' => "yu", 'よ' => "yo",
        'ら' => "ra", 'り' => "ri", 'る' => "ru", 'れ' => "re", 'ろ' => "ro",
        'わ' => "wa", 'ゐ' => "i", 'ゑ' => "e", 'を' => "o", 'ん' => "n", 'ゔ' => "vu",
        'ぁ' => "a", 'ぃ' => "i", 'ぅ' => "u", 'ぇ' => "e", 'ぉ' => "o",
        'ゃ' => "ya", 'ゅ' => "yu", 'ょ' => "yo", 'ゎ' => "wa",
        _ => return None,
    })
}

/// One run of kana.
fn kana(run: &[char]) -> String {
    // Katakana sits exactly 0x60 above hiragana.
    let fold = |c: char| match c {
        '\u{30A1}'..='\u{30F6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        other => other,
    };
    let run: Vec<char> = run.iter().map(|&c| fold(c)).collect();
    let mut out = String::new();
    let mut double_next = false;
    let mut i = 0;
    while i < run.len() {
        let c = run[i];
        if c == 'っ' {
            double_next = true;
            i += 1;
            continue;
        }
        if c == 'ー' {
            // A long-vowel mark repeats the previous vowel.
            if let Some(vowel) = out.chars().last().filter(|v| "aiueo".contains(*v)) {
                out.push(vowel);
            }
            i += 1;
            continue;
        }
        let Some(base) = kana_base(c) else {
            out.push(c);
            i += 1;
            continue;
        };
        // A small ya/yu/yo (or vowel) after an i-row or other kana makes one syllable.
        let small = run.get(i + 1).copied();
        let mut syllable = match (base, small) {
            (b, Some(y @ ('ゃ' | 'ゅ' | 'ょ'))) if b.ends_with('i') && b.len() > 1 => {
                let vowel = &kana_base(y).unwrap_or("ya")[1..];
                i += 1;
                match b {
                    "shi" | "chi" | "ji" => format!("{}{vowel}", &b[..b.len() - 1]),
                    _ => format!("{}y{vowel}", &b[..b.len() - 1]),
                }
            }
            (b, Some(v @ ('ぁ' | 'ぃ' | 'ぇ' | 'ぉ'))) if b.len() > 1 && (b.ends_with('u') || b.ends_with('e')) => {
                // Loanword sounds such as ファ (fa), ティ (ti), ウェ (we).
                i += 1;
                let stem = match b {
                    "fu" => "f",
                    "te" => "t",
                    "de" => "d",
                    "vu" => "v",
                    other => &other[..other.len() - 1],
                };
                format!("{stem}{}", kana_base(v).unwrap_or("a"))
            }
            (b, _) => b.to_string(),
        };
        if std::mem::take(&mut double_next) {
            // A small tsu doubles the next consonant ("tch" before "ch").
            let first = if syllable.starts_with("ch") { 't' } else { syllable.chars().next().unwrap_or('t') };
            syllable.insert(0, first);
        }
        // "n" before a vowel or "y" needs an apostrophe to stay distinct.
        if out.ends_with('n') && syllable.starts_with(['a', 'i', 'u', 'e', 'o', 'y']) && i > 0 && run[i - 1] == 'ん' {
            out.push('\'');
        }
        out.push_str(&syllable);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_latin_alone() {
        assert_eq!(romanize("Hello, world", false), None);
        assert_eq!(romanize("", false), None);
    }

    #[test]
    fn korean() {
        assert_eq!(romanize("안녕하세요", false).as_deref(), Some("annyeonghaseyo"));
        assert_eq!(romanize("음악", false).as_deref(), Some("eumak"));
        assert_eq!(romanize("먹어", false).as_deref(), Some("meogeo"));
        assert_eq!(romanize("사랑해 love", false).as_deref(), Some("saranghae love"));
        assert_eq!(romanize("별이 빛나는 밤", false).as_deref(), Some("byeori bitnaneun bam"));
    }

    #[test]
    fn chinese() {
        assert_eq!(romanize("你好", false).as_deref(), Some("nǐ hǎo"));
        assert_eq!(romanize("月亮，代表我的心", false).as_deref(), Some("yuè liàng，dài biǎo wǒ de xīn"));
    }

    #[test]
    fn kana_runs() {
        let read = |text: &str| kana(&text.chars().collect::<Vec<_>>());
        assert_eq!(read("ありがとう"), "arigatou");
        assert_eq!(read("コーヒー"), "koohii");
        assert_eq!(read("ファンタジー"), "fantajii");
        assert_eq!(read("まっちゃ"), "matcha");
        assert_eq!(read("しんや"), "shin'ya");
        assert_eq!(read("がっこう"), "gakkou");
    }

    #[test]
    fn japanese_with_kanji() {
        assert_eq!(romanize("君の名は", true).as_deref(), Some("kimi no na wa"));
        assert_eq!(romanize("東京へ行った", true).as_deref(), Some("toukyou e itta"));
        assert_eq!(romanize("私は音楽が好きです", true).as_deref(), Some("watashi wa ongaku ga suki desu"));
        assert_eq!(romanize("ありがとう、world", true).as_deref(), Some("arigatou、world"));
    }

    #[test]
    fn punctuation_does_not_change_the_word_after_it() {
        // Alone this is こころ; しん is how it reads at the end of a compound.
        assert_eq!(romanize("(hey!)心を開いて", true).as_deref(), Some("(hey!)kokoro o hiraite"));
        assert_eq!(furigana("(hey!)心").unwrap().last().unwrap().reading.as_deref(), Some("こころ"));
        assert_eq!(romanize("好奇心", true).as_deref(), Some("koukishin"));
    }

    #[test]
    fn people_and_days_have_their_own_words() {
        for (line, read) in [
            ("二人の間 通り過ぎた風は", "futari no aida toorisugita kaze wa"),
            ("一人で", "hitori de"),
            ("今日は一人", "kyou wa hitori"),
            ("一人一人", "hitori hitori"),
            ("二人組", "futarigumi"),
            ("三人", "sannin"),
            ("四人", "yonin"),
            ("十二人", "juu ninin"),
            ("二人三脚", "nininsankyaku"),
            ("第二人生", "dai ni jinsei"),
            ("二日", "futsuka"),
            ("一日", "ichinichi"),
        ] {
            assert_eq!(romanize(line, true).as_deref(), Some(read), "{line}");
        }
        // One reading over the whole word, since it can't be divided.
        let whole = Ruby { text: "二人".into(), reading: Some("ふたり".into()) };
        assert_eq!(furigana("二人の").unwrap()[0], whole);
    }

    #[test]
    fn keeps_whole_words_whole() {
        assert_eq!(romanize("胸の高鳴りを聞け", true).as_deref(), Some("mune no takanari o kike"));
        assert_eq!(romanize("人生(エンタメ)", true).as_deref(), Some("jinsei(entame)"));
        assert_eq!(romanize("高鳴る鼓動", true).as_deref(), Some("takanaru kodou"));
        let heart = Ruby { text: "高鳴".into(), reading: Some("たかな".into()) };
        assert_eq!(furigana("高鳴りを").unwrap()[0], heart);
    }

    #[test]
    fn reads_aida_except_in_set_phrases() {
        for (line, read) in [
            ("長い間", "nagai aida"),
            ("君との間に", "kimi to no aida ni"),
            ("この間", "konoaida"),
            ("巡る間の", "meguru aida no"),
            ("束の間", "tsukanoma"),
            ("間が悪い", "ma ga warui"),
            ("間もない", "ma mo nai"),
            ("出会って間もない", "deatte ma mo nai"),
            ("知らぬ間に", "shiranu ma ni"),
            ("いつの間にか", "itsunomanika"),
            ("時間", "jikan"),
        ] {
            assert_eq!(romanize(line, true).as_deref(), Some(read), "{line}");
        }
    }

    #[test]
    fn spaces_survive() {
        let text = |line: &str| furigana(line).unwrap().into_iter().map(|r| r.text).collect::<String>();
        for line in ["廻れ 廻れ時代の", "(Hey you, hey!) 心 ", "君と  going home 東京　へ"] {
            assert_eq!(text(line), line);
        }
        assert_eq!(romanize("廻れ 廻れ時代の", true).as_deref(), Some("maware maware jidai no"));
        assert_eq!(romanize("(one, two) 心", true).as_deref(), Some("(one, two) kokoro"));
    }

    #[test]
    fn furigana_sits_over_kanji_only() {
        let show = |line: &str| -> Vec<(String, Option<String>)> {
            furigana(line).unwrap().into_iter().map(|r| (r.text, r.reading)).collect()
        };
        let r = |t: &str, k: &str| (t.to_string(), Some(k.to_string()));
        let t = |t: &str| (t.to_string(), None);
        assert_eq!(show("君の名は"), [r("君", "きみ"), t("の"), r("名", "な"), t("は")]);
        // The kana ending of 行った is not repeated in the reading.
        assert_eq!(show("東京へ行った"), [r("東京", "とうきょう"), t("へ"), r("行", "い"), t("った")]);
        assert_eq!(show("好きです"), [r("好", "す"), t("きです")]);
        // Kana between kanji splits the reading, so each kanji gets its own.
        assert_eq!(show("詰め込んだ"), [r("詰", "つ"), t("め"), r("込", "こ"), t("んだ")]);
        assert_eq!(show("綺麗なもの"), [r("綺麗", "きれい"), t("なもの")]);
        assert_eq!(furigana("ありがとう"), None);
        assert_eq!(furigana("hello"), None);
    }

    #[test]
    fn detects_japanese() {
        assert!(looks_japanese(["君の名は"]));
        assert!(!looks_japanese(["你好", "hello"]));
    }
}
