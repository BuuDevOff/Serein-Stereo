//! Pace callback batches into 20 ms packets without discarding normal speech.
use std::sync::mpsc::Receiver;

pub(crate) struct CapturePacer<Frame> {
	// One frame of lookahead absorbs callback/worker jitter. The input channel
	// remains capped at eight frames: at most nine stereo frames / 69,120 PCM bytes total.
	pending: Option<Frame>,
}
impl<Frame> Default for CapturePacer<Frame> {
	fn default() -> Self {
		Self { pending: None }
	}
}

impl<Frame> CapturePacer<Frame> {
	/// Local detection while alone: consume audio without retaining it for transmission.
	pub fn preview(&mut self, input: &Receiver<Frame>) -> Option<Frame> {
		self.pending = None;
		let mut latest = None;
		for _ in 0..8 {
			let Ok(frame) = input.try_recv() else {
				break;
			};
			latest = Some(frame);
		}
		latest
	}

	pub fn next(&mut self, input: &Receiver<Frame>, enabled: bool, stalled: bool) -> Option<Frame> {
		if !enabled || stalled {
			self.pending = None;
			for _ in 0..8 {
				if input.try_recv().is_err() {
					break;
				}
			}
			return None;
		}
		let frame = self.pending.take();
		self.pending = input.try_recv().ok();
		frame
	}
}
