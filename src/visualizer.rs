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

/// Loudness per frequency band, each 0.0..=1.0, for the newest `WINDOW`
/// samples. Bands are spaced evenly in pitch from 40 Hz to 16 kHz. Returns
/// silence when there is not enough audio yet.
pub fn spectrum(samples: &[f32], rate: u32, bands: usize) -> Vec<f32> {
    if samples.len() < WINDOW || rate == 0 || bands == 0 {
        return vec![0.; bands];
    }
    let recent = &samples[samples.len() - WINDOW..];
    // A Hann window keeps a steady tone from smearing across bands.
    let mut re: Vec<f32> = recent
        .iter()
        .enumerate()
        .map(|(i, s)| s * (0.5 - 0.5 * (2. * PI * i as f32 / (WINDOW - 1) as f32).cos()))
        .collect();
    let mut im = vec![0.; WINDOW];
    fft(&mut re, &mut im);

    let bin_hz = rate as f32 / WINDOW as f32;
    let (low, high) = (40f32, 16_000f32.min(rate as f32 / 2.));
    let edge = |i: usize| low * (high / low).powf(i as f32 / bands as f32);
    (0..bands)
        .map(|band| {
            let first = ((edge(band) / bin_hz) as usize).clamp(1, WINDOW / 2 - 1);
            let last = ((edge(band + 1) / bin_hz) as usize).clamp(first + 1, WINDOW / 2);
            let peak = (first..last).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt()).fold(0f32, f32::max);
            // A full-scale tone peaks at WINDOW / 4 after the Hann window.
            let db = 20. * (peak / (WINDOW as f32 / 4.)).max(1e-6).log10();
            // Show the top 60 dB.
            ((db + 60.) / 60.).clamp(0., 1.)
        })
        .collect()
}

/// Move displayed levels towards new ones: quick to rise, slow to fall.
pub fn smooth(shown: &mut Vec<f32>, target: &[f32]) {
    shown.resize(target.len(), 0.);
    for (shown, &target) in shown.iter_mut().zip(target) {
        let rate = if target > *shown { 0.55 } else { 0.12 };
        *shown += (target - *shown) * rate;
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

/// The shape of the newest audio for waveform styles: `points` values, each
/// -1.0..=1.0. Each value averages its slice of the window, which removes the
/// hiss that makes a raw waveform look like noise, and the result is scaled
/// up (at most 4x) so quiet passages are still visible.
pub fn waveform(samples: &[f32], points: usize) -> Vec<f32> {
    if samples.len() < WINDOW || points == 0 {
        return vec![0.; points];
    }
    let recent = &samples[samples.len() - WINDOW..];
    let mut out: Vec<f32> = (0..points)
        .map(|i| {
            let slice = &recent[i * WINDOW / points..((i + 1) * WINDOW / points).max(i * WINDOW / points + 1)];
            slice.iter().sum::<f32>() / slice.len() as f32
        })
        .collect();
    // Two light passes of neighbour blending round off the remaining jitter.
    for _ in 0..2 {
        let before = out.clone();
        for i in 0..points {
            let (left, right) = (before[i.saturating_sub(1)], before[(i + 1).min(points - 1)]);
            out[i] = 0.25 * left + 0.5 * before[i] + 0.25 * right;
        }
    }
    let peak = out.iter().fold(0f32, |m, v| m.max(v.abs()));
    if peak > 1e-4 {
        let gain = (0.9 / peak).min(4.);
        out.iter_mut().for_each(|v| *v = (*v * gain).clamp(-1., 1.));
    }
    out
}

/// Bars drawn with block characters, `rows` lines tall, top line first.
pub fn ascii_bars(levels: &[f32], rows: usize) -> Vec<String> {
    const BLOCKS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    (0..rows)
        .map(|row| {
            // Row 0 is the top; each row covers 1/rows of the height.
            let floor = (rows - 1 - row) as f32;
            levels
                .iter()
                .map(|level| {
                    let filled = (level * rows as f32 - floor).clamp(0., 1.);
                    BLOCKS[(filled * 8.).round() as usize]
                })
                .collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, rate: u32) -> Vec<f32> {
        (0..WINDOW).map(|i| (2. * PI * hz * i as f32 / rate as f32).sin()).collect()
    }

    #[test]
    fn a_tone_lights_its_own_band() {
        let levels = spectrum(&tone(1000., 44_100), 44_100, 24);
        let loudest = (0..24).max_by(|&a, &b| levels[a].total_cmp(&levels[b])).unwrap();
        // 1 kHz sits log2(1000/40) / log2(16000/40) = 53.7% of the way up.
        assert_eq!(loudest, 12);
        assert!(levels[loudest] > 0.95, "full-scale tone reads near 1: {}", levels[loudest]);
        assert!(levels[2] < 0.3 && levels[22] < 0.3, "far bands stay low: {levels:?}");
    }

    #[test]
    fn silence_and_short_input_are_flat() {
        assert_eq!(spectrum(&vec![0.; WINDOW], 44_100, 8), vec![0.; 8]);
        assert_eq!(spectrum(&[0.5; 100], 44_100, 8), vec![0.; 8]);
        assert_eq!(waveform(&[0.5; 3], 8), vec![0.; 8]);
        // A slow, quiet tone comes out as a clear swing, scaled up to be visible.
        let quiet: Vec<f32> = tone(43., 44_100).iter().map(|v| v * 0.1).collect();
        let shape = waveform(&quiet, 64);
        assert_eq!(shape.len(), 64);
        let (low, high) = shape.iter().fold((0f32, 0f32), |(l, h), v| (l.min(*v), h.max(*v)));
        assert!(high > 0.3 && low < -0.3, "{low} {high}");
    }

    #[test]
    fn smoothing_rises_fast_and_falls_slow() {
        let mut shown = vec![0.];
        smooth(&mut shown, &[1.]);
        let up = shown[0];
        smooth(&mut shown, &[0.]);
        assert!(up > 0.5 && shown[0] > up * 0.8);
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
        assert_eq!(ascii_bars(&[0., 0.5, 1.], 2), ["  █", " ██"]);
        assert_eq!(ascii_wave(&[1., 0., -1.], 3), ["-  ", " \\ ", "  \\"]);
        // A jump across rows is joined up, so the line has no gaps.
        assert_eq!(ascii_wave(&[1., -1., 1.], 4), ["- /", " ||", " ||", " \\ "]);
        assert_eq!(ascii_wave(&[0., 0.], 3), ["  ", "--", "  "]);
    }
}
