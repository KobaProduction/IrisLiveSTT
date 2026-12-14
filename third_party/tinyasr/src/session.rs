//! Live recognition: the logic of the web demo's worker (asr/tinyzipf/web/demo_template.html).
//!
//! One streaming pass (320 ms chunks) over all the audio gives the live text; the "open" region (after the last
//! frozen sentence) is re-decoded with full context at every short pause and every 0.32 s of new audio (less often on a
//! slow device), with left context before it. Speech / silence: Silero VAD. A sentence ends when the model's
//! end-of-turn head says the speaker has finished (read at 0.24 s of silence, from a second pass over the turn; a "no"
//! again at 0.48 s), after 3 s of silence anyway, or when the re-decode writes . ? ! and the next sentence has already
//! started; `finish` freezes everything (the last sentence's end: see `close_last`). Language: one fixed, or with
//! several allowed each re-decode runs in each of them and keeps the one the model is surest of (the stream follows).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::model::Token;

#[cfg(not(feature = "std"))]
use crate::compat::F64Ext;
use crate::text::{
    W, balance_quotes, cap, end_mark, is_end, norm, show_quotes, spans, trim_trail, units, words,
};
use crate::vad::{CHUNK, VadState};
use crate::{Event, Models, Options, Word, allowed};

pub(crate) const SR: i64 = 16000;
/// 40 ms frames: the unit of all cuts and of the VAD flags.
pub(crate) const FR: i64 = 640;
/// Left context of every re-decode.
const CTX: i64 = 4 * SR;
/// Commit older streaming words while retaining a bounded recent correction window.
const LIVE_STREAM_COMMIT_WINDOW: i64 = 12 * SR;
/// Silence the end-of-turn head is asked after (0.24 s).
pub(crate) const PAD: i64 = 6;
/// Audio a re-decode must have heard after a sentence end it writes before that sentence is frozen (s).
const SURE: f64 = 1.5;
/// Maximum live full-context re-decode window, including left context. This bounds synchronous
/// work on the audio worker; the offline file transcriber retains its larger independent CAP.
const LIVE_REDECODE_WINDOW: i64 = 6 * SR;
/// Initial multilingual language identification uses a shorter probe before the session locks
/// onto the selected language. This avoids decoding a long bilingual history synchronously.
const LANGUAGE_PROBE_WINDOW: i64 = 3 * SR;
/// Reconsider all configured languages only after a meaningful pause; otherwise decode the
/// current language so bilingual sessions do not run two full-context passes on every refresh.
const LANGUAGE_SCAN_PAUSE: i64 = 50;
/// Recheck the active language periodically during uninterrupted speech so bilingual dictation
/// can switch languages even when the speaker does not leave a long silence.
const LANGUAGE_SCAN_INTERVAL: i64 = 15 * SR;
/// Maximum offline transcription piece.
pub(crate) const CAP: i64 = 20 * SR;
/// Silence after the audio of a full pass (the model writes the last word only once it has heard some).
pub(crate) const TAIL: usize = 12800;

pub struct Session<'m> {
    m: &'m Models,
    opt: Options,
    #[cfg(all(feature = "std", not(target_arch = "wasm32")))]
    t_start: std::time::Instant,
    langs: Vec<usize>, // places among the model's languages
    lang: usize,
    lang_confirmed: bool,
    language_probe_at: i64,
    stream: crate::model::Stream<'m>,
    h0: i64,
    stoks: Vec<Token>,
    pending: Vec<f32>, // input not making a whole frame yet
    aud: Vec<f32>,     // kept audio, whole frames
    vf: Vec<bool>,     // their voiced flags
    last_end: f64,     // end of the last committed word (s)
    aud0: i64,         // sample of aud[0]
    pos: i64,          // samples received (whole frames)
    open0: i64,
    open: Vec<W>,
    full_at: i64,
    full_dirty: bool,
    quiet: i64,
    vbuf: Vec<f32>,
    vst: VadState,
    v_on: bool,
    spoke: bool,
    eou: bool,
    turn0: i64,
    gap: f64,
    ctx_len: i64,
    ended: bool,
    ntok: usize,
    last_shown: String,
    display_dirty: bool,
    last_display_tokens: usize,
    stream_commit_at: i64,
    idle_trim_at: i64,
    finished: bool,
    ev: Vec<Event>,
    unfinished: bool, // in a pause the end-of-turn head says the speaker goes on after
    open_ends: Vec<(f64, String)>, // sentence ends the last re-decode wrote (end s, word)
    prev_ends: Vec<(f64, String)>, // and the one before it
}

impl<'m> Session<'m> {
    /// `langs`: the codes of the languages to recognize in (empty: all of the model's). One fixes the language; with
    /// several the recognizer picks among them at every re-decode (that many full-context passes each time).
    pub fn new(m: &'m Models, langs: &[&str], opt: Options) -> Session<'m> {
        let langs = allowed(m, langs);
        let lang = m
            .asr
            .lang_index(&opt.start_lang)
            .filter(|l| langs.contains(l))
            .unwrap_or(langs[0]);
        let lang_confirmed = langs.len() == 1;
        Session {
            m,
            #[cfg(all(feature = "std", not(target_arch = "wasm32")))]
            t_start: std::time::Instant::now(),
            opt,
            langs,
            lang,
            lang_confirmed,
            language_probe_at: 0,
            stream: m.asr.stream(lang),
            h0: 0,
            stoks: Vec::new(),
            pending: Vec::new(),
            aud: Vec::new(),
            vf: Vec::new(),
            last_end: 0.0,
            aud0: 0,
            pos: 0,
            open0: 0,
            open: Vec::new(),
            full_at: 0,
            full_dirty: false,
            quiet: 0,
            vbuf: Vec::new(),
            vst: VadState::new(),
            v_on: false,
            spoke: false,
            eou: false,
            turn0: 0,
            gap: 0.0,
            ctx_len: 0,
            ended: true,
            ntok: 0,
            last_shown: String::new(),
            display_dirty: true,
            last_display_tokens: 0,
            stream_commit_at: 0,
            idle_trim_at: 0,
            finished: false,
            ev: Vec::new(),
            unfinished: false,
            open_ends: Vec::new(),
            prev_ends: Vec::new(),
        }
    }

    /// The current language's code (after `finish`: the one the session ended with).
    pub fn lang(&self) -> &str {
        self.m.code(self.lang)
    }

    /// Feed 16 kHz audio (any length); returns what changed.
    pub fn push(&mut self, x: &[f32]) -> Vec<Event> {
        let m = self.m;
        m.with_threads(|| self.push_here(x))
    }

    fn push_here(&mut self, x: &[f32]) -> Vec<Event> {
        if self.finished {
            return Vec::new();
        }
        self.pending.extend_from_slice(x);
        let n = self.pending.len() / FR as usize * FR as usize;
        let frames: Vec<f32> = self.pending.drain(..n).collect();
        for f in frames.chunks_exact(FR as usize) {
            self.frame(f);
        }
        core::mem::take(&mut self.ev)
    }

    /// End of audio: everything is frozen (the last `Commit`), then nothing more happens.
    pub fn finish(&mut self) -> Vec<Event> {
        let m = self.m;
        m.with_threads(|| self.finish_here())
    }

    fn finish_here(&mut self) -> Vec<Event> {
        if self.finished {
            return Vec::new();
        }
        if !self.pending.is_empty() {
            let rest = core::mem::take(&mut self.pending);
            self.frame(&rest);
        }
        self.finished = true;
        let tail = self.stream.finish();
        if !tail.is_empty() {
            self.display_dirty = true;
        }
        self.stoks.extend(tail);
        self.append_stream_words(f64::INFINITY);
        self.close_last();
        self.commit(true);
        self.stoks.clear();
        self.display_dirty = true;
        self.display();
        core::mem::take(&mut self.ev)
    }

    fn now(&self) -> Option<f64> {
        if let Some(c) = &self.opt.clock {
            return Some(c());
        }
        // std::time::Instant panics on wasm32-unknown-unknown: the browser passes its clock
        #[cfg(all(feature = "std", not(target_arch = "wasm32")))]
        return Some(self.t_start.elapsed().as_secs_f64());
        #[cfg(not(all(feature = "std", not(target_arch = "wasm32"))))]
        None
    }

    /// Words out with the given texts, timed by [`spans`] from `from` (s).
    fn out(&self, ws: &[W], texts: impl Iterator<Item = String>, from: f64) -> Vec<Word> {
        let f0 = self.aud0 / FR;
        // the given texts (capitals) on the words; Khmer words cut into timed syllables, Chinese into characters
        let mut ws: Vec<W> = ws
            .iter()
            .zip(texts)
            .map(|(w, text)| W {
                w: text,
                ..w.clone()
            })
            .collect();
        ws = units(ws, self.m.asr.langs[self.lang].units);
        let sp = spans(&ws, from, |f| {
            usize::try_from(f - f0)
                .ok()
                .and_then(|i| self.vf.get(i).copied())
        });
        ws.into_iter()
            .zip(sp)
            .map(|(w, (start, end))| Word {
                text: show_quotes(w.w, &self.m.asr.langs[self.lang]),
                start,
                end,
                join: w.join,
            })
            .collect()
    }

    fn stream_words(&self) -> Vec<W> {
        words(&self.m.asr.pieces, &self.stoks, self.h0 as f64 / SR as f64)
    }

    /// Frames [a, b) of the kept buffer, with their voiced flags. Clamped: at a sentence end the current frame's
    /// flag is not stored yet (it then counts as unvoiced).
    fn frames(&self, a: i64, b: i64) -> (&[f32], &[bool]) {
        let f0 = self.aud0 / FR;
        let (na, nv) = (self.aud.len() / FR as usize, self.vf.len());
        let (i, j) = ((a - f0) as usize, ((b - f0) as usize).min(na));
        (
            &self.aud[i * FR as usize..j * FR as usize],
            &self.vf[i.min(nv)..j.min(nv)],
        )
    }

    /// Samples [a, b) from the kept buffer.
    fn audio(&self, a: i64, b: i64) -> &[f32] {
        let lo = (a - self.aud0).clamp(0, self.aud.len() as i64) as usize;
        let hi = (b - self.aud0).clamp(lo as i64, self.aud.len() as i64) as usize;
        &self.aud[lo..hi]
    }

    /// Keep only the audio a re-decode can still need (open region + left context).
    fn trim(&mut self) {
        let keep = (self.open0 - CTX).max(0);
        let k = ((keep - self.aud0) / FR).max(0) as usize;
        let k = k.min(self.aud.len() / FR as usize);
        self.aud.drain(..k * FR as usize);
        self.vf.drain(..k.min(self.vf.len()));
        self.aud0 += k as i64 * FR;
        // stream tokens before that too, up to a word start (the words after it come out the same)
        let first = |t: &Token| self.h0 + t.frame as i64 * FR >= keep;
        let word = |t: &Token| {
            self.m
                .asr
                .pieces
                .get(t.id as usize)
                .is_some_and(|p| p.starts_with('▁'))
        };
        if let Some(j) = self
            .stoks
            .iter()
            .position(first)
            .and_then(|i| (1..=i).rev().find(|&j| word(&self.stoks[j])))
        {
            self.stoks.drain(..j);
            self.ntok = self.ntok.saturating_sub(j);
        }
    }

    /// A stream in the current language over a bounded recent audio window (language switch).
    fn new_stream(&mut self, _from: i64) {
        let from = self
            .aud0
            .max(self.open0 - self.ctx_len)
            .max(self.pos - LANGUAGE_PROBE_WINDOW);
        self.stream = self.m.asr.stream(self.lang);
        self.h0 = from;
        self.stoks.clear();
        self.display_dirty = true;
        if self.pos > from {
            let x = self.audio(from, self.pos).to_vec();
            self.stoks = self.stream.accept(&x);
        }
    }

    /// Capital after . ? ! (the re-decode sees the frozen sentence as left context and often continues it in
    /// lowercase).
    fn cap_first(&self, ws: &[W]) -> Vec<Word> {
        self.out(
            ws,
            ws.iter().enumerate().map(|(i, w)| {
                if i == 0 && self.ended {
                    cap(&w.w)
                } else {
                    w.w.clone()
                }
            }),
            self.last_end,
        )
    }

    /// Frozen words go out once (commit); the open region and the live tail on every change.
    fn display(&mut self) {
        if !self.display_dirty && self.last_display_tokens == self.stoks.len() {
            return;
        }
        self.display_dirty = false;
        self.last_display_tokens = self.stoks.len();
        // stream words after the last word the re-decode wrote (not after the audio it saw: if it wrote nothing for
        // the end, the stream's words stay)
        let o0 = self.open0 as f64 / SR as f64;
        let after = self.open.last().map_or(o0, |w| w.te + 0.04);
        let mut tw: Vec<W> = self
            .stream_words()
            .into_iter()
            .filter(|w| w.t >= after && w.t >= o0)
            .collect();
        // the full pass times a word earlier than the stream: the stream's copy of the re-decode's last words can pass
        // the time filter and show twice. Stream words that repeat the last open words (within 0.8 s) go
        if let Some(lw) = self.open.last() {
            let last: Vec<String> = self.open[self.open.len().saturating_sub(3)..]
                .iter()
                .map(|w| norm(&w.w))
                .collect();
            let (mut k, mut j) = (0, 0);
            while k < tw.len() && tw[k].t < lw.te + 0.8 {
                let Some(i) = last[j.min(last.len())..]
                    .iter()
                    .position(|w| *w == norm(&tw[k].w))
                else {
                    break;
                };
                j += i + 1;
                k += 1;
            }
            tw.drain(..k);
        }
        // the tail's first letter is capitalized as one string (the first word with a letter)
        let mut open = self.cap_first(&self.open);
        let from = open.last().map_or(self.last_end, |w| w.end as f64); // the tail goes on after the open words
        let mut tail: Vec<Word> = self.out(&tw, tw.iter().map(|w| w.w.clone()), from);
        if self.open.is_empty() && self.ended {
            if let Some(w) = tail
                .iter_mut()
                .find(|w| w.text.chars().any(|c| c.is_alphanumeric()))
            {
                w.text = cap(&w.text);
            }
        }
        // a pause the end-of-turn head says the speaker goes on after: "..." on the last word shown (no mark or a
        // plain full stop) until speech comes back; shown only, never committed
        let lang = &self.m.asr.langs[self.lang];
        if let Some(w) = if tail.is_empty() {
            open.last_mut()
        } else {
            tail.last_mut()
        }
        .filter(|w| self.unfinished && open_end(&w.text, lang))
        {
            w.text = close(&w.text, false, lang);
        }
        let mut key = String::new();
        for w in open
            .iter()
            .chain(
                [Word {
                    text: "\0".into(),
                    start: 0.0,
                    end: 0.0,
                    join: false,
                }]
                .iter(),
            )
            .chain(&tail)
        {
            key.push_str(&w.text);
            key.push(' ');
        }
        key.push_str(self.m.code(self.lang));
        if key != self.last_shown {
            self.last_shown = key;
            self.ev.push(Event::Partial { open, tail });
        }
    }

    /// Promote old streaming words after a bounded look-ahead. The stream decoder is incremental;
    /// keeping only the recent tail open lets continuous speech run indefinitely without requiring
    /// a synchronous full-context pass every few hundred milliseconds.
    fn commit_stream_prefix(&mut self) {
        if self.pos - self.open0 <= LIVE_STREAM_COMMIT_WINDOW
            || self.pos - self.stream_commit_at < SR
        {
            return;
        }
        self.stream_commit_at = self.pos;
        let cutoff = (self.pos - LIVE_REDECODE_WINDOW) as f64 / SR as f64;
        let after = self
            .open
            .last()
            .map_or(self.open0 as f64 / SR as f64, |word| word.te + 0.04);
        let extra: Vec<W> = self
            .stream_words()
            .into_iter()
            .filter(|word| word.t >= after && word.te < cutoff)
            .collect();
        self.open.extend(extra);
        let n = self.open.iter().take_while(|word| word.te < cutoff).count();
        if n == 0 {
            return;
        }
        let cut = if n < self.open.len() {
            ((self.open[n - 1].te + self.open[n].t) * 0.5 * SR as f64).round() as i64
        } else {
            ((self.open[n - 1].te + 0.08) * SR as f64).round() as i64
        };
        self.freeze(n, cut, CTX);
    }

    /// Bound retained audio even during long silence or speech that the active model cannot
    /// recognize. The stream encoder itself keeps only its recurrent state and a short EOU tail.
    fn trim_unrecognized_audio(&mut self) {
        if self.pos - self.idle_trim_at < SR
            || self.pos - self.aud0 <= 30 * SR
            || !self.open.is_empty()
        {
            return;
        }
        self.idle_trim_at = self.pos;
        if !self.stream_words().is_empty() {
            return;
        }
        let keep = (self.pos - LIVE_REDECODE_WINDOW).max(self.aud0);
        let drop_frames = (keep - self.aud0) / FR;
        if drop_frames <= 0 {
            return;
        }
        let drop_samples = (drop_frames * FR) as usize;
        self.aud.drain(..drop_samples);
        self.vf.drain(..drop_frames as usize);
        self.aud0 += drop_frames * FR;
        self.open0 = self.aud0;
        self.ctx_len = 0;
        self.turn0 = self.aud0;
        self.last_end = self.aud0 as f64 / SR as f64;
        self.full_at = self.pos;
        self.full_dirty = false;
        self.lang_confirmed = false;
        self.language_probe_at = self.pos;
        self.stream_commit_at = self.pos;
        self.new_stream(self.aud0);
        self.display_dirty = true;
    }

    /// Commit the last completed full-context hypothesis before another pass would exceed the
    /// bounded live window. The capture worker must never synchronously decode an ever-growing
    /// open utterance.
    fn prepare_live_window(&mut self) {
        let window_start = self.open0 - self.ctx_len;
        if self.pos - window_start > LIVE_REDECODE_WINDOW && !self.open.is_empty() {
            self.freeze(self.open.len(), self.full_at, CTX);
        }
    }

    fn redecode(&mut self) {
        // left context, by how the last sentence was cut: none after an end of utterance, 1 s after a dot inside a
        // re-decode, 4 s after a forced cut mid-sentence
        let earliest = self.aud0.max(self.open0 - self.ctx_len);
        let scan_languages = !self.lang_confirmed
            || self.quiet >= LANGUAGE_SCAN_PAUSE
            || self.pos - self.language_probe_at >= LANGUAGE_SCAN_INTERVAL;
        let window = if scan_languages {
            LANGUAGE_PROBE_WINDOW
        } else {
            LIVE_REDECODE_WINDOW
        };
        let rolling_start = (self.pos - window).max(0);
        let a = earliest.max(rolling_start) / FR;
        let b = self.pos / FR; // frames (cuts and the buffer are frame aligned)
        if b * FR - self.open0 < SR / 5 {
            return;
        }
        let (x, map) = {
            let (fr, v) = self.frames(a, b);
            compress(fr, v, a)
        };
        if map.is_empty() {
            return;
        }
        let t0 = self.now();
        // The language probe and the active-language correction window are both bounded.
        let languages = if scan_languages {
            self.langs.as_slice()
        } else {
            core::slice::from_ref(&self.lang)
        };
        let (tk, picked) = self.m.full(&x, languages, self.opt.beam, true);
        if scan_languages {
            self.language_probe_at = self.pos;
        }
        if let Some(l) = picked {
            if l != self.lang {
                // The model picked another language: the stream follows.
                self.lang = l;
                self.new_stream(self.open0);
                self.ev.push(Event::Language(self.m.code(l).into()));
            }
            self.lang_confirmed = true;
        }
        let secs = match (t0, self.now()) {
            (Some(a), Some(b)) => b - a,
            _ => x.len() as f64 / SR as f64 * self.opt.decode_rtf as f64,
        };
        self.gap = 2.0 * secs * SR as f64;
        // output frames are 40 ms = one input frame: back to the original timeline
        let tk: Vec<Token> = tk
            .iter()
            .map(|t| Token {
                frame: map[(t.frame as usize).min(map.len() - 1)] as u32,
                ..*t
            })
            .collect();
        let all = words(&self.m.asr.pieces, &tk, 0.0);
        let prev = core::mem::take(&mut self.open);
        // the left context's own words are dropped
        let o0 = self.open0 as f64 / SR as f64 - 0.02;
        let open: Vec<W> = all.into_iter().filter(|w| w.t >= o0).collect();
        // a re-decode never takes words away: if it wrote fewer words than the last one, the earlier words before its
        // first word stay
        let first_new = open.first().map_or(f64::INFINITY, |w| w.t - 0.1);
        let mut keep: Vec<W> = prev.into_iter().filter(|w| w.te < first_new).collect();
        keep.extend(open);
        let open = keep;
        let ends = open
            .iter()
            .filter(|w| is_end(&w.w, &self.m.asr.langs[self.lang]))
            .map(|w| (w.te, norm(&w.w)))
            .collect();
        self.prev_ends = core::mem::replace(&mut self.open_ends, ends);
        self.open = open;
        self.display_dirty = true;
        self.full_at = b * FR;
        self.full_dirty = false;
        self.ntok = self.stoks.len();
        self.commit(false);
    }

    /// The first n open words are final; the open region restarts at sample `cut`, with `ctx` samples of left context.
    fn freeze(&mut self, n: usize, cut: i64, ctx: i64) {
        if n == 0 {
            return;
        }
        self.display_dirty = true;
        let mut ws = self.open[..n].to_vec();
        if self.ended {
            ws[0].w = cap(&ws[0].w);
        }
        let ws = balance_quotes(ws);
        let words = self.out(&ws, ws.iter().map(|w| w.w.clone()), self.last_end);
        if let Some(w) = words.last() {
            self.last_end = w.end as f64;
        }
        self.ev.push(Event::Commit(words));
        self.ended = is_end(&self.open[n - 1].w, &self.m.asr.langs[self.lang]);
        let b = (cut as f64 / FR as f64).round() as i64 * FR;
        self.open.drain(..n);
        self.open0 = b;
        self.ctx_len = ctx;
        self.trim();
    }

    fn commit(&mut self, all: bool) {
        let ws = &self.open;
        if all {
            self.freeze(ws.len(), self.pos, 0);
            return;
        }
        let at = |j: usize| ((ws[j].te + ws[j + 1].t) / 2.0 * SR as f64).round() as i64;
        // a sentence end that the next sentence has already followed, once the re-decode heard SURE of audio after it
        // and the one before wrote it there too (one over a short stretch can end a sentence at a pause that more
        // audio shows to go on; the open text is on screen either way)
        if let Some(j) = (0..ws.len().saturating_sub(1))
            .rev()
            .find(|&j| is_end(&ws[j].w, &self.m.asr.langs[self.lang]))
        {
            let heard = (self.full_at as f64 / SR as f64 - ws[j].te) >= SURE;
            let confirmed = self
                .prev_ends
                .iter()
                .any(|(te, w)| (te - ws[j].te).abs() < 0.12 && *w == norm(&ws[j].w));
            if heard && confirmed {
                let cut = at(j);
                self.freeze(j + 1, cut, SR);
                return;
            }
        }
        // A tentative punctuation mark must not disable the hard live-window bound.
        if self.pos - self.open0 + self.ctx_len > LIVE_REDECODE_WINDOW && ws.len() > 1 {
            self.freeze(ws.len(), self.full_at, CTX);
        }
    }

    /// The sentence is over (end of utterance): freeze the open text, words the re-decode did not give taken from the
    /// stream; a dot is added if the model wrote none.
    fn append_stream_words(&mut self, limit: f64) {
        let o0 = self.open0 as f64 / SR as f64;
        let after = self.open.last().map_or(o0, |word| word.te + 0.04);
        let extra: Vec<W> = self
            .stream_words()
            .into_iter()
            .filter(|word| word.t >= after && word.t >= o0 && word.te < limit)
            .collect();
        self.open.extend(extra);
    }

    fn end_sentence(&mut self) {
        // A confirmed pause is the sentence boundary: reconcile the open stream
        // tail against the bounded active-language context before committing it.
        // This is intentionally event-driven, not a timed session rollover.
        if self.full_dirty {
            self.prepare_live_window();
            self.redecode();
        }
        let p0 = self.pos - self.quiet * FR; // where the pause began
        let lim = p0 as f64 / SR as f64 + 0.5;
        self.append_stream_words(lim);
        self.spoke = false;
        self.unfinished = false;
        self.turn0 = self.pos;
        let Some(last) = self.open.last_mut() else {
            return;
        };
        if !is_end(&last.w, &self.m.asr.langs[self.lang]) {
            last.w = format!(
                "{}{}",
                trim_trail(&last.w, &self.m.asr.langs[self.lang]),
                end_mark(&self.m.asr.langs[self.lang])
            );
        }
        self.freeze(self.open.len(), self.pos - FR, 0);
    }

    /// End of audio with the last sentence open: if it ends with no mark or a plain full stop, the end-of-turn head
    /// (on the turn with at least 0.24 s of silence after it, as it hears a pause) decides: the speaker had finished,
    /// a full stop (kept, or added); they were cut off mid-thought, "..." (the model writes a full stop on cut-off
    /// speech too: the audio it decodes ends in silence). ? ! and "..." stay. Without the head the text stays.
    fn close_last(&mut self) {
        let lang = &self.m.asr.langs[self.lang];
        if self.open.last().is_none_or(|w| !open_end(&w.w, lang)) {
            return;
        }
        let Some(p) = self.stream.eou_probability() else {
            return;
        };
        self.ev.push(Event::Eou {
            at: self.pos as f32 / SR as f32,
            p,
        });
        if let Some(last) = self.open.last_mut() {
            last.w = close(&last.w, p > 0.5, &self.m.asr.langs[self.lang]);
        }
    }

    /// One 40 ms frame (the last one of the audio may be shorter; it is zero padded).
    fn frame(&mut self, fr: &[f32]) {
        let mut f = vec![0.0; FR as usize];
        f[..fr.len()].copy_from_slice(fr);
        self.aud.extend_from_slice(&f);
        self.pos += FR;
        let new = self.stream.accept(fr);
        if !new.is_empty() {
            self.display_dirty = true;
        }
        self.stoks.extend(new);
        // Silero, 32 ms chunks; speech from p > 0.5 until p < 0.35
        self.vbuf.extend_from_slice(&f);
        while self.vbuf.len() >= CHUNK {
            let p = self.m.vad.chunk(&mut self.vst, &self.vbuf[..CHUNK]);
            self.vbuf.drain(..CHUNK);
            self.v_on = p > 0.5 || (self.v_on && p > 0.35);
        }
        let voiced = self.v_on;
        // end of utterance: the end-of-turn head at 0.24 s of silence (it was trained on 0-0.5 s of silence after the
        // speech), from a second pass over the turn so far (<= 30 s); ended at P > 0.5, frozen at 0.48 s of silence so
        // the re-decode hears the word's end (speech before that cancels it); a "no" is asked again at 0.48 s; or
        // after 3 s of silence anyway (without the head: 1.6 s)
        if voiced {
            if !self.spoke && !self.lang_confirmed {
                self.language_probe_at = self.pos;
            }
            self.spoke = true;
            self.eou = false;
            self.unfinished = false;
        } else if self.spoke {
            let q = self.quiet + 1;
            self.quiet = q; // end_sentence reads where the pause began
            let head = self.m.asr.has_head();
            if head && q == 6 {
                if let Some(p) = self.stream.eou_probability() {
                    self.ev.push(Event::Eou {
                        at: self.pos as f32 / SR as f32,
                        p,
                    });
                    if p > 0.5 {
                        self.eou = true;
                    } else {
                        self.unfinished = true;
                    }
                }
            } else if head && q == 12 {
                // a "not done" at 0.24 s is asked again on the longer silence (still inside the head's 0-0.5 s)
                let mut end = self.eou;
                if !end {
                    if let Some(p) = self.stream.eou_probability() {
                        self.ev.push(Event::Eou {
                            at: self.pos as f32 / SR as f32,
                            p,
                        });
                        end = p > 0.5;
                        self.unfinished = !end;
                    }
                }
                self.eou = false;
                if end {
                    self.end_sentence();
                }
            } else if q == if head { 75 } else { 40 } {
                self.end_sentence();
            }
            self.quiet = q - 1;
        }
        self.quiet = if voiced { 0 } else { self.quiet + 1 };
        self.vf.push(voiced);
        if voiced {
            self.full_dirty = true;
        }
        if self.stoks.len() > self.ntok {
            self.full_dirty = true; // the stream heard something even if the VAD did not say so
        }
        // Streaming recognition remains incremental during speech. Full-context re-decodes run only
        // after a meaningful pause; their input is bounded and the capture queue can absorb the work.
        let language_probe_due =
            !self.lang_confirmed && self.pos - self.language_probe_at >= LANGUAGE_PROBE_WINDOW;
        let language_rescan_due = self.lang_confirmed
            && (self.quiet >= LANGUAGE_SCAN_PAUSE
                || self.pos - self.language_probe_at >= LANGUAGE_SCAN_INTERVAL);
        if self.full_dirty
            && (self.pos - self.full_at) as f64 >= self.gap
            && (language_probe_due || language_rescan_due)
        {
            self.prepare_live_window();
            self.redecode();
        }
        self.commit_stream_prefix();
        self.trim_unrecognized_audio();
        self.display();
    }
}

/// What a full pass sees of frames starting at frame `a`: silence before the first speech cut to 1 s, pauses over
/// 1.6 s to 0.8 + 0.8 s (Silero can mark speech ~0.5 s late; ~2 s of leading silence made the model write nothing for a
/// whole sentence), and 0.8 s of silence after. Returns the audio and the original frame of each kept frame.
pub(crate) fn compress(fr: &[f32], v: &[bool], a: i64) -> (Vec<f32>, Vec<i64>) {
    let n = fr.len() / FR as usize;
    let voiced = |i: usize| v.get(i).copied().unwrap_or(false);
    let first = (0..n).find(|&i| voiced(i));
    let mut keep = Vec::new();
    let mut i = 0;
    while i < n {
        if voiced(i) {
            keep.push(i);
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n && !voiced(j) {
            j += 1;
        }
        let lead = first.is_none_or(|f| i < f);
        for k in i..j {
            let ok = if lead {
                j - k <= 25
            } else {
                j - i <= 40 || k - i < 20 || j - k <= 20
            };
            if ok || (j == n && k - i < 20) {
                keep.push(k);
            }
        }
        i = j;
    }
    let mut x = Vec::with_capacity(keep.len() * FR as usize + TAIL);
    for &k in &keep {
        x.extend_from_slice(&fr[k * FR as usize..(k + 1) * FR as usize]);
    }
    x.resize(x.len() + TAIL, 0.0);
    (x, keep.into_iter().map(|k| a + k as i64).collect())
}

/// Index j of the longest gap between word j and j + 1.
pub(crate) fn longest_pause(ws: &[W]) -> Option<usize> {
    let mut best = None;
    let mut g = 0.0;
    for j in 0..ws.len().saturating_sub(1) {
        let d = ws[j + 1].t - ws[j].te;
        if d > g {
            g = d;
            best = Some(j);
        }
    }
    best
}

/// A last word the end-of-turn head may still close: no . ? ! or a plain full stop (not "..."). Not Khmer: its chat
/// style has no mark at the end of a message (and no "...").
pub(crate) fn open_end(w: &str, lang: &crate::model::LangInfo) -> bool {
    lang.code != "km" && (!is_end(w, lang) || (w.ends_with(end_mark(lang)) && !w.ends_with("...")))
}

/// The last word of the audio closed: a full stop if the speaker had finished, else "..." (a full stop taken off).
pub(crate) fn close(w: &str, finished: bool, lang: &crate::model::LangInfo) -> String {
    let base = trim_trail(w.trim_end_matches(end_mark(lang)), lang);
    if finished {
        format!("{base}{}", end_mark(lang))
    } else {
        format!("{base}...")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::LangInfo;

    /// The end-of-turn rules' marks: no mark or a plain full stop is closed ("..." or the full stop); ? ! "..." stay;
    /// Khmer is never closed.
    #[test]
    fn closing_marks() {
        let (ru, km) = (
            LangInfo::new("ru"),
            LangInfo {
                full_stop: '។',
                ..LangInfo::new("km")
            },
        );
        for w in ["идея", "идея.", "идея,", "идея;"] {
            assert!(open_end(w, &ru), "{w}");
            assert_eq!(close(w, false, &ru), "идея...", "{w}");
            assert_eq!(close(w, true, &ru), "идея.", "{w}");
        }
        for w in ["идея?", "идея!", "идея...", "идея…", "«идея?»"] {
            assert!(!open_end(w, &ru), "{w}");
        }
        for w in ["ទៅ", "ទៅ។"] {
            assert!(!open_end(w, &km), "{w}");
        }
    }
}
