//! Device-local microphone processing. Profiles leave the user's custom settings intact.
use serde::{Deserialize, Serialize};

/// Session-local frame-rate target for native camera capture and encoding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CameraFrameRate {
	Fps15,
	#[default]
	Fps30,
}

impl CameraFrameRate {
	/// Return the selected target in frames per second.
	pub const fn fps(self) -> u32 {
		match self {
			Self::Fps15 => 15,
			Self::Fps30 => 30,
		}
	}
}

/// Bitrate a voice channel uses when the service did not send one, as in DM and group calls.
pub const DEFAULT_CHANNEL_BITRATE: u32 = 64_000;

/// How the microphone is encoded in calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MicrophoneQuality {
	/// Like Discord's own client: the channel's bitrate, variable, with in-band loss recovery.
	#[default]
	Channel,
	/// Stereo Opus at the 510 kb/s maximum, constant bitrate, without loss recovery.
	Maximum,
}
impl MicrophoneQuality {
	/// Opus target in bits per second for a channel bitrate, if known.
	pub fn bitrate(self, channel: Option<u32>) -> u32 {
		match self {
			Self::Channel => channel
				.unwrap_or(DEFAULT_CHANNEL_BITRATE)
				.clamp(8_000, 510_000),
			Self::Maximum => 510_000,
		}
	}
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputProfile {
	#[default]
	VoiceIsolation,
	Studio,
	Custom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoiseSuppression {
	Off,
	RnNoise,
	WebRtc,
	DeepFilterNet,
	/// DeepFilterNet while this device keeps up with it, RNNoise once it does not.
	#[default]
	Auto,
}
impl NoiseSuppression {
	/// How much longer than RNNoise's 10 ms this choice can hold audio back. Push-to-talk
	/// keeps transmitting this long past its release delay, so the end of a word gets out.
	pub const fn extra_delay(self) -> std::time::Duration {
		std::time::Duration::from_millis(match self {
			Self::DeepFilterNet | Self::Auto => 20,
			Self::Off | Self::RnNoise | Self::WebRtc => 0,
		})
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Processing {
	pub suppression: NoiseSuppression,
	/// WebRTC and DeepFilterNet suppression strength, from low (0) through very high (3).
	pub suppression_level: u8,
	pub echo_cancellation: bool,
	pub automatic_gain: bool,
	/// None is an open microphone; otherwise a dBFS threshold with a short release hold.
	pub sensitivity_db: Option<i16>,
}
impl Default for Processing {
	fn default() -> Self {
		Self {
			suppression: NoiseSuppression::Auto,
			suppression_level: 2,
			echo_cancellation: true,
			automatic_gain: true,
			sensitivity_db: Some(-55),
		}
	}
}
impl Processing {
	pub fn is_valid(self) -> bool {
		self.suppression_level <= 3 && self.sensitivity_db.is_none_or(|db| (-80..=0).contains(&db))
	}
	pub fn studio() -> Self {
		Self {
			suppression: NoiseSuppression::Off,
			suppression_level: 0,
			echo_cancellation: false,
			automatic_gain: false,
			sensitivity_db: None,
		}
	}
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceProcessing {
	pub profile: InputProfile,
	pub custom: Processing,
}
impl VoiceProcessing {
	pub fn effective(self) -> Processing {
		match self.profile {
			InputProfile::VoiceIsolation => Processing::default(),
			InputProfile::Studio => Processing::studio(),
			InputProfile::Custom => self.custom,
		}
	}
	pub fn from_legacy(noise_suppression: bool) -> Self {
		Self {
			profile: InputProfile::Custom,
			custom: Processing {
				suppression: if noise_suppression {
					NoiseSuppression::RnNoise
				} else {
					NoiseSuppression::Off
				},
				echo_cancellation: true,
				..Processing::studio()
			},
		}
	}
	/// Editing a preset starts from its visible values, rather than hidden custom values.
	pub fn edit(&mut self) -> &mut Processing {
		if self.profile != InputProfile::Custom {
			self.custom = self.effective();
		}
		self.profile = InputProfile::Custom;
		&mut self.custom
	}
}

/// Opus packet duration for the audio panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrameSize {
	#[default]
	Ms20,
	Ms40,
	Ms60,
}
impl FrameSize {
	/// 20 ms capture frames carried in one Opus packet.
	pub const fn frames(self) -> usize {
		match self {
			Self::Ms20 => 1,
			Self::Ms40 => 2,
			Self::Ms60 => 3,
		}
	}
	/// Samples per channel in one packet.
	pub const fn samples(self) -> usize {
		self.frames() * 960
	}
	pub const fn millis(self) -> u32 {
		self.frames() as u32 * 20
	}
}

/// Highest microphone boost the audio panel offers, in hundredths of a decibel. The boost
/// always feeds a brick-wall limiter, so the transmitted signal stays within full scale and is
/// never a clipped, distorted payload aimed at other participants.
pub const MAX_MIC_GAIN_CENTIDB: i16 = 6_000;
/// Fixed ceiling the limiter holds the boosted signal under, in dBFS. Not user-adjustable:
/// it is what keeps a high boost from leaving as distortion.
pub const LIMITER_CEILING_DB: f32 = -1.0;

/// Buu's Audio Panel: device-local microphone boost and Opus encoder controls. The boost is
/// bounded and always limited; there is no distortion clipper and nothing here changes what
/// other people's clients decide to play. Gain is stored in hundredths of a decibel so the whole
/// panel compares and persists exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioPanel {
	/// Extra microphone gain in hundredths of a dB, 0..=[`MAX_MIC_GAIN_CENTIDB`], before the limiter.
	pub mic_gain_centidb: i16,
	/// Highest Opus bitrate in bits per second, 8,000..=510,000.
	pub bitrate: u32,
	/// Opus complexity, 0..=10.
	pub complexity: u8,
	pub frame: FrameSize,
	/// Send one channel even when capture or processing produced two.
	pub mono: bool,
	/// Placeable speaker: left/right position in the 3D cube, hundredths, -100 (left)..=100 (right).
	/// This is the one axis stereo can truly localise; it drives the equal-power L/R balance.
	pub pan_x_centi: i16,
	/// Placeable speaker: height in the cube, hundredths, -100 (below)..=100 (above). Moving the
	/// speaker off the listener's level makes the voice recede, it never raises the level.
	pub pan_y_centi: i16,
	/// Placeable speaker: depth in the cube, hundredths, -100 (behind)..=100 (in front). Like
	/// height, it only changes how far the voice sits from the listener, never its level.
	pub pan_z_centi: i16,
	/// 8D mode: rotate your voice around the listener instead of holding the manual placement.
	pub spatial_8d: bool,
	/// Seconds for one full 8D turn, in tenths, [`MIN_ROTATE_DECISEC`]..=[`MAX_ROTATE_DECISEC`].
	pub rotate_decisec: u16,
}
impl Default for AudioPanel {
	fn default() -> Self {
		Self {
			mic_gain_centidb: 0,
			bitrate: 510_000,
			complexity: 10,
			frame: FrameSize::default(),
			mono: false,
			pan_x_centi: 0,
			pan_y_centi: 0,
			pan_z_centi: 0,
			spatial_8d: false,
			rotate_decisec: 80,
		}
	}
}
impl AudioPanel {
	/// Clamp every value so a hand-edited or damaged preference cannot ask for more than the
	/// panel allows.
	pub fn sanitized(self) -> Self {
		Self {
			mic_gain_centidb: self.mic_gain_centidb.clamp(0, MAX_MIC_GAIN_CENTIDB),
			bitrate: self.bitrate.clamp(8_000, 510_000),
			complexity: self.complexity.min(10),
			frame: self.frame,
			mono: self.mono,
			pan_x_centi: self.pan_x_centi.clamp(-100, 100),
			pan_y_centi: self.pan_y_centi.clamp(-100, 100),
			pan_z_centi: self.pan_z_centi.clamp(-100, 100),
			spatial_8d: self.spatial_8d,
			rotate_decisec: self
				.rotate_decisec
				.clamp(MIN_ROTATE_DECISEC, MAX_ROTATE_DECISEC),
		}
	}
	/// Microphone boost in decibels.
	pub fn mic_gain_db(self) -> f32 {
		f32::from(self.sanitized().mic_gain_centidb) / 100.0
	}
	/// Linear microphone-boost multiplier (1.0 at 0 dB).
	pub fn mic_gain(self) -> f32 {
		10.0_f32.powf(self.mic_gain_db() / 20.0)
	}
	/// Whether the stereo field is being moved at all. When false, the capture's own channels
	/// pass through untouched.
	pub fn panning(self) -> bool {
		self.spatial_8d || self.pan_x_centi != 0 || self.pan_y_centi != 0 || self.pan_z_centi != 0
	}
	/// Seconds for one 8D rotation.
	pub fn rotate_seconds(self) -> f32 {
		f32::from(self.sanitized().rotate_decisec) / 10.0
	}
	/// The placed speaker position as `[x, y, z]` in -1..=1 (right, up, front), listener at origin.
	pub fn pan_position(self) -> [f32; 3] {
		let p = self.sanitized();
		[
			f32::from(p.pan_x_centi) / 100.0,
			f32::from(p.pan_y_centi) / 100.0,
			f32::from(p.pan_z_centi) / 100.0,
		]
	}
	/// Equal-power left/right gains for a left/right position in -1 (left)..=1 (right). The two
	/// gains square-sum to one, so moving the voice never makes it louder overall.
	pub fn pan_gains(position: f32) -> [f32; 2] {
		let position = position.clamp(-1.0, 1.0);
		let theta = (position + 1.0) * 0.25 * core::f32::consts::PI;
		[theta.cos(), theta.sin()]
	}
	/// Left/right gains for a speaker placed at `[x, y, z]` in the cube (right, up, front),
	/// listener at the centre. The left/right balance is equal-power from `x` (the only axis
	/// stereo localises honestly); height and depth only pull the speaker away from the listener,
	/// attenuating it. Every gain is in 0..=1, so placement can only move or quieten the voice,
	/// never boost it past the limiter.
	pub fn spatial_gains([x, y, z]: [f32; 3]) -> [f32; 2] {
		let [left, right] = Self::pan_gains(x);
		// Normalised distance of the speaker from the listener, 0 (centred) ..= 1 (a corner).
		// The far corner of the unit cube is sqrt(3) away.
		let distance = (x * x + y * y + z * z).sqrt() / 1.732_050_8;
		// A far placement drops to 0.4, never to silence, so the voice stays present.
		let reach = (1.0 - 0.6 * distance.clamp(0.0, 1.0)).clamp(0.4, 1.0);
		[left * reach, right * reach]
	}
}

/// Fastest and slowest one-turn period the 8D mode offers, in tenths of a second.
pub const MIN_ROTATE_DECISEC: u16 = 20;
pub const MAX_ROTATE_DECISEC: u16 = 600;

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn audio_panel_clamps_values_and_keeps_boost_bounded() {
		let panel = AudioPanel {
			mic_gain_centidb: 30_000,
			bitrate: 10_000_000,
			complexity: 200,
			frame: FrameSize::Ms40,
			mono: true,
			pan_x_centi: 999,
			pan_y_centi: -999,
			pan_z_centi: 999,
			spatial_8d: true,
			rotate_decisec: 5,
		}
		.sanitized();
		assert_eq!(panel.pan_x_centi, 100);
		assert_eq!(panel.pan_y_centi, -100);
		assert_eq!(panel.pan_z_centi, 100);
		assert_eq!(panel.rotate_decisec, MIN_ROTATE_DECISEC);
		assert!(panel.panning());
		// Equal-power: centered pan keeps total energy at one; hard left is all left.
		let [l, r] = AudioPanel::pan_gains(0.0);
		assert!((l * l + r * r - 1.0).abs() < 1e-4 && (l - r).abs() < 1e-4);
		let [l, r] = AudioPanel::pan_gains(-1.0);
		assert!(l > 0.99 && r < 0.01);
		// A placed speaker only ever moves or quietens the voice: every gain stays within 0..=1,
		// the centre is full and unit-energy, and a far corner is attenuated but never silent.
		let [l, r] = AudioPanel::spatial_gains([0.0, 0.0, 0.0]);
		assert!((l * l + r * r - 1.0).abs() < 1e-4 && (l - r).abs() < 1e-4);
		// No gain exceeds unit (the placement never boosts); the tiny epsilon absorbs the
		// floating-point sign of cos/sin at the exact hard-left/right endpoints.
		for position in [[1.0, 1.0, 1.0], [-1.0, -1.0, -1.0], [0.3, -0.7, 0.5]] {
			let [l, r] = AudioPanel::spatial_gains(position);
			assert!((-1e-4..=1.0 + 1e-4).contains(&l) && (-1e-4..=1.0 + 1e-4).contains(&r));
		}
		let [cl, cr] = AudioPanel::spatial_gains([1.0, 1.0, 1.0]);
		assert!(cl.hypot(cr) < 1.0 && cl.hypot(cr) > 0.3);
		assert!(!AudioPanel::default().panning());
		assert_eq!(panel.mic_gain_centidb, MAX_MIC_GAIN_CENTIDB);
		assert_eq!(panel.mic_gain_db(), 60.0);
		assert_eq!(panel.bitrate, 510_000);
		assert_eq!(panel.complexity, 10);
		assert_eq!(panel.frame.samples(), 1920);
		assert_eq!(AudioPanel::default().mic_gain(), 1.0);
		assert_eq!(
			AudioPanel {
				mic_gain_centidb: -100,
				..Default::default()
			}
			.sanitized()
			.mic_gain_centidb,
			0
		);
		// The maximum boost is large but finite; the limiter, not this number, bounds output.
		assert!(
			(AudioPanel {
				mic_gain_centidb: 6_000,
				..Default::default()
			}
			.mic_gain()
				- 1000.0)
				.abs()
				< 1.0
		);
	}

	#[test]
	fn microphone_follows_the_channel_unless_maximum() {
		assert_eq!(MicrophoneQuality::default(), MicrophoneQuality::Channel);
		assert_eq!(MicrophoneQuality::Channel.bitrate(None), 64_000);
		assert_eq!(MicrophoneQuality::Channel.bitrate(Some(96_000)), 96_000);
		assert_eq!(MicrophoneQuality::Channel.bitrate(Some(1)), 8_000);
		assert_eq!(MicrophoneQuality::Channel.bitrate(Some(u32::MAX)), 510_000);
		assert_eq!(MicrophoneQuality::Maximum.bitrate(Some(64_000)), 510_000);
	}
}
