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

/// How tall each bar of the ASCII bars is, in eighths of a row, as block
/// characters step. `rows` rows are full height. Every bar keeps a thin base
/// line even in silence, so the row of bars is always visible.
pub fn ascii_bars(levels: &[f32], rows: usize) -> Vec<usize> {
    levels.iter().map(|level| ((level.clamp(0., 1.) * rows as f32 * 8.).round() as usize).max(1)).collect()
}

/// A grid of character cells, all the same whole number of screen pixels in
/// size. Drawn as shapes in these cells, the ASCII styles look the same
/// everywhere; as text they would depend on which characters a font has. The
/// usual one on Windows lacks most block characters, and the stand-ins from
/// another font have another width, which pushed the bars about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellGrid {
    pub cell: (i32, i32),
    /// Where the first cell starts, so that the grid is in the middle.
    pub origin: (i32, i32),
}

impl CellGrid {
    /// The largest grid of `columns` by `rows` cells that fits in `width` by
    /// `height` screen pixels. A cell is 0.6 as wide as it is high, like type.
    pub fn fit(width: f32, height: f32, columns: usize, rows: usize) -> Self {
        let (columns, rows) = (columns.max(1) as f32, rows.max(1) as f32);
        let wide = (width / columns).min(height / rows * 0.6).floor().max(1.);
        let high = (wide / 0.6).round().min((height / rows).floor()).max(1.);
        let start = |room: f32, taken: f32| ((room - taken) / 2.).round() as i32;
        Self {
            cell: (wide as i32, high as i32),
            origin: (start(width, wide * columns), start(height, high * rows)),
        }
    }

    /// A grid with cells as large as `fit` makes them for the fewest `rows`,
    /// and then with as many more rows as there is height for.
    pub fn fill(width: f32, height: f32, columns: usize, rows: std::ops::RangeInclusive<usize>) -> (Self, usize) {
        let grid = Self::fit(width, height, columns, *rows.start());
        let count = ((height / grid.cell.1 as f32) as usize).clamp(*rows.start(), *rows.end());
        let taken = grid.cell.1 as f32 * count as f32;
        (Self { origin: (grid.origin.0, ((height - taken) / 2.).round() as i32), ..grid }, count)
    }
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

/// One line of the visualiser's lyrics, as it stands while the lines move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LyricRow {
    /// Which line of the lyrics.
    pub line: usize,
    /// Its top, from the middle of the room the lyrics have, in pixels.
    pub top: f32,
    /// 1.0 for the line being sung, 0.0 for every other; between while they change over.
    pub sung: f32,
    /// How visible it is, by how far it is from the sung line.
    pub strength: f32,
}

/// The lyric lines to draw when `at` is in the middle, `shown` of them once
/// they rest. `at` counts lines and has a fraction while one gives way to the
/// next. `tall` tells how high a line is; the sung one has `extra` under it.
pub fn lyric_rows(at: f32, shown: usize, total: usize, tall: impl Fn(usize) -> f32, extra: f32) -> Vec<LyricRow> {
    if total == 0 {
        return Vec::new();
    }
    let half = (shown.max(1) / 2) as f32;
    // Before the first line there is an empty one, as high as the first.
    let tall = |line: i64| tall(line.clamp(0, total as i64 - 1) as usize);
    let base = at.floor();
    let (first, part) = (base as i64, at - base);
    // What is in the middle: the middle of the sung line, or on the way to the next's.
    let step = (tall(first) + tall(first + 1)) / 2.;
    let mut top = -tall(first) / 2. - step * part;
    let from = (at - half - 1.).floor() as i64;
    let to = (at + half + 1.).ceil() as i64;
    top -= (from..first).map(tall).sum::<f32>();
    let mut rows = Vec::new();
    for line in from..=to {
        let away = line as f32 - at;
        // Lines coming in or leaving fade over the last step.
        let edge = (half + 1. - away.abs()).clamp(0., 1.);
        let sung = (1. - away.abs()).max(0.);
        // Fainter with every step from the sung line.
        let near = (0.5 - 0.13 * (away.abs() - 1.).max(0.)).max(0.16);
        let strength = (near + (1. - near) * sung) * edge;
        if (0..total as i64).contains(&line) && strength > 0.004 {
            rows.push(LyricRow { line: line as usize, top: top + extra * away.clamp(0., 1.), sung, strength });
        }
        top += tall(line);
    }
    rows
}

/// The levels of the last moments, newest first, one kept every so often.
/// What the styles that show the past are drawn from.
pub struct Trail {
    every: f32,
    keep: usize,
    frames: std::collections::VecDeque<Vec<f32>>,
    since: f32,
    taken: usize,
}

impl Trail {
    /// Keep the levels every `every` seconds, `keep` times.
    pub fn new(every: f32, keep: usize) -> Self {
        Self { every, keep, frames: Default::default(), since: 0., taken: 0 }
    }

    /// `seconds` have passed, and these are the levels now.
    pub fn step(&mut self, levels: &[f32], seconds: f32) {
        // After a break it goes on from where it was.
        self.since += seconds.clamp(0., 0.1);
        while self.since >= self.every {
            self.since -= self.every;
            self.taken += 1;
            self.frames.push_front(levels.to_vec());
            self.frames.truncate(self.keep);
        }
    }

    pub fn frames(&self) -> impl Iterator<Item = &Vec<f32>> {
        self.frames.iter()
    }

    /// How far it is to the next one that is kept, 0.0 to 1.0.
    pub fn part(&self) -> f32 {
        self.since / self.every
    }

    /// How many were ever kept: the newest one's number, which stays its own.
    pub fn taken(&self) -> usize {
        self.taken
    }
}

/// Marks that stay at each band's recent high for a moment, then fall.
#[derive(Default)]
pub struct Peaks {
    /// Height, how long it has been there, and how fast it falls.
    marks: Vec<(f32, f32, f32)>,
}

impl Peaks {
    pub fn step(&mut self, levels: &[f32], seconds: f32) {
        const HOLD: f32 = 0.5;
        const PULL: f32 = 3.5;
        let seconds = seconds.clamp(0., 0.1);
        self.marks.resize(levels.len(), (0., 0., 0.));
        for ((mark, held, speed), &level) in self.marks.iter_mut().zip(levels) {
            if level >= *mark {
                (*mark, *held, *speed) = (level, 0., 0.);
                continue;
            }
            *held += seconds;
            if *held > HOLD {
                *speed += PULL * seconds;
                *mark = (*mark - *speed * seconds).max(level);
            }
        }
    }

    pub fn marks(&self) -> Vec<f32> {
        self.marks.iter().map(|mark| mark.0).collect()
    }
}

/// Finds the beats in the bass, and remembers how long ago they were.
#[derive(Default)]
pub struct Beats {
    usual: f32,
    ages: Vec<f32>,
}

impl Beats {
    /// How long a beat is remembered, in seconds.
    pub const LAST: f32 = 1.3;

    pub fn step(&mut self, bass: f32, seconds: f32) {
        let seconds = seconds.clamp(0., 0.1);
        self.ages.iter_mut().for_each(|age| *age += seconds);
        self.ages.retain(|age| *age < Self::LAST);
        let rested = self.ages.last().is_none_or(|age| *age > 0.26);
        if rested && bass > self.usual + 0.14 {
            self.ages.push(0.);
        }
        self.usual += (bass - self.usual) * (1. - (-seconds * 3.).exp());
    }

    pub fn ages(&self) -> &[f32] {
        &self.ages
    }
}

/// Half as many bands, each the louder of two neighbours.
pub fn pairs(levels: &[f32]) -> Vec<f32> {
    levels.chunks(2).map(|pair| pair.iter().fold(0f32, |top, level| top.max(*level))).collect()
}

/// The levels all the way round a circle, from the top: the bass there, the
/// treble at the bottom, both sides alike. `soft` blends that many neighbours
/// on each side into every band.
pub fn halo(levels: &[f32], soft: usize) -> Vec<f32> {
    let around: Vec<f32> = levels.iter().chain(levels.iter().rev()).copied().collect();
    let n = around.len();
    let blended: Vec<f32> = (0..n)
        .map(|i| (0..=2 * soft).map(|k| around[(i + n * (soft / n.max(1) + 1) + k - soft) % n]).sum::<f32>())
        .map(|sum| sum / (2 * soft + 1) as f32)
        .collect();
    curve(&blended, 3, true)
}

/// One ridge of the Ridges style: `points` heights from left to right, the
/// tallest about 1.0. The bass is in the middle and the higher bands go
/// outwards, one to the left and the next to the right, so that both sides
/// are alike without being mirrored. `number` gives every ridge a roughness
/// of its own.
pub fn ridge(levels: &[f32], number: usize, points: usize) -> Vec<f32> {
    /// How much of the width the sound takes up; the ends stay flat.
    const REACH: f32 = 0.56;
    // The same every time for the same place, and different everywhere else.
    let rough = |i: usize| -> f32 {
        let mut h = (number as u32).wrapping_mul(0x9E37_79B9) ^ (i as u32).wrapping_mul(0x85EB_CA6B);
        h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
        h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
        ((h ^ (h >> 15)) & 0xFFFF) as f32 / 65535.
    };
    let level = |i: usize| levels.get(i).copied().unwrap_or(0.);
    (0..points)
        .map(|i| {
            let x = i as f32 / (points - 1).max(1) as f32 * 2. - 1.;
            let out = x.abs() / REACH;
            let near = if out < 1. { 0.5 + 0.5 * (std::f32::consts::PI * out).cos() } else { 0. };
            let at = out * (levels.len() / 2) as f32;
            let (band, side) = (at as usize * 2, usize::from(x > 0.));
            let sound = level(band + side) + (level(band + 2 + side) - level(band + side)) * at.fract();
            let hill = if out < 1. { sound.powf(1.25) * (0.35 + 0.65 * near) * near.powf(0.35) } else { 0. };
            hill * (0.82 + 0.36 * rough(i)) + 0.028 * rough(i + 7919) * (0.5 + near)
        })
        .collect()
}

/// Move `at` towards `target` for `seconds`, quickly at first and settling
/// softly. A jump of more than a few lines, as after seeking, is made at once.
pub fn glide(at: f32, target: f32, seconds: f32, speed: f32, jump: f32) -> f32 {
    let left = target - at;
    if left.abs() > jump || left.abs() < 0.002 {
        return target;
    }
    at + left * (1. - (-seconds.clamp(0., 0.1) * speed).exp())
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
        // Eighths of a row, with a base line under a silent bar.
        assert_eq!(ascii_bars(&[0., 0.5, 1., 1.5], 2), [1, 8, 16, 16]);
        assert_eq!(ascii_bars(&[0.25], 2), [4]);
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

    #[test]
    fn lyric_lines_stand_evenly_around_the_sung_one() {
        let rows = lyric_rows(10., 5, 40, |_| 40., 24.);
        assert_eq!(rows.iter().map(|r| r.line).collect::<Vec<_>>(), [8, 9, 10, 11, 12]);
        // What the sung line carries under it pushes only the later ones down.
        assert_eq!(rows.iter().map(|r| r.top).collect::<Vec<_>>(), [-100., -60., -20., 44., 84.]);
        assert_eq!(rows.iter().map(|r| r.sung).collect::<Vec<_>>(), [0., 0., 1., 0., 0.]);
        assert!((rows[2].strength - 1.).abs() < 1e-6);
        assert!(rows[1].strength > rows[0].strength && rows[3].strength > rows[4].strength);
        assert_eq!(lyric_rows(10., 1, 40, |_| 40., 24.).len(), 1);
        // A line that needs two rows pushes the others apart, and stays in the middle itself.
        let rows = lyric_rows(10., 3, 40, |line| if line == 10 { 80. } else { 40. }, 0.);
        assert_eq!(rows.iter().map(|r| r.top).collect::<Vec<_>>(), [-80., -40., 40.]);
    }

    #[test]
    fn lyrics_begin_and_end_without_missing_lines() {
        let lines = |at, shown, total| lyric_rows(at, shown, total, |_| 40., 0.).iter().map(|r| r.line).collect::<Vec<_>>();
        // Before the first line is sung, the next ones already wait under an empty middle.
        assert_eq!(lines(-1., 5, 40), [0, 1]);
        assert_eq!(lines(-1., 1, 40), [0usize; 0]);
        assert_eq!(lines(39., 5, 40), [37, 38, 39]);
        assert_eq!(lines(0., 7, 0), [0usize; 0]);
    }

    #[test]
    fn lyric_lines_change_over_without_a_jump() {
        let mut last: Option<Vec<LyricRow>> = None;
        for step in 0..=100 {
            // Every third line is twice as high.
            let tall = |line: usize| if line % 3 == 0 { 80. } else { 40. };
            let rows = lyric_rows(4.5 + step as f32 / 50., 3, 40, tall, 24.);
            if let Some(last) = &last {
                for row in &rows {
                    if let Some(before) = last.iter().find(|r| r.line == row.line) {
                        assert!((row.top - before.top).abs() < 3., "line {} jumps", row.line);
                        assert!((row.strength - before.strength).abs() < 0.05, "line {} flashes", row.line);
                    } else {
                        assert!(row.strength < 0.05, "line {} pops in", row.line);
                    }
                }
            }
            last = Some(rows);
        }
    }

    #[test]
    fn a_glide_arrives_and_long_jumps_are_instant() {
        let mut at = 3.;
        for _ in 0..60 {
            let next = glide(at, 4., 1. / 60., 9., 3.);
            assert!(next >= at && next <= 4.);
            at = next;
        }
        assert_eq!(at, 4., "there within a second");
        assert_eq!(glide(3., 30., 1. / 60., 9., 3.), 30.);
    }

    #[test]
    fn ascii_cells_are_whole_pixels_and_fit() {
        // Windows' usual display scales, from a small window to a 4K screen.
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            for (w, h) in [(864., 300.5), (1824., 764.), (3744., 1900.25), (120., 120.)] {
                for columns in [143, 95] {
                    let (w, h): (f32, f32) = (w * scale, h * scale);
                    let (grid, rows) = CellGrid::fill(w, h, columns, 24..=40);
                    assert!((24..=40).contains(&rows));
                    assert!(grid.cell.0 >= 1 && grid.cell.1 >= 1);
                    if w >= columns as f32 && h >= rows as f32 * 2. {
                        assert!(grid.origin.0 >= 0 && grid.origin.1 >= 0, "{w}x{h}: {grid:?} runs over");
                        assert!(grid.origin.0 + grid.cell.0 * columns as i32 <= w.ceil() as i32);
                        assert!(grid.origin.1 + grid.cell.1 * rows as i32 <= h.ceil() as i32);
                    }
                }
            }
        }
    }

    #[test]
    fn a_trail_keeps_the_newest_first() {
        let mut trail = Trail::new(0.05, 3);
        for n in 0..50 {
            trail.step(&[n as f32], 0.01);
        }
        let kept: Vec<f32> = trail.frames().map(|frame| frame[0]).collect();
        assert_eq!(kept.len(), 3);
        assert!(kept.windows(2).all(|w| w[0] > w[1]), "{kept:?}");
        assert!((0. ..1.).contains(&trail.part()));
        assert!((9..=10).contains(&trail.taken()));
        // The page was closed for a minute: no burst of old levels.
        let before = trail.taken();
        trail.step(&[1.], 60.);
        assert!(trail.taken() <= before + 2);
    }

    #[test]
    fn peaks_wait_and_then_fall_to_the_level() {
        let mut peaks = Peaks::default();
        peaks.step(&[0.8], 0.016);
        for _ in 0..25 {
            peaks.step(&[0.2], 0.016);
        }
        assert_eq!(peaks.marks(), [0.8], "still held");
        for _ in 0..100 {
            peaks.step(&[0.2], 0.016);
            assert!(peaks.marks()[0] >= 0.2);
        }
        assert_eq!(peaks.marks(), [0.2]);
        peaks.step(&[0.9], 0.016);
        assert_eq!(peaks.marks(), [0.9], "up at once");
    }

    #[test]
    fn beats_are_found_once_each() {
        let mut beats = Beats::default();
        let mut found = 0;
        // Two beats a second for five seconds.
        for frame in 0..300 {
            let since = (frame % 30) as f32 / 60.;
            let before = beats.ages().iter().filter(|age| **age == 0.).count();
            beats.step(0.9 * (-since * 9.).exp(), 1. / 60.);
            found += usize::from(beats.ages().last() == Some(&0.) && before == 0);
        }
        assert!((9..=11).contains(&found), "{found} beats");
        // A steady hum has none.
        let mut beats = Beats::default();
        (0..120).for_each(|_| beats.step(0.6, 1. / 60.));
        let settled = beats.ages().len();
        (0..240).for_each(|_| beats.step(0.6, 1. / 60.));
        assert!(beats.ages().is_empty() && settled <= 1);
    }

    #[test]
    fn the_halo_is_alike_on_both_sides() {
        let levels: Vec<f32> = (0..48).map(|i| 1. - i as f32 / 47.).collect();
        for soft in [0, 2, 5] {
            let around = halo(&levels, soft);
            assert_eq!(around.len(), 48 * 2 * 3);
            assert!(around[0] > 0.85, "the bass is at the top");
            assert!(around[around.len() / 2] < 0.15, "the treble at the bottom");
        }
        assert!(halo(&[0.; 48], 3).iter().all(|level| *level == 0.));
    }

    #[test]
    fn ridges_rise_in_the_middle_and_rest_nearly_flat() {
        let loud = ridge(&[0.9; 48], 3, 97);
        assert_eq!(loud.len(), 97);
        assert!(loud[48] > 0.6);
        assert!(loud[..12].iter().chain(&loud[85..]).all(|h| *h < 0.05), "the ends stay flat");
        assert!(loud.iter().all(|h| (0. ..=1.2).contains(h)));
        assert!(ridge(&[0.; 48], 3, 97).iter().all(|h| *h < 0.05));
        // A ridge keeps its shape as it moves back, and no two are the same.
        assert_eq!(ridge(&[0.5; 48], 3, 97), ridge(&[0.5; 48], 3, 97));
        assert_ne!(ridge(&[0.5; 48], 3, 97), ridge(&[0.5; 48], 4, 97));
    }

    #[test]
    fn pairs_take_the_louder() {
        assert_eq!(pairs(&[0.1, 0.4, 0.3, 0.2, 0.5]), [0.4, 0.3, 0.5]);
    }
}
