//! Adaptive 40-100ms startup with a bounded reorder window for 2.5-120ms Opus packets.
//!
//! The startup depth grows when the network drops or reorders packets and shrinks again after a
//! long clean run, always between [`MIN_DEPTH`] and [`MAX_DEPTH`]. Growth is fast and shrink is
//! slow, so a brief burst of loss buys more buffering for a while without pinning latency high.

/// Reorder window and buffer capacity, in packets (~320ms of 20ms frames). Also the far-jump
/// threshold: a sequence this far ahead of the expected one resyncs the stream.
const CAP: usize = 16;
/// Startup depth bounds, in 20ms ticks: 2 = 40ms, 5 = 100ms.
const MIN_DEPTH: u8 = 2;
const MAX_DEPTH: u8 = 5;
/// Consecutive clean pops before the startup depth is trimmed one tick back toward the floor.
const CLEAN_SHRINK: u16 = 500;

pub(crate) struct Jitter {
	packets: Vec<(u16, Vec<u8>)>,
	next: Option<u16>,
	wait: u8,
	missing: u8,
	/// Current startup depth in ticks, [`MIN_DEPTH`]..=[`MAX_DEPTH`]; set as the rebuffer wait.
	depth: u8,
	/// Consecutive packets delivered without a gap since the last concealment.
	clean: u16,
}
impl Default for Jitter {
	fn default() -> Self {
		Self {
			packets: Vec::new(),
			next: None,
			wait: 0,
			missing: 0,
			depth: MIN_DEPTH,
			clean: 0,
		}
	}
}
impl Jitter {
	/// Drop buffered audio and resync, but keep the learned depth: the network conditions that
	/// raised it persist across a resync, so the next rebuffer should still be cushioned.
	pub fn clear(&mut self) {
		self.packets.clear();
		self.next = None;
		self.wait = 0;
		self.missing = 0;
	}
	pub fn push(&mut self, sequence: u16, opus: Vec<u8>) {
		if opus.len() > 1275 {
			return;
		}
		if self.next.is_none() {
			self.next = Some(sequence);
			self.wait = self.depth;
		}
		let distance = sequence.wrapping_sub(self.next.unwrap());
		if distance >= 32768 {
			return;
		}
		if distance >= CAP as u16 {
			self.packets.clear();
			self.next = Some(sequence);
			self.wait = self.depth;
			self.missing = 0;
		}
		if self.packets.len() < CAP && !self.packets.iter().any(|(id, _)| *id == sequence) {
			self.packets.push((sequence, opus));
		}
	}
	/// An empty packet requests Opus packet-loss concealment, at most three consecutive packets.
	/// A concealment widens the startup depth (up to [`MAX_DEPTH`]); a long clean run narrows it.
	pub fn pop(&mut self) -> Option<Vec<u8>> {
		if self.wait > 0 {
			// A near-full buffer can start before the wait elapses; otherwise the depth ticks set
			// the startup latency, so short packets do not repeatedly reset a full window.
			if self.packets.len() < CAP {
				self.wait -= 1;
				return None;
			}
			self.wait = 0;
		}
		let next = self.next?;
		self.next = Some(next.wrapping_add(1));
		if let Some(index) = self.packets.iter().position(|(id, _)| *id == next) {
			self.missing = 0;
			self.clean = self.clean.saturating_add(1);
			if self.clean >= CLEAN_SHRINK {
				self.depth = self.depth.saturating_sub(1).max(MIN_DEPTH);
				self.clean = 0;
			}
			return Some(self.packets.swap_remove(index).1);
		}
		self.missing += 1;
		self.depth = (self.depth + 1).min(MAX_DEPTH);
		self.clean = 0;
		if self.missing > 3 {
			// Stop concealing the gap, but retain speech that already arrived after it.
			if let Some((index, (sequence, _))) = self
				.packets
				.iter()
				.enumerate()
				.min_by_key(|(_, (sequence, _))| sequence.wrapping_sub(next))
			{
				self.next = Some(sequence.wrapping_add(1));
				self.missing = 0;
				return Some(self.packets.swap_remove(index).1);
			}
			self.clear();
			return None;
		}
		Some(Vec::new())
	}
}
#[cfg(test)]
mod tests {
	use super::*;

	/// Pop `count` times and keep only the real (non-concealment) packets, so assertions check the
	/// delivered audio order without depending on the adaptive concealment/startup counts.
	fn real(jitter: &mut Jitter, count: usize) -> Vec<Vec<u8>> {
		(0..count)
			.filter_map(|_| jitter.pop())
			.filter(|packet| !packet.is_empty())
			.collect()
	}

	#[test]
	fn reorders_recovers_buffered_loss_and_resets_on_far_jump() {
		for first in [0u16, u16::MAX - 2] {
			let mut jitter = Jitter::default();
			jitter.push(first, vec![0]);
			for offset in [7u16, 5, 6] {
				jitter.push(first.wrapping_add(offset), vec![offset as u8]);
			}
			// The in-order packet, then the buffered 5/6/7 recovered across the gap.
			assert_eq!(
				real(&mut jitter, 20),
				vec![vec![0], vec![5], vec![6], vec![7]]
			);
			// A far jump past the reorder window resyncs and delivers the new sequence.
			jitter.push(first.wrapping_add(100), vec![100]);
			assert_eq!(jitter.missing, 0);
			assert_eq!(real(&mut jitter, 20), vec![vec![100]]);
		}
	}

	#[test]
	fn reorders_dedupes_wraps_and_bounds_capacity() {
		let mut jitter = Jitter::default();
		jitter.push(u16::MAX, vec![1]);
		jitter.push(1, vec![3]);
		jitter.push(0, vec![2]);
		jitter.push(0, vec![9]); // duplicate sequence is ignored
		assert_eq!(real(&mut jitter, 10), vec![vec![1], vec![2], vec![3]]);

		let mut jitter = Jitter::default();
		for sequence in 0..1000u16 {
			jitter.push(sequence, vec![1; 1275]);
			assert!(jitter.packets.len() <= CAP);
		}
		jitter.push(1000, vec![0; 1276]); // oversized payload rejected
		assert!(jitter.packets.len() <= CAP);
	}

	#[test]
	fn depth_grows_under_loss_and_shrinks_when_clean_within_bounds() {
		let mut jitter = Jitter::default();
		assert_eq!(jitter.depth, MIN_DEPTH);
		// One real packet then a run of gaps saturates the depth to the ceiling, no further.
		jitter.push(0, vec![0]);
		for _ in 0..40 {
			let _ = jitter.pop();
		}
		assert_eq!(jitter.depth, MAX_DEPTH);

		// Warm up so startup is done and the buffer sits full, then deliver a long clean run with
		// a one-in/one-out lead so every pop finds its packet; the depth trims back to the floor.
		let mut sequence = 0u16;
		for _ in 0..CAP {
			jitter.push(sequence, vec![9]);
			sequence = sequence.wrapping_add(1);
		}
		for _ in 0..(CLEAN_SHRINK as usize * 6) {
			assert!(jitter.pop().is_some_and(|packet| !packet.is_empty()));
			jitter.push(sequence, vec![9]);
			sequence = sequence.wrapping_add(1);
			assert!(jitter.packets.len() <= CAP);
		}
		assert_eq!(jitter.depth, MIN_DEPTH);
	}
}
