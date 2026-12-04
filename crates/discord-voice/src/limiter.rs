//! Volume curve and output limiter for remote speech and stream audio.
//!
//! The slider curve matches Discord's published `@discordapp/perceptual` defaults: 0-100% spans
//! -50..0 dB and 100-200% adds up to +6 dB. Boosted voices can exceed full scale, so the mixed
//! frame passes a peak limiter instead of a per-sample clamp, which would square off waveforms.
//!
//! Playback is interleaved stereo, so the ramp and limiter work in sample-frames: one gain per
//! sample-frame keeps left and right in step, and a block's peak spans both channels so a peak on
//! either side takes the same reduction. The mono microphone preview passes `channels == 1` and
//! reduces to the plain per-sample path.
use super::presentation::{Lead, StereoFrame};
use crate::PlaybackFrame;

/// Amplitude for a 0-200% volume slider value.
pub(crate) fn gain(percent: u16) -> f32 {
	if percent == 0 {
		return 0.0;
	}
	let percent = f32::from(percent.min(200));
	let db = if percent > 100.0 {
		(percent - 100.0) / 100.0 * 6.0
	} else {
		percent / 100.0 * 50.0 - 50.0
	};
	10f32.powf(db / 20.0)
}

/// Moves a gain across one 20 ms frame instead of stepping it, which would click while a
/// volume slider is dragged. The first frame after a reset starts at the requested gain.
#[derive(Default)]
pub(crate) struct Ramp(Option<f32>);
impl Ramp {
	pub fn reset(&mut self) {
		self.0 = None;
	}
	/// Gain for sample `index` of a frame that is `span` samples long; call `finish` when done.
	pub fn at(&self, target: f32, index: usize, span: usize) -> f32 {
		let start = self.0.unwrap_or(target);
		start + (target - start) * (index + 1) as f32 / span as f32
	}
	/// True before the first frame and once the gain has settled at zero.
	pub fn is_silent(&self) -> bool {
		self.0.is_none_or(|gain| gain == 0.0)
	}
	pub fn finish(&mut self, target: f32) {
		self.0 = Some(target);
	}
	/// Ramps across the whole slice, so a mono frame ramps over 960 samples and an interleaved
	/// stereo frame over 1920; either way the gain settles by the end of the 20 ms frame.
	pub fn apply(&mut self, frame: &mut [f32], target: f32) {
		let span = frame.len();
		for (index, sample) in frame.iter_mut().enumerate() {
			*sample *= self.at(target, index, span);
		}
		self.finish(target);
	}
}

/// One 1 ms lookahead block, counted in sample-frames (48 at 48 kHz).
pub(crate) const BLOCK: usize = 48;
const BLOCKS: usize = 960 / BLOCK;
const CEILING: f32 = 0.98;
// About 80 ms to recover from a peak, short enough that speech after a shout is not ducked.
const RELEASE: f32 = 0.0124;

/// Lookahead peak limiter with one 1 ms block of delay. Gain is interpolated between block
/// boundaries and every boundary already accounts for both neighbouring blocks, so no sample
/// overshoots the ceiling and gain never steps within a waveform. Interleaved stereo frames take
/// one gain per sample-frame, linking left and right so the stereo image is preserved.
pub(crate) struct Limiter {
	/// One block of delay, interleaved; only the first `BLOCK * channels` samples are valid.
	delayed: [f32; BLOCK * 2],
	delayed_peak: f32,
	gain: f32,
}
impl Default for Limiter {
	fn default() -> Self {
		Self {
			delayed: [0.0; BLOCK * 2],
			delayed_peak: 0.0,
			gain: 1.0,
		}
	}
}
impl Limiter {
	pub fn reset(&mut self) {
		*self = Self::default();
	}
	/// Ends playback after the last frame: the 1 ms still delayed fades out instead of
	/// being dropped mid-waveform. The faded tail is returned as an interleaved stereo frame.
	pub fn finish(&mut self, channels: usize) -> Option<StereoFrame> {
		if self.delayed_peak == 0.0 {
			self.reset();
			return None;
		}
		let mut out = [0.0f32; 1920];
		let start = self.gain;
		for frame in 0..BLOCK {
			let gain = start * (1.0 - (frame + 1) as f32 / BLOCK as f32);
			for channel in 0..2 {
				let source = self.delayed[frame * channels + channel.min(channels - 1)];
				out[frame * 2 + channel] = (source * gain).clamp(-1.0, 1.0);
			}
		}
		self.reset();
		Some(out)
	}
	/// Limits `frame`, laid out as `channels` interleaved channels of 960 sample-frames.
	pub fn apply(&mut self, frame: &mut [f32], channels: usize) {
		for sample in frame.iter_mut() {
			if !sample.is_finite() {
				*sample = 0.0;
			}
		}
		let step = BLOCK * channels;
		let target = |peak: f32| if peak > CEILING { CEILING / peak } else { 1.0 };
		let mut peaks = [0.0; BLOCKS + 1];
		peaks[0] = self.delayed_peak;
		// A block's peak covers every channel, so both sides take the same reduction.
		for (peak, block) in peaks[1..].iter_mut().zip(frame.chunks_exact(step)) {
			*peak = block.iter().fold(0.0, |peak: f32, s| peak.max(s.abs()));
		}
		let mut input = [0.0f32; 1920];
		input[..frame.len()].copy_from_slice(frame);
		let mut start = self.gain;
		for block in 0..BLOCKS {
			// Output block `block` is input block `block - 1`, i.e. the delayed one for block 0.
			let source = if block == 0 {
				&self.delayed[..step]
			} else {
				&input[(block - 1) * step..block * step]
			};
			let end = (start + (1.0 - start) * RELEASE)
				.min(target(peaks[block]))
				.min(target(peaks[block + 1]));
			for (index, (out, sample)) in frame[block * step..(block + 1) * step]
				.iter_mut()
				.zip(source)
				.enumerate()
			{
				// One gain per sample-frame keeps interleaved left and right in step.
				let gain = start + (end - start) * (index / channels + 1) as f32 / BLOCK as f32;
				*out = (sample * gain).clamp(-1.0, 1.0);
			}
			start = end;
		}
		self.gain = start;
		self.delayed[..step].copy_from_slice(&input[frame.len() - step..frame.len()]);
		self.delayed_peak = peaks[BLOCKS];
	}
}

/// Speaker volume, the limiter and its end-of-playback tail for one call's stereo playback.
#[derive(Default)]
pub(crate) struct Output {
	gain: Ramp,
	limiter: Limiter,
	// Owner of the delayed block, i.e. of the next frame's first millisecond.
	delayed: Lead,
}
impl Output {
	pub fn reset(&mut self) {
		*self = Self::default();
	}
	/// Applies `volume` (0-200%) and limits the frame. With no frame, returns the faded tail.
	/// Each frame records who owns its first millisecond, so playback can still discard a
	/// rekeyed stream's samples without dropping call audio next to them.
	pub fn process(&mut self, frame: Option<PlaybackFrame>, volume: u16) -> Option<PlaybackFrame> {
		let lead = std::mem::take(&mut self.delayed);
		let Some(mut frame) = frame else {
			self.gain.reset();
			return self.limiter.finish(2).map(|samples| PlaybackFrame {
				lead,
				..PlaybackFrame::from(samples)
			});
		};
		self.gain
			.apply(&mut frame.samples, f32::from(volume.min(200)) / 100.0);
		self.limiter.apply(&mut frame.samples, 2);
		self.delayed = match &frame.presentation {
			Some(tag) if !frame.mixed => Lead::Stream(tag.clone()),
			_ => Lead::Call,
		};
		frame.lead = lead;
		Some(frame)
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::Frame;

	#[test]
	fn boosted_speech_is_limited_smoothly_and_quiet_speech_passes_unchanged() {
		assert_eq!(gain(100), 1.0);
		assert!((gain(200) - 1.995).abs() < 0.001);
		assert!((gain(50) - 0.0562).abs() < 0.0001);
		assert_eq!(gain(0), 0.0);
		assert_eq!(gain(u16::MAX), gain(200));

		// Normal speech, a shout at 4x full scale, then speech that must recover to unity gain.
		let amplitude = |n: usize| if (9600..19200).contains(&n) { 4.0 } else { 0.5 };
		let source = |n: usize| {
			if n % 960 == 7 {
				0.0
			} else {
				(n as f32 * 0.031).sin() * amplitude(n)
			}
		};
		let mut limiter = Limiter::default();
		let mut previous = (0, 1.0);
		for frame in 0..30 {
			let mut output: Frame = std::array::from_fn(|i| source(frame * 960 + i));
			output[7] = f32::NAN;
			limiter.apply(&mut output, 1);
			for (i, out) in output.iter().enumerate() {
				assert!(out.abs() <= CEILING + 1e-6, "frame={frame} sample={i}");
				let Some(n) = (frame * 960 + i).checked_sub(BLOCK) else {
					continue;
				};
				if n < 9600 - BLOCK {
					assert!(
						(out - source(n)).abs() < 1e-6,
						"quiet speech changed at {n}"
					);
				}
				if source(n).abs() > 0.05 {
					let gain = out / source(n);
					let limit = 0.02 * (n - previous.0) as f32;
					assert!((gain - previous.1).abs() <= limit, "gain stepped at {n}");
					previous = (n, gain);
				}
			}
		}
		assert!(limiter.gain > 0.9, "gain did not recover: {}", limiter.gain);
		// The delayed millisecond fades out when playback ends instead of being cut. The mono
		// tail is widened to stereo, so the first BLOCK sample-frames (2 * BLOCK samples) fade.
		let tail = limiter.finish(1).expect("speech was still delayed");
		assert!(
			tail[0].abs() > 0.0
				&& tail[2 * BLOCK - 1] == 0.0
				&& tail[2 * BLOCK..].iter().all(|s| *s == 0.0)
		);
		assert!(tail.iter().all(|s| s.abs() <= CEILING));
		assert!(limiter.finish(1).is_none());
		limiter.reset();
		let mut silent = [0.0; 960];
		limiter.apply(&mut silent, 1);
		assert!(silent.iter().all(|s| *s == 0.0));
	}

	#[test]
	fn stereo_limiter_links_channels_and_preserves_the_quiet_side() {
		// A loud left channel and a quiet right channel: both sides take the same reduction, so
		// the left is bounded and the right is attenuated by the very same factor, never clipped.
		let mut limiter = Limiter::default();
		let mut frame: StereoFrame = std::array::from_fn(|i| {
			let sample = ((i / 2) as f32 * 0.03).sin();
			if i % 2 == 0 {
				sample * 4.0
			} else {
				sample * 0.1
			}
		});
		let input = frame;
		limiter.apply(&mut frame, 2);
		for pair in frame.as_chunks::<2>().0 {
			assert!(pair[0].abs() <= CEILING + 1e-6 && pair[1].abs() <= CEILING + 1e-6);
		}
		// After the one-block delay, left and right share a gain: their ratio matches the input's.
		for (out, src) in frame.as_chunks::<2>().0[BLOCK..]
			.iter()
			.zip(input.as_chunks::<2>().0)
		{
			if src[0].abs() > 0.05 && src[1].abs() > 1e-6 {
				assert!(
					(out[0] / src[0] - out[1] / src[1]).abs() < 1e-4,
					"channels drifted: {out:?} vs {src:?}"
				);
			}
		}
	}

	#[test]
	fn rekeyed_stream_samples_stay_marked_across_the_limiter_delay() {
		let clock = std::sync::Arc::new(crate::presentation::Clock::default());
		let stream = || PlaybackFrame {
			presentation: Some(clock.stamp(std::time::Instant::now())),
			..PlaybackFrame::from([0.5; 960])
		};
		let call = || Some(PlaybackFrame::from([0.25; 960]));
		let owner = |frame: &PlaybackFrame| match &frame.lead {
			Lead::Stream(tag) => Some(tag.is_current()),
			Lead::Call => None,
			Lead::Same => panic!("transport frames name their first millisecond"),
		};
		let mut output = Output::default();
		output.process(call(), 100);
		// A stream frame starts with the call's delayed millisecond, which must survive a rekey.
		let first = output.process(Some(stream()), 100).unwrap();
		assert_eq!(owner(&first), None);
		// The tail and a following call frame both start with stream audio; a rekey after
		// they were produced must still reach them.
		let tail = output.process(None, 100).unwrap();
		output.process(Some(stream()), 100);
		let next = output.process(call(), 100).unwrap();
		clock.reset();
		assert_eq!(owner(&tail), Some(false));
		assert_eq!(owner(&next), Some(false));
		assert_eq!(owner(&output.process(None, 100).unwrap()), None);
	}
}
