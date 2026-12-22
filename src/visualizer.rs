//! Turns recent audio into the levels the visualisers draw.

use std::f32::consts::PI;

/// Samples analysed per spectrum (a power of two).
pub const WINDOW: usize = 2048;

/// In-place radix-2 FFT of `re`/`im` (length a power of two).
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);
    // Bit-reversal permutation.
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -2. * PI / len as f32;
        let (step_re, step_im) = (angle.cos(), angle.sin());
        for start in (0..n).step_by(len) {
            let (mut w_re, mut w_im) = (1f32, 0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (t_re, t_im) = (re[b] * w_re - im[b] * w_im, re[b] * w_im + im[b] * w_re);
                re[b] = re[a] - t_re;
                im[b] = im[a] - t_im;
                re[a] += t_re;
                im[a] += t_im;
                (w_re, w_im) = (w_re * step_re - w_im * step_im, w_re * step_im + w_im * step_re);
            }
        }
        len <<= 1;
    }
}

/// Lowest and highest frequencies shown. Most of what the ear follows in
/// music sits between these; going higher leaves the top bars empty.
const LOW_HZ: f32 = 50.;
const HIGH_HZ: f32 = 10_000.;
/// Bars below this read from the longer bass transform, which can tell low notes apart.
const BASS_HZ: f32 = 100.;
/// How strongly bars are smoothed over time, 0..1. Higher is calmer.
const NOISE_REDUCTION: f32 = 0.77;

/// Where one bar gets its level from.
#[derive(Clone, Copy)]
struct Bar {
    /// Read the bass transform (twice as long) rather than the main one.
    bass: bool,
    /// First and last frequency bins, inclusive.
    bins: (usize, usize),
    /// Gain for this bar: boosts higher frequencies, which carry less energy.
    gain: f32,
}

/// Turns audio into bar levels the way good bar visualisers do: a longer
/// transform for bass, bars spaced by pitch, a boost for higher bars, levels
/// that jump up at once and fall under gravity, and automatic sensitivity
/// so quiet and loud music both fill the height.
pub struct Analyzer {
    rate: u32,
    bars: Vec<Bar>,
    /// Levels on screen, 0.0..=1.0.
    levels: Vec<f32>,
    /// Per bar: its level before blending (what a fall is judged against),
    /// the level it is falling from, how long it has been falling, and the
    /// running sum used for smoothing.
    before: Vec<f32>,
    peak: Vec<f32>,
    fall: Vec<f32>,
    memory: Vec<f32>,
    /// Automatic gain, and whether it is still in its quick first ramp.
    sensitivity: f32,
    settling: bool,
    /// Less smoothing and a faster fall, for styles that should snap to the beat.
    quick: bool,
}

impl Analyzer {
    pub fn new(bars: usize) -> Self {
        Self {
            rate: 0,
            bars: Vec::new(),
            levels: vec![0.; bars],
            before: vec![0.; bars],
            peak: vec![0.; bars],
            fall: vec![0.; bars],
            memory: vec![0.; bars],
            sensitivity: 1.,
            settling: true,
            quick: false,
        }
    }

    /// Switch between the calm response and the quick one.
    pub fn set_quick(&mut self, quick: bool) {
        self.quick = quick;
    }

    pub fn levels(&self) -> &[f32] {
        &self.levels
    }

    /// Work out which bins feed which bar for this sample rate.
    fn plan(&mut self, rate: u32) {
        let count = self.levels.len();
        let high = HIGH_HZ.min(rate as f32 / 2. - 1.);
        let edge = |n: usize| LOW_HZ * (high / LOW_HZ).powf(n as f32 / count as f32);
        let mut bars: Vec<Bar> = Vec::with_capacity(count);
        for n in 0..count {
            let bass = edge(n) < BASS_HZ;
            let length = if bass { WINDOW * 2 } else { WINDOW };
            let bin = |hz: f32| ((hz / rate as f32 * length as f32) as usize).clamp(1, length / 2 - 1);
            let mut first = bin(edge(n));
            // Each bar gets bins of its own: never the same ones as the bar before
            // (when both read the same transform).
            if let Some(previous) = bars.last().filter(|b| b.bass == bass) {
                first = first.max(previous.bins.1 + 1);
            }
            let last = bin(edge(n + 1)).max(first).min(length / 2 - 1);
            let first = first.min(last);
            let width = (last - first + 1) as f32;
            // A full-scale tone peaks at length / 4 after the Hann window.
            let gain = edge(n + 1).powf(0.85) / (length as f32).log2() / width / (length as f32 / 4.) * 0.6;
            bars.push(Bar { bass, bins: (first, last), gain });
        }
        self.bars = bars;
        self.rate = rate;
    }

    /// Magnitudes of the newest `length` samples (zero-padded at the front if short).
    fn magnitudes(samples: &[f32], length: usize) -> Vec<f32> {
        let have = samples.len().min(length);
        let recent = &samples[samples.len() - have..];
        let mut re = vec![0.; length];
        for (i, sample) in recent.iter().enumerate() {
            let at = length - have + i;
            // A Hann window keeps a steady tone from smearing across bars.
            re[at] = sample * (0.5 - 0.5 * (2. * PI * at as f32 / (length - 1) as f32).cos());
        }
        let mut im = vec![0.; length];
        fft(&mut re, &mut im);
        (0..length / 2).map(|k| re[k].hypot(im[k])).collect()
    }

    /// Advance one frame. `samples` is the newest audio (empty when nothing
    /// plays, which lets the bars fall away), `seconds` the time since the last frame.
    pub fn step(&mut self, samples: &[f32], rate: u32, seconds: f32) -> &[f32] {
        let silent = rate == 0 || samples.iter().all(|s| *s == 0.);
        let mut raw = vec![0.; self.levels.len()];
        if !silent {
            if rate != self.rate || self.bars.len() != self.levels.len() {
                self.plan(rate);
            }
            let bass = Self::magnitudes(samples, WINDOW * 2);
            let main = Self::magnitudes(samples, WINDOW);
            for (value, bar) in raw.iter_mut().zip(&self.bars) {
                let bins = if bar.bass { &bass } else { &main };
                *value = bins[bar.bins.0..=bar.bins.1].iter().sum::<f32>() * bar.gain * self.sensitivity;
            }
        }

        // Everything is tuned for about 66 frames a second; scale for the real rate.
        let frames = (1. / seconds.clamp(1. / 240., 1. / 10.)) / 66.;
        let per_frame = 1. / frames;
        // Quick keeps much less of the previous frames and drops sooner.
        let (calm, drop) = if self.quick { (0.5, 0.05) } else { (NOISE_REDUCTION, 0.028) };
        let gravity = per_frame.powf(2.5) * 2. / calm;
        let carry = calm / per_frame.powf(0.1);
        let mut overshoot = false;
        for n in 0..raw.len() {
            let mut value = raw[n];
            // Falling: follow a curve that speeds up, like something dropped.
            if value < self.before[n] {
                value = (self.peak[n] * (1. - self.fall[n] * self.fall[n] * gravity)).max(0.);
                self.fall[n] += drop;
            } else {
                self.peak[n] = value;
                self.fall[n] = 0.;
            }
            self.before[n] = value;
            // Blend in what came before, which steadies flicker.
            value += self.memory[n] * carry;
            self.memory[n] = value;
            overshoot |= value > 1.;
            self.levels[n] = value.min(1.);
        }
        // Sensitivity: back off quickly when bars hit the top, creep up otherwise.
        if overshoot {
            self.sensitivity *= 1. - 0.02 * per_frame;
            self.settling = false;
        } else if !silent {
            self.sensitivity *= 1. + 0.001 * per_frame;
            if self.settling {
                self.sensitivity *= 1. + 0.1 * per_frame;
            }
        }
        &self.levels
    }
}

/// A smooth curve through `levels`: neighbours are blended a little, then
/// `detail` points are placed along each span with a Catmull-Rom spline.
/// `closed` joins the end back to the start (for rings).
pub fn curve(levels: &[f32], detail: usize, closed: bool) -> Vec<f32> {
    let n = levels.len();
    if n < 3 || detail == 0 {
        return levels.to_vec();
    }
    let at = |i: isize| -> f32 {
        if closed { levels[i.rem_euclid(n as isize) as usize] } else { levels[i.clamp(0, n as isize - 1) as usize] }
    };
    // Soften single-band spikes so the line flows instead of zig-zagging.
    let soft: Vec<f32> = (0..n as isize).map(|i| 0.25 * at(i - 1) + 0.5 * at(i) + 0.25 * at(i + 1)).collect();
    let soft_at = |i: isize| -> f32 {
        if closed { soft[i.rem_euclid(n as isize) as usize] } else { soft[i.clamp(0, n as isize - 1) as usize] }
    };
    let spans = if closed { n } else { n - 1 };
    let mut out = Vec::with_capacity(spans * detail + 1);
    for span in 0..spans as isize {
        let (p0, p1, p2, p3) = (soft_at(span - 1), soft_at(span), soft_at(span + 1), soft_at(span + 2));
        for step in 0..detail {
            let t = step as f32 / detail as f32;
            let value = 0.5
                * (2. * p1
                    + (p2 - p0) * t
                    + (2. * p0 - 5. * p1 + 4. * p2 - p3) * t * t
                    + (3. * p1 - p0 - 3. * p2 + p3) * t * t * t);
            out.push(value.clamp(0., 1.));
        }
    }
    if !closed {
        out.push(soft[n - 1].clamp(0., 1.));
    }
    out
}

/// Bars drawn with block characters, `rows` lines tall, top line first.
///
/// Each bar is two characters wide with a one-character gap, and its top is
/// drawn in eighths of a row, so heights move smoothly. Every bar keeps a
/// thin base line even in silence, so the row of bars is always visible.
pub fn ascii_bars(levels: &[f32], rows: usize) -> Vec<String> {
    const BLOCKS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    (0..rows)
        .map(|row| {
            // Row 0 is the top; each row covers 1/rows of the height.
            let floor = (rows - 1 - row) as f32;
            let mut line = String::with_capacity(levels.len() * 9);
            for (n, level) in levels.iter().enumerate() {
                let eighths = ((level * rows as f32 - floor).clamp(0., 1.) * 8.).round() as usize;
                let block = BLOCKS[if row == rows - 1 { eighths.max(1) } else { eighths }];
                line.push(block);
                line.push(block);
                if n + 1 < levels.len() {
                    line.push(' ');
                }
            }
            line
        })
        .collect()
}

/// A waveform drawn as a connected line of plain characters, `rows` lines
/// tall, top line first: `-` where it runs level, `/` and `\` where it climbs
/// or falls, and `|` filling any rows it jumps across.
pub fn ascii_wave(wave: &[f32], rows: usize) -> Vec<String> {
    if rows == 0 {
        return Vec::new();
    }
    let row_of = |v: f32| ((1. - (v.clamp(-1., 1.) * 0.5 + 0.5)) * (rows - 1) as f32).round() as usize;
    let mut grid = vec![vec![' '; wave.len()]; rows];
    let mut previous: Option<usize> = None;
    for (column, &value) in wave.iter().enumerate() {
        let row = row_of(value);
        match previous {
            None => grid[row][column] = '-',
            Some(before) if before == row => grid[row][column] = '-',
            // Rows count downwards, so a smaller row is higher up.
            Some(before) if row < before => {
                grid[row][column] = '/';
                (row + 1..before).for_each(|r| grid[r][column] = '|');
            }
            Some(before) => {
                grid[row][column] = '\\';
                (before + 1..row).for_each(|r| grid[r][column] = '|');
            }
        }
        previous = Some(row);
    }
    grid.into_iter().map(|line| line.into_iter().collect()).collect()
}

/// The waveform an oscilloscope would show, for tests: one steady layer.
#[cfg(test)]
pub fn scope(samples: &[f32], points: usize) -> Vec<f32> {
    scope_layer(samples, points, 2048, 0, 48, true)
}

/// One waveform for the Wave style: `span` samples ending `back` samples
/// before the newest, as `points` values around zero.
///
/// Raw audio of a full band is a jagged scribble, so the sound is first
/// averaged over `blur` samples: a long blur leaves the slow shape of the
/// bass, a short one keeps more of the detail. With `lock` the stretch starts
/// where that shape crosses zero going up, so a steady note stands still.
pub fn scope_layer(samples: &[f32], points: usize, span: usize, back: usize, blur: usize, lock: bool) -> Vec<f32> {
    let blur = blur.max(1);
    let need = span * 2 + blur + back;
    if points == 0 || span == 0 || samples.len() < need {
        return vec![0.; points];
    }
    let end = samples.len() - back;
    let recent = &samples[end - (span * 2 + blur)..end];
    // Running sums make every average a subtraction.
    let mut sums = Vec::with_capacity(recent.len() + 1);
    sums.push(0.);
    for sample in recent {
        sums.push(sums[sums.len() - 1] + *sample as f64);
    }
    let smooth = |i: usize| ((sums[i + blur] - sums[i]) / blur as f64) as f32;
    let mut start = if lock { 0 } else { span };
    if lock {
        let mut before = smooth(0);
        for i in 1..span {
            let now = smooth(i);
            if before <= 0. && now > 0. {
                start = i;
                break;
            }
            before = now;
        }
    }
    let wave: Vec<f32> = (0..points).map(|i| smooth(start + i * span / points)).collect();
    // A last light pass across neighbouring points takes off the fine ripple.
    (0..points)
        .map(|i| {
            let (from, to) = (i.saturating_sub(2), (i + 3).min(points));
            wave[from..to].iter().sum::<f32>() / (to - from) as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run the analyser on a steady signal for a while, as playback would.
    fn settle(analyzer: &mut Analyzer, samples: &[f32], frames: usize) -> Vec<f32> {
        for _ in 0..frames {
            analyzer.step(samples, 44_100, 1. / 60.);
        }
        analyzer.levels().to_vec()
    }

    fn long_tone(hz: f32, amplitude: f32) -> Vec<f32> {
        (0..WINDOW * 2).map(|i| amplitude * (2. * PI * hz * i as f32 / 44_100.).sin()).collect()
    }

    #[test]
    fn a_tone_lights_its_own_bar() {
        let mut analyzer = Analyzer::new(24);
        let levels = settle(&mut analyzer, &long_tone(1000., 0.5), 240);
        let loudest = (0..24).max_by(|&a, &b| levels[a].total_cmp(&levels[b])).unwrap();
        // 1 kHz is ln(1000/50) / ln(10000/50) = 56.5% of the way up 24 bars.
        assert_eq!(loudest, 13);
        assert!(levels[2] < 0.2 && levels[22] < 0.2, "far bars stay low: {levels:?}");
    }

    #[test]
    fn sensitivity_fills_the_height_for_quiet_and_loud() {
        for amplitude in [0.02, 0.9] {
            let mut analyzer = Analyzer::new(24);
            let levels = settle(&mut analyzer, &long_tone(440., amplitude), 600);
            let top = levels.iter().fold(0f32, |m, v| m.max(*v));
            assert!(top > 0.7 && top <= 1., "amplitude {amplitude} peaks at {top}");
        }
    }

    #[test]
    fn low_notes_get_separate_bars() {
        // 55 Hz and 82 Hz (two bass notes) must not peak in the same bar.
        let peak = |hz: f32| {
            let mut analyzer = Analyzer::new(48);
            let levels = settle(&mut analyzer, &long_tone(hz, 0.5), 240);
            (0..48).max_by(|&a, &b| levels[a].total_cmp(&levels[b])).unwrap()
        };
        assert!(peak(55.) < peak(82.));
    }

    #[test]
    fn bars_fall_away_in_silence() {
        let mut analyzer = Analyzer::new(24);
        settle(&mut analyzer, &long_tone(1000., 0.5), 240);
        let mut heights = Vec::new();
        for _ in 0..90 {
            heights.push(analyzer.step(&[], 0, 1. / 60.)[13]);
        }
        assert!(heights.windows(2).all(|w| w[1] <= w[0]), "never rises in silence");
        assert!(heights[89] < 0.01, "gone within a second and a half: {}", heights[89]);
        assert!(heights[10] > heights[89]);
    }

    #[test]
    fn silence_and_short_input_are_flat() {
        let mut analyzer = Analyzer::new(8);
        assert_eq!(settle(&mut analyzer, &vec![0.; WINDOW], 10), vec![0.; 8]);
    }

    #[test]
    fn curve_is_dense_gentle_and_in_range() {
        let spiky = [0., 1., 0., 1., 0., 1., 0., 0.];
        let open = curve(&spiky, 8, false);
        assert_eq!(open.len(), 7 * 8 + 1);
        let closed = curve(&spiky, 8, true);
        assert_eq!(closed.len(), 8 * 8);
        for values in [&open, &closed] {
            assert!(values.iter().all(|v| (0. ..=1.).contains(v)));
            // No jump between neighbouring points is anywhere near a full band step.
            let biggest = values.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
            assert!(biggest < 0.15, "largest step {biggest}");
        }
        assert_eq!(curve(&[0.3, 0.6], 8, false), [0.3, 0.6]);
    }

    #[test]
    fn draws_ascii() {
        // Two characters per bar, a gap between bars, and a base line under a silent bar.
        assert_eq!(ascii_bars(&[0., 0.5, 1.], 2), ["      ██", "▁▁ ██ ██"]);
        assert_eq!(ascii_bars(&[0.25], 2), ["  ", "▄▄"]);
        assert_eq!(ascii_wave(&[1., 0., -1.], 3), ["-  ", " \\ ", "  \\"]);
        // A jump across rows is joined up, so the line has no gaps.
        assert_eq!(ascii_wave(&[1., -1., 1.], 4), ["- /", " ||", " ||", " \\ "]);
        assert_eq!(ascii_wave(&[0., 0.], 3), ["  ", "--", "  "]);
    }

    #[test]
    fn scope_is_flat_for_silence_and_short_input() {
        assert_eq!(scope(&vec![0.; 8192], 64), vec![0.; 64]);
        assert_eq!(scope(&[0.5; 100], 64), vec![0.; 64]);
    }

    #[test]
    fn scope_holds_a_steady_note_still() {
        // The same tone captured at two different moments draws the same shape.
        let tone = |shift: usize| -> Vec<f32> {
            (0..8192).map(|i| ((i + shift) as f32 * 220. * std::f32::consts::TAU / 44_100.).sin() * 0.5).collect()
        };
        let (a, b) = (scope(&tone(0), 128), scope(&tone(57), 128));
        assert_eq!(a.len(), 128);
        assert!(a.iter().all(|v| v.abs() <= 1.));
        assert!(a.iter().any(|v| v.abs() > 0.2), "the wave should be clearly visible");
        let apart = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0., f32::max);
        assert!(apart < 0.08, "shapes differ by {apart}");
    }

    #[test]
    fn quick_response_falls_faster() {
        let after = |quick: bool| {
            let mut analyzer = Analyzer::new(24);
            analyzer.set_quick(quick);
            settle(&mut analyzer, &long_tone(1000., 0.5), 600);
            let top = analyzer.levels().iter().cloned().fold(0., f32::max);
            for _ in 0..6 {
                analyzer.step(&[], 0, 1. / 60.);
            }
            analyzer.levels().iter().cloned().fold(0., f32::max) / top
        };
        assert!(after(true) < after(false) * 0.8, "quick {} calm {}", after(true), after(false));
    }
}
